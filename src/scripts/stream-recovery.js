import { localforage } from '../lib.js';
import {
    addOneMessage, chat, chat_metadata, characters, event_types, eventSource, getCurrentChatId,
    getThumbnailUrl, isChatOpen, isGenerating, saveChatConditional, this_chid, withChatSurfaceStructureMutation,
} from '../script.js';
import { captureChatNavigation } from './chat-navigation.js';
import { selected_group } from './group-chats.js';
import { t } from './i18n.js';
import { Popup, POPUP_RESULT, POPUP_TYPE } from './popup.js';
import { getMessageTimeStamp } from './RossAscends-mods.js';
import { getCurrentUserHandle } from './user.js';
import { getStringHash, uuidv4 } from './utils.js';

const expiry = 7 * 24 * 60 * 60 * 1000;
const pendingDrafts = new Map();
let store;
let warned = false;
let session;

function storage() {
    return store ??= localforage.createInstance({ name: 'VT_StreamRecovery', storeName: 'drafts' });
}

function warnOnce() {
    if (warned) return;
    warned = true;
    toastr.warning(t`Reply draft storage failed. Interrupted replies may be lost.`);
}

function owner() {
    return {
        user: getCurrentUserHandle(),
        file: getCurrentChatId(),
        groupId: selected_group || null,
        avatar: selected_group ? null : characters[this_chid]?.avatar,
        integrity: chat_metadata.integrity,
    };
}

function sameChat(draft, target) {
    return draft.user === target.user && draft.file === target.file
        && draft.groupId === target.groupId && draft.avatar === target.avatar;
}

// Keep the first rendered text and at most one trailing write per second.
// Serializing removal behind writes prevents slow IndexedDB commits from resurrecting a draft.
export function createDraftWriter(record, db, key = record.id) {
    let timer;
    let closed = false;
    let text;
    let written;
    let last = 0;
    let pending = Promise.resolve();

    function flush() {
        clearTimeout(timer);
        timer = undefined;
        if (closed || !text || text === written) return pending;
        const snapshot = { ...record, text, updated: Date.now() };
        last = snapshot.updated;
        written = text;
        pending = pending.then(() => db.setItem(key, snapshot)).catch(() => {
            if (written === snapshot.text) written = undefined;
            warnOnce();
        });
        return pending;
    }

    return {
        update(value) {
            if (closed || !value || value === '...' || value === text) return;
            text = value;
            if (timer !== undefined) return;
            const delay = last + 1000 - Date.now();
            if (delay > 0) timer = setTimeout(flush, delay);
            else flush();
        },
        flush,
        discard() {
            if (!closed && last) pending = pending.then(() => db.removeItem(key)).catch(warnOnce);
            closed = true;
            clearTimeout(timer);
            return pending;
        },
    };
}

export function startReplyDraft(position, type) {
    const target = owner();
    const message = chat[position];
    if (!message || message.is_user || message.is_system || !target.file || !target.integrity
        || (!target.groupId && !target.avatar)) return;
    const current = captureChatNavigation();
    session ??= uuidv4();
    const record = {
        ...target, position, session, id: uuidv4(), copyOnly: ['continue', 'swipe', 'append'].includes(type),
        previous: chat[position - 1]?.send_date, sent: message.send_date,
        previousHash: getStringHash(chat[position - 1]?.mes),
        name: message.name, speaker: message.original_avatar,
    };
    try {
        const writer = createDraftWriter(record, storage(), JSON.stringify([target.user, record.id]));
        return {
            ...writer,
            isCurrent: () => current() && chat[position] === message && target.integrity === chat_metadata.integrity
                && getCurrentUserHandle() === target.user && isChatOpen(target, target.file),
        };
    } catch {
        warnOnce();
    }
}

export function recoveryState(draft, target, messages) {
    if (!sameChat(draft, target)) return 'other';
    if (draft.integrity !== target.integrity) return 'copy';
    const original = messages[draft.position];
    if (messages.some(m => m.extra?.recovered_reply === draft.id)
        || (original && !original.is_user && original.send_date === draft.sent && original.mes === draft.text)) return 'saved';
    const previous = messages[draft.position - 1];
    if (draft.copyOnly || messages.length !== draft.position
        || previous?.send_date !== draft.previous || getStringHash(previous?.mes) !== draft.previousHash) return 'copy';
    return 'append';
}

