import {
    applyMessageEdit, cancelDebouncedChatSave, characters, chat, chat_metadata, finalizeMessageContent, getCurrentChatId,
    hasActiveChatInteraction, isChatOpen, isChatSaving, isGenerating,
    listPersistedCharacterChats, online_status, reloadCurrentChat,
    saveChatConditional, selectCharacterById, sendTextareaMessage, showMoreMessages, stopGeneration,
    swipe, this_chid, updateMessageBlock, waitForGenerationIdle,
} from '../../script.js';
import { loader } from '../../scripts/action-loader.js';
import { captureChatNavigation } from '../../scripts/chat-navigation.js';
import { normalizeChatFileName } from '../../scripts/chat-payload-transport.js';
import { SWIPE_DIRECTION, SWIPE_SOURCE } from '../../scripts/constants.js';
import { event_types, eventSource } from '../../scripts/events.js';
import { cancelDebouncedMetadataSave } from '../../scripts/extensions.js';
import { groups, is_group_automode_enabled, openGroupById, selected_group } from '../../scripts/group-chats.js';
import { getPresetApplicationPromise } from '../../scripts/openai.js';
import { power_user } from '../../scripts/power-user.js';
import { loadAgentSystemSettings } from '../../scripts/tauritavern/agent/agent-system-settings.js';
import { invoke } from '../../tauri-bridge.js';
import { flushLifecycleState } from '../main/services/lifecycle/lifecycle-flush-service.js';
import { messageImage, readImage } from './desktop-media.js';

// The desktop remains the only frontend that owns chat[], settings and model access.
// This adapter is loaded on the desktop only, after APP_READY.
let session;

class PhoneError extends Error {}

const UNCONFIRMED = '聊天有未确认的修改。请在电脑收回控制并读取已保存版本，未保存的修改将丢失。';

function requireState(ok, message = '聊天已经变化，请刷新后重试。') {
    if (!ok) throw new PhoneError(message);
}

function requireIdle() {
    requireState(!hasActiveChatInteraction() && !is_group_automode_enabled
        && !document.getElementById('send_textarea').value
        && !loader.active().length && !document.querySelector('#loader, .tauritavern-agent-profile-import, .tauritavern-agent-skill-import'),
    '请先在电脑完成编辑、发送、导入或生成，并关闭群聊自动模式。');
}

function currentOwner(s) {
    return s.owners.find(owner => selected_group
        ? owner.groupId === selected_group
        : owner.avatar && owner.avatar === characters[this_chid]?.avatar);
}

async function listChats(owner) {
    if (!owner) return [];
    const names = owner.groupId
        ? groups.find(group => group.id === owner.groupId).chats
        : (await listPersistedCharacterChats(owner.avatar, { simple: true }))
            .map(file => normalizeChatFileName(file.file_name));
    return names.filter(name => typeof name === 'string' && name && name !== '.' && name !== '..'
        && !/[\\/]/.test(name));
}

function requireCurrent(s) {
    requireState(session === s && !s.force && s.isCurrent() && currentOwner(s) === s.owner
        && getCurrentChatId() === s.file && chat_metadata.integrity === s.integrity);
}

async function bindChat(s) {
    const isCurrent = captureChatNavigation();
    const owner = currentOwner(s);
    const file = getCurrentChatId();
    const integrity = chat_metadata.integrity;
    const names = await listChats(owner);
    requireState(!owner || names.includes(file), '请先在电脑打开已保存的聊天。');
    // A failed list read must never bind a new owner to the previous owner's IDs.
    Object.assign(s, { isCurrent, owner, file, integrity });
    requireCurrent(s);
    // A phone drafts against this key even while another conversation is open.
    s.chats = names.map(name => {
        const ids = owner.chatIds ??= new Map();
        if (!ids.has(name)) ids.set(name, crypto.randomUUID());
        return { name, id: ids.get(name) };
    });
    s.images.clear();
    s.messages = [];
    s.committed = false;
    s.revision = crypto.randomUUID();
    projectMessages(s);
    s.saved = s.revision;
}

