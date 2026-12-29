// Refresh the visible conversation through the normal chat payload reader.
import { lodash } from '../../../../lib.js';
import {
    characters, chat, chat_metadata, displayPastChats, ensureMessageMediaIsArray, ensureSwipes, getChatScrollHeight,
    getChatScrollTop, getCurrentChatId, getOneCharacter, hasActiveChatInteraction, hasPendingChatSave,
    hasPendingSettingsSave, isChatOpen, printCharactersDebounced, reconcileLoadedChat, refreshCharacterAvatarImages,
    replaceChatContents, select_selected_character, setCharacterName, setSelectedCharacterName,
    setChatScrollTop, settingsSaveActivity, this_chid, updateChatMetadata,
} from '../../../../script.js';
import { chatActivity, hasChatWork } from '../../../chat-activity.js';
import { captureChatNavigation } from '../../../chat-navigation.js';
import {
    loadCharacterChatPayload, loadGroupChatPayload,
    normalizeChatFileName, resolveCharacterDirectoryId,
} from '../../../chat-payload-transport.js';
import { debounce_timeout } from '../../../constants.js';
import { eventSource, event_types } from '../../../events.js';
import { hasPendingMetadataSave } from '../../../extensions.js';
import { getGroups, selected_group } from '../../../group-chats.js';
import { getUserAvatars, isPersonaPanelOpen } from '../../../personas.js';
import { uuidv4 } from '../../../utils.js';
import { openWelcomeScreen } from '../../../welcome-screen.js';
import { refreshSyncedWorldInfos } from '../../../world-info.js';
import { hasPendingWorldInfoSaves, worldInfoActivity } from '../../../world-info-persistence.js';
import { hasChatWriter } from '../../chat/commit.js';
import { deferredMessageFragments } from '../../chat/message-variables.js';
import { concernsContinuity, continuityWriteActivity, hasContinuityWrites } from './continuity-writes.js';

const editor = '#form_create input:is(:not([type]), [type="text"]), #form_create textarea, .edit_textarea, .reasoning_edit_textarea';
const input = `#send_textarea, #file_form, #file_form input, ${editor}`;
const worldEditor = '#world_popup_entries_list :is(input, textarea, select, [contenteditable="true"]), dialog:has(.world_entry_form_token_counter) .cm-content';
let composing = false;

function syncsSettings(selection) {
    return selection?.datasetIds?.some(id => id.startsWith('settings.') || id === 'character.avatars');
}

export function busyReason(selection) {
    if (hasChatWriter()) return 'Waiting for browser control to end';
    if (hasChatWork() || hasPendingChatSave() || hasPendingMetadataSave()) return 'Waiting for this chat to finish saving';
    if (selection?.worlds && hasPendingWorldInfoSaves()) return 'Waiting for world book changes to save';
    if (syncsSettings(selection) && hasPendingSettingsSave()) return 'Waiting for settings changes to save';
    if (hasContinuityWrites(selection)) return 'Waiting for synced content to finish saving';
    if (selection?.worlds && document.activeElement?.matches(worldEditor)) return 'Waiting for editing or generation to finish';
    if (composing || hasActiveChatInteraction() || document.activeElement?.matches(editor)) return 'Waiting for editing or generation to finish';
    return undefined;
}

export function watch(change, getSelection) {
    const changed = () => change();
    chatActivity.addEventListener('change', changed);
    const worldChanged = () => { if (getSelection()?.worlds) change(); };
    worldInfoActivity.addEventListener('change', worldChanged);
    eventSource.on(event_types.WORLDINFO_UPDATED, worldChanged);
    settingsSaveActivity.addEventListener('change', () => { if (syncsSettings(getSelection())) change(); });
    continuityWriteActivity.addEventListener('change', event => {
        if (concernsContinuity(getSelection(), event.detail)) change();
    });
    for (const event of [event_types.GENERATION_STOPPED, event_types.GENERATION_ENDED, event_types.CHAT_CHANGED,
        event_types.CHARACTER_EDITED, event_types.CHARACTER_DUPLICATED, event_types.GROUP_UPDATED,
        event_types.PRESET_CHANGED, event_types.PRESET_RENAMED, event_types.PERSONA_UPDATED, event_types.PERSONA_CREATED]) {
        eventSource.on(event, changed);
    }
    eventSource.on(event_types.GENERATION_STARTED, (_type, _options, dryRun) => {
        if (!dryRun) changed();
    });
    for (const event of ['beforeinput', 'input', 'compositionstart', 'compositionend', 'focusout', 'focusin', 'reset']) {
        document.addEventListener(event, ({ target, type }) => {
            if (getSelection()?.worlds && target.matches?.(worldEditor)) {
                change(debounce_timeout.relaxed);
                return;
            }
            if (!target.matches?.(input)) return;
            if ((type === 'focusin' || type === 'focusout') && !composing && !target.matches(editor)) return;
            if (type === 'compositionstart') composing = true;
            if (type === 'compositionend' || type === 'focusout') composing = false;
            change(debounce_timeout.relaxed);
        }, true);
    }
}