async function offerReply(draft) {
    const state = recoveryState(draft, owner(), chat);
    if (state === 'other' || state === 'saved') return state;
    const current = captureChatNavigation();
    const last = chat.at(-1);
    const content = document.createElement('div');
    content.id = 'vt_stream_recovery';
    const title = document.createElement('h3');
    title.textContent = t`Interrupted reply` + ' · ' + draft.file;
    const info = document.createElement('p');
    info.textContent = state === 'append'
        ? t`You can append this draft as a new message. Drafts are kept for seven days.`
        : t`To protect existing messages, this draft is available to copy only.`;
    const preview = document.createElement('textarea');
    preview.className = 'text_pole';
    preview.rows = 8;
    preview.readOnly = true;
    preview.value = draft.text;
    content.append(title, info, preview);
    const result = await new Popup(content, POPUP_TYPE.CONFIRM, '', {
        label: title.textContent, defaultResult: POPUP_RESULT.NEGATIVE,
        okButton: state === 'append' ? t`Append reply` : false,
        cancelButton: t`Remind me on restart`,
        customButtons: [{ text: t`Discard draft`, result: POPUP_RESULT.CUSTOM1 }],
    }).show();
    if (result === POPUP_RESULT.CUSTOM1) return 'discard';
    if (result !== POPUP_RESULT.AFFIRMATIVE || state !== 'append') return 'later';
    if (!current() || isGenerating() || chat.at(-1) !== last
        || recoveryState(draft, owner(), chat) !== 'append') return 'other';

    const message = {
        name: draft.name, is_user: false, is_system: false, mes: draft.text, send_date: getMessageTimeStamp(),
        extra: { recovered_reply: draft.id },
    };
    if (draft.groupId && draft.speaker) {
        message.extra.gen_id = Date.now();
        message.original_avatar = draft.speaker;
        message.force_avatar = getThumbnailUrl('avatar', draft.speaker);
    }
    message.swipe_id = 0;
    message.swipes = [message.mes];
    message.swipe_info = [{ send_date: message.send_date, extra: { ...message.extra } }];
    return withChatSurfaceStructureMutation(async () => {
        chat.push(message);
        try {
            if (await saveChatConditional() === false) throw new Error('Reply not saved');
        } catch (error) {
            if (current() && chat.at(-1) === message) chat.pop();
            throw error;
        }
        if (current() && chat.at(-1) === message) addOneMessage(message);
        return 'saved';
    });
}

async function visitDrafts(visit) {
    const db = storage();
    const user = getCurrentUserHandle();
    const prefix = '[' + JSON.stringify(user) + ',';
    for (const key of await db.keys()) {
        if (!key.startsWith(prefix)) continue;
        const draft = await db.getItem(key);
        if (!draft || JSON.stringify([user, draft.id]) !== key || draft.user !== user) continue;
        await visit(key, draft);
    }
}

// A deleted file name can be reused. Retire even snoozed drafts, but leave namesakes alone.
export async function forgetReplyDrafts({ avatar = null, groupId = null, file = undefined }) {
    try {
        await visitDrafts(async (key, draft) => {
            if (draft.avatar !== avatar || draft.groupId !== groupId || (file !== undefined && draft.file !== file)) return;
            pendingDrafts.delete(key);
            await storage().removeItem(key);
        });
    } catch {
        warnOnce();
    }
}

// Read only this account's previous sessions, once after startup. No database reads on chat switches.
export async function initReplyRecovery() {
    try {
        const db = storage();
        await visitDrafts(async (id, draft) => {
            if (draft.session === session) return;
            if (!Number.isFinite(draft.updated) || Date.now() - draft.updated > expiry
                || !Number.isInteger(draft.position) || draft.position < 0 || !draft.integrity
                || !draft.id || !draft.file || !(draft.avatar || draft.groupId) || (draft.groupId && !draft.speaker)
                || typeof draft.name !== 'string' || typeof draft.text !== 'string' || !draft.text.trim()) {
                await db.removeItem(id);
                return;
            }
            pendingDrafts.set(id, draft);
        });
        if (!pendingDrafts.size) return;
        let busy = false;
        async function check() {
            if (busy || isGenerating()) return;
            busy = true;
            try {
                for (const [id, draft] of pendingDrafts) {
                    if (isGenerating()) break;
                    const result = await offerReply(draft);
                    if (result === 'other') continue;
                    if (result !== 'later') await db.removeItem(id);
                    pendingDrafts.delete(id);
                }
                if (!pendingDrafts.size) eventSource.removeListener(event_types.CHAT_CHANGED, schedule);
            } catch {
                toastr.warning(t`Could not finish recovering the reply. Reopen the chat to retry.`);
            } finally {
                busy = false;
            }
        }
        function schedule() {
            const current = captureChatNavigation();
            setTimeout(() => { if (current()) void check(); }, 0);
        }
        eventSource.on(event_types.CHAT_CHANGED, schedule);
        if (![...pendingDrafts.values()].some(d => sameChat(d, owner()))) {
            toastr.info(t`An interrupted reply is available. Open the original chat to review it.`);
        }
        // Startup can see the selected file before its header and messages arrive.
        // CHAT_CHANGED checks the completed load even if it still has no integrity.
        if (chat_metadata.integrity || chat.length) await check();
    } catch {
        warnOnce();
    }
}