// IDs refer only to images in this projection. Text is copied by reference,
// without serializing hidden metadata, alternate replies, tool calls or prompts.
function projectMessages(s) {
    requireCurrent(s);
    let changed = false;
    const images = new Map();
    const messages = [];
    if (s.owner) chat.forEach((item, index) => {
        if (item.is_system || item.role === 'tool' || Array.isArray(item.tool_calls) || typeof item.mes !== 'string') return;
        const previous = s.messages[messages.length];
        const multi = !item.is_user && Array.isArray(item.swipes) && Number.isSafeInteger(item.swipe_id)
            && item.swipe_id >= 0 && item.swipe_id < item.swipes.length;
        const message = {
            index, name: typeof item.name === 'string' ? item.name : '',
            text: item.mes, user: !!item.is_user, swipe: multi ? item.swipe_id : 0,
            swipes: multi ? item.swipes.length : 1,
        };
        const image = messageImage(item);
        if (image) {
            message.image = s.images.get(previous?.image) === image ? previous.image : crypto.randomUUID();
            images.set(message.image, image);
        }
        changed ||= previous?.index !== index || previous.name !== message.name || previous.user !== message.user
            || previous.text !== message.text || previous.image !== message.image
            || previous.swipe !== message.swipe || previous.swipes !== message.swipes;
        messages.push(message);
    });
    if (changed || messages.length !== s.messages.length) s.revision = crypto.randomUUID();
    s.images = images;
    s.messages = messages;
}

function snapshot(s) {
    projectMessages(s);
    if (s.error) {
        const error = s.error;
        s.error = null;
        throw error;
    }
    const generating = !!s.generation || isGenerating();
    return {
        revision: s.revision,
        characters: s.owners.map(({ id, name }) => ({ id, name })),
        character: s.owner?.id ?? '',
        chats: s.chats,
        chat: s.chats.find(entry => entry.name === s.file)?.id ?? '',
        title: s.owner?.name ?? '',
        messages: s.messages,
        generating,
        saved: !generating && !isChatSaving && s.saved === s.revision,
    };
}

/** Drop the provisional view if the native approval was declined or expired. */
export function cancelHandoff() {
    if (!session) return;
    requireState(!session.action && !session.generation, '请先停止当前操作。');
    session.controller.abort();
    session.images.clear();
    session = null;
}

export async function prepareHandoff() {
    requireState(!session, '请先结束当前手机会话。');
    requireIdle();
    const s = { images: new Map(), controller: new AbortController() };
    session = s;
    try {
        const stillHere = captureChatNavigation();
        await getPresetApplicationPromise();
        await flushLifecycleState('lan-web:prepare');
        const runs = await invoke('list_active_agent_runs');
        requireState(runs.length === 0, '请先结束电脑上正在运行的 Agent 任务。');
        requireIdle();
        requireState(stillHere() && !isChatSaving);
        s.owners = [
            ...characters.filter(c => c.avatar).map(c => ({ avatar: c.avatar, name: c.name, id: crypto.randomUUID() })),
            ...groups.map(g => ({ groupId: g.id, name: '👥 ' + g.name, id: crypto.randomUUID() })),
        ];
        await bindChat(s);
        requireIdle();
        s.ready = true;
    } catch (error) {
        if (session === s) session = null;
        throw error instanceof PhoneError ? error : new PhoneError('电脑资料尚未保存或无法读取。');
    }
}

async function openChat(s, action) {
    const owner = s.owners.find(item => item.id === action.character);
    requireState(owner && typeof action.chat === 'string');
    const file = action.chat && s.chats.find(item => item.id === action.chat)?.name;
    requireState(!action.chat || (s.owner === owner && file));
    await flushLifecycleState('lan-web:open');
    if (file) requireState((await listChats(owner)).includes(file));
    requireIdle();
    projectMessages(s);
    requireState(!s.closing);
    requireState(s.saved === s.revision, UNCONFIRMED);
    if (owner === s.owner && (!file || s.file === file)) return;
    if (owner.groupId) {
        requireState(await openGroupById(owner.groupId, { chatId: file || undefined }));
    } else {
        const index = characters.findIndex(item => item.avatar === owner.avatar);
        requireState(index >= 0);
        await selectCharacterById(index, { chatFile: file || undefined, switchMenu: false });
    }
    requireState(currentOwner(s) === owner && (!file || isChatOpen(owner, file)));
    await bindChat(s);
}