// ChatSurface tracks mounted rows and measured heights by object identity.
// Compare the entire record, including all swipes, without materializing
// the large, still unread variables snapshots kept by the iOS loader.
function sameMessage(previous, next) {
    // updateSwipeCounter fills these fields when displaying older records
    // that have no stored candidates. Apply the same single-swipe defaults.
    if (previous.swipes?.length === 1 && !('swipes' in next) && !('swipe_id' in next)
        && !('swipe_info' in next) && ensureSwipes(next)) {
        next.swipe_info[0].extra = structuredClone(next.extra);
    }
    const a = deferredMessageFragments(previous);
    const b = deferredMessageFragments(next);
    if (a || b) return Boolean(a && b && a.every((part, index) => part === b[index]));
    return lodash.isEqual(previous, next);
}

async function refreshOpenChat(readPayload, isCurrent, stillIdle) {
    const payload = await readPayload();
    if (!isCurrent() || !stillIdle()) return false;
    const metadata = payload.shift()?.chat_metadata ?? {};
    metadata.integrity ||= chat_metadata.integrity || uuidv4();
    payload.forEach((message, index) => {
        ensureMessageMediaIsArray(message);
        if (chat[index] && sameMessage(chat[index], message)) payload[index] = chat[index];
    });
    const singleAppend = payload.length === chat.length + 1 && chat.every((message, index) => message === payload[index]);

    const surface = document.getElementById('chat');
    const atEnd = getChatScrollHeight() - getChatScrollTop() <= surface.clientHeight + 2;
    // Accept only after the complete read. No CHAT_CHANGED hooks, file
    // selection updates, composer resets, or writes on this refresh path.
    replaceChatContents(payload);
    updateChatMetadata(metadata, true);
    const rendered = reconcileLoadedChat({ singleAppend });
    if (atEnd && isCurrent()) setChatScrollTop(getChatScrollHeight());
    await rendered;
    return true;
}

export async function refresh(paths, stillIdle) {
    const cards = [...paths].filter(path => /^characters\/[^/]+\.png$/i.test(path));
    for (const path of cards) {
        const avatar = path.slice('characters/'.length);
        await getOneCharacter(avatar, { allowInsert: true, isCurrent: stillIdle });
        if (!stillIdle()) return false;
        if (!selected_group && characters[this_chid]?.avatar === avatar) {
            setCharacterName(characters[this_chid].name);
            if (document.getElementById('form_create')?.getAttribute('actiontype') === 'editcharacter'
                && document.getElementById('avatar_url_pole')?.value === avatar) {
                select_selected_character(this_chid, { switchMenu: false });
            } else {
                setSelectedCharacterName(characters[this_chid].name);
            }
        }
        await refreshCharacterAvatarImages(avatar);
        if (!stillIdle()) return false;
    }
    if (cards.length) printCharactersDebounced();

    if ([...paths].some(path => /^groups\/[^/]+\.json$/i.test(path))) {
        if (!await getGroups({ isCurrent: stillIdle })) return false;
        printCharactersDebounced();
    }

    if ([...paths].some(path => /^User Avatars\/[^/]+\.png$/i.test(path))) {
        if (!stillIdle()) return false;
        await getUserAvatars(isPersonaPanelOpen());
        if (!stillIdle()) return false;
    }

    const worlds = [...paths].flatMap(path => /^worlds\/([^/]+)\.json$/i.exec(path)?.[1] ?? []);
    if (worlds.length && !await refreshSyncedWorldInfos(worlds, stillIdle)) return false;

    const card = !selected_group && characters[this_chid];
    const file = getCurrentChatId();
    const sameNavigation = captureChatNavigation();
    if (card && file) {
        const directory = `chats/${resolveCharacterDirectoryId(card.name, card.avatar)}/`;
        if (paths.has(`${directory}${normalizeChatFileName(file)}.jsonl`) && !await refreshOpenChat(
            () => loadCharacterChatPayload({ characterName: card.name, avatarUrl: card.avatar, fileName: file }),
            () => sameNavigation() && isChatOpen({ avatar: card.avatar }, file), stillIdle,
        )) return false;
        if (stillIdle() && document.getElementById('shadow_select_chat_popup')?.style.display === 'block'
            && [...paths].some(path => path.startsWith(directory))) await displayPastChats();
    } else if (selected_group && file) {
        const groupId = selected_group;
        if (paths.has(`group chats/${normalizeChatFileName(file)}.jsonl`) && !await refreshOpenChat(
            () => loadGroupChatPayload({ id: file }),
            () => sameNavigation() && isChatOpen({ groupId }, file), stillIdle,
        )) return false;
        if (stillIdle() && document.getElementById('shadow_select_chat_popup')?.style.display === 'block'
            && [...paths].some(path => path.startsWith('group chats/') || path === `groups/${groupId}.json`)) await displayPastChats();
    } else if (!file && document.querySelector('#chat .welcomePanel')) {
        await openWelcomeScreen({ force: true });
    }
    return true;
}