async function confirmSave(s) {
    projectMessages(s);
    const revision = s.revision;
    requireState(await saveChatConditional() !== false, '电脑未确认保存，请在电脑上检查。');
    await flushLifecycleState('lan-web:commit');
    projectMessages(s);
    requireState(revision === s.revision && !isChatSaving, '保存期间聊天已变化。');
    s.saved = revision;
    s.committed = true;
}

function requireText(text) {
    requireState(typeof text === 'string' && text.trim() && !text.trimStart().startsWith('/')
        && !text.includes('{{') && !/<[a-z!/?]/i.test(text),
    '手机仅支持普通文字，不能发送命令、宏或 HTML。');
}

async function send(s, { text, revision }) {
    requireText(text);
    requireState(online_status !== 'no_connection', '请先在电脑连接模型。');
    requireState(!(await loadAgentSystemSettings()).agentModeEnabled, '请先在电脑关闭 Agent 模式。');
    requireIdle();
    projectMessages(s);
    requireState(!s.closing && s.revision === revision);
    const input = document.getElementById('send_textarea');
    let acknowledge;
    const accepted = new Promise(resolve => { acknowledge = resolve; });
    let sent = false;
    const onSent = () => {
        sent = true;
        s.saved = null;
        acknowledge();
        if (s.closing) stopGeneration();
    };
    eventSource.on(event_types.MESSAGE_SENT, onSent);
    input.value = text;
    // Let the caller poll and stop a stream as soon as the existing send path
    // has accepted the user message. Keep the write lock through the final save.
    s.generation = (async () => {
        try {
            await sendTextareaMessage();
        } catch {
            if (!s.stopping) s.error = new PhoneError('生成失败，请在电脑检查模型连接。');
        } finally {
            eventSource.removeListener(event_types.MESSAGE_SENT, onSent);
            if (input.value === text) input.value = '';
        }
        if (!sent) {
            // Connection errors before insertion leave the confirmed revision
            // intact. An inserted message whose commit failed must stay dirty.
            projectMessages(s);
            s.error = new PhoneError(s.saved === s.revision
                ? '消息没有发送，检查电脑连接后可重试。' : UNCONFIRMED);
            return;
        }
        await waitForGenerationIdle();
        if (!s.force && !s.error) await confirmSave(s);
    })().catch(() => {
        s.error = new PhoneError(UNCONFIRMED);
    }).finally(() => {
        s.stopping = false;
        s.generation = null;
    });
    await Promise.race([accepted, s.generation]);
}

async function stop(s) {
    if (!s.generation) return;
    s.stopping = true;
    stopGeneration();
    await s.generation;
}

async function changeMessage(s, action) {
    const { index, delta, text } = action;
    const message = s.messages.find(item => item.index === index);
    requireState(message);
    if (action.kind === 'edit') {
        requireText(text);
        const { mes } = applyMessageEdit(index, text);
        s.saved = null;
        await eventSource.emit(event_types.MESSAGE_EDITED, index);
        requireCurrent(s);
        updateMessageBlock(index, mes);
        await finalizeMessageContent(index, event_types.MESSAGE_UPDATED);
    } else {
        const to = message.swipe + delta;
        requireState(!message.user && (delta === -1 || delta === 1) && to >= 0 && to < message.swipes);
        if (!document.querySelector('#chat .mes[mesid="' + index + '"]')) {
            await showMoreMessages(chat.length - index);
        }
        projectMessages(s);
        requireState(!s.closing && s.revision === action.revision);
        await swipe(null, delta === 1 ? SWIPE_DIRECTION.RIGHT : SWIPE_DIRECTION.LEFT, {
            source: SWIPE_SOURCE.SWIPE_PICKER, forceMesId: index, forceSwipeId: to, forceDuration: 0,
        });
        requireState(chat[index]?.swipe_id === to, '无法切换这条消息的候选。');
        s.saved = null;
    }
    await confirmSave(s);
}

async function dispatch(s, action) {
    if (action.kind === 'stop') await stop(s);
    if (action.kind === 'snapshot' || action.kind === 'stop') return snapshot(s);
    projectMessages(s);
    if (action.kind === 'media') {
        const url = s.images.get(action.id);
        requireState(url, '图片不可用。');
        return readImage(url, s.controller.signal);
    }
    requireIdle();
    requireState(!s.generation && !isChatSaving, '请等待电脑确认保存。');
    requireState(s.saved === s.revision, UNCONFIRMED);
    if (action.kind === 'open') {
        await openChat(s, action);
    } else {
        requireState(s.owner && action.revision === s.revision);
        if (action.kind === 'send') await send(s, action);
        else if (action.kind === 'edit' || action.kind === 'swipe') await changeMessage(s, action);
        else throw new PhoneError('不支持此操作。');
    }
    return snapshot(s);
}

export async function runPhoneAction(action) {
    const s = session;
    requireState(s?.ready && !s.closing && !s.action, '会话不可用或正在处理上一项操作。');
    try {
        s.action = dispatch(s, action);
        const result = await s.action;
        requireCurrent(s);
        return result;
    } catch (error) {
        throw error instanceof PhoneError ? error : new PhoneError('操作未完成，请在电脑检查。');
    } finally {
        s.action = null;
    }
}

export async function endHandoff(force = false) {
    const s = session;
    if (!s) return;
    s.closing = true;
    s.force = force;
    s.controller.abort();
    try {
        await stop(s);
        // A revoked request cannot be acknowledged, even when its atomic write succeeded.
        await Promise.allSettled([s.action]);
        if (force) {
            cancelDebouncedChatSave();
            cancelDebouncedMetadataSave();
        }
        let failedFlush = false;
        try {
            await flushLifecycleState('lan-web:end');
        } catch (error) {
            if (!force) throw error;
            failedFlush = true;
        }
        if (!force) {
            projectMessages(s);
            requireState(s.saved === s.revision, UNCONFIRMED);
        }
        if (getCurrentChatId()) {
            await reloadCurrentChat();
            if (!force) {
                requireState(isChatOpen(s.owner, s.file));
                requireState(!s.committed || chat_metadata.integrity === s.integrity);
                s.isCurrent = captureChatNavigation();
                s.integrity = chat_metadata.integrity;
                projectMessages(s);
                requireState(s.saved === s.revision, '电脑重新打开的聊天与最后确认内容不符。');
            }
        }
        session = null;
        requireState(!failedFlush, '最后一次保存失败，已重新读取电脑上的聊天。');
    } catch (error) {
        throw error instanceof PhoneError ? error : new PhoneError('无法重新读取聊天，请在电脑检查。');
    } finally {
        s.images.clear();
        if (force) session = null;
    }
}

// Full-browser mode owns a separate frontend state. Never flush stale desktop
// chat arrays back over the browser's commits. Reload on release instead.
export async function endFullHandoff(force = false) {
    const s = session;
    if (!s) return;
    s.closing = true;
    s.force = force;
    s.controller.abort();
    cancelDebouncedChatSave();
    cancelDebouncedMetadataSave();
    try {
        await Promise.allSettled([s.action]);
        // Reload only after the host has finished all admitted writes.
        session = null;
    } finally {
        s.images.clear();
        if (force) session = null;
    }
}

export function activeThemeCss() {
    return power_user.custom_css || '';
}

// Capture the already configured native provider plan before granting the browser.
// Never send this object to the phone; it may contain endpoint auth and headers.
export async function prepareFullProvider() {
    const { main_api } = await import('../../script.js');
    if (main_api !== 'openai' || online_status === 'no_connection') return null;
    const { oai_settings, getChatCompletionModel, createGenerationParameters } = await import('../../scripts/openai.js');
    const settings = structuredClone(oai_settings);
    const model = getChatCompletionModel(settings);
    if (!model) return null;
    const { generate_data } = await createGenerationParameters(settings, model, 'normal', [], {allowToolCalls:false,toolData:null});
    delete generate_data.messages;
    delete generate_data.tools;
    delete generate_data.tool_choice;
    delete generate_data.n;
    generate_data.stream=true;
    generate_data.enable_web_search=false;
    generate_data.request_images=false;
    return generate_data;
}

export async function finishFullHandoff(libraryChanged) {
    // Invalidate the desktop's settings revision, catalogues and plugin caches together.
    if (libraryChanged) return window.location.reload();
    if (getCurrentChatId()) await reloadCurrentChat();
}
