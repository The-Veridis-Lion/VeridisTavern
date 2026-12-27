// Refresh the visible conversation through the normal chat payload reader.
import { lodash } from '../../../../lib.js';
import {
    characters, chat, chat_metadata, displayPastChats, ensureMessageMediaIsArray, ensureSwipes, getChatScrollHeight,
    getChatScrollTop, getCurrentChatId, getOneCharacter, hasActiveChatInteraction, hasPendingChatSave,
    isChatOpen, printCharactersDebounced, reconcileLoadedChat, refreshCharacterAvatarImages,
    replaceChatContents, select_selected_character, setCharacterName, setSelectedCharacterName,
    setChatScrollTop, this_chid, updateChatMetadata,
} from '../../../../script.js';
import { chatActivity, hasChatWork } from '../../../chat-activity.js';
import { captureChatNavigation } from '../../../chat-navigation.js';
import {
    loadCharacterChatPayload,
    normalizeChatFileName, resolveCharacterDirectoryId,
} from '../../../chat-payload-transport.js';
import { debounce_timeout } from '../../../constants.js';
import { eventSource, event_types } from '../../../events.js';
import { hasPendingMetadataSave } from '../../../extensions.js';
import { selected_group } from '../../../group-chats.js';
import { uuidv4 } from '../../../utils.js';
import { openWelcomeScreen } from '../../../welcome-screen.js';
import { hasChatWriter } from '../../chat/commit.js';
import { deferredMessageFragments } from '../../chat/message-variables.js';

const editor = '#form_create input:is(:not([type]), [type="text"]), #form_create textarea, .edit_textarea, .reasoning_edit_textarea';
const input = `#send_textarea, #file_form, #file_form input, ${editor}`;
let composing = false;

export function isBusy() {
    return composing || hasChatWork() || hasChatWriter() || hasPendingChatSave()
        || hasPendingMetadataSave() || hasActiveChatInteraction() || Boolean(document.activeElement?.matches(editor));
}

export function watch(change) {
    const changed = () => change();
    chatActivity.addEventListener('change', changed);
    for (const event of [event_types.GENERATION_STOPPED, event_types.GENERATION_ENDED, event_types.CHAT_CHANGED,
        event_types.CHARACTER_EDITED, event_types.CHARACTER_DUPLICATED]) {
        eventSource.on(event, changed);
    }
    eventSource.on(event_types.GENERATION_STARTED, (_type, _options, dryRun) => {
        if (!dryRun) changed();
    });
    for (const event of ['beforeinput', 'input', 'compositionstart', 'compositionend', 'focusout', 'focusin', 'reset']) {
        document.addEventListener(event, ({ target, type }) => {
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

async function refreshOpenChat(card, fileName, stillIdle) {
    const sameNavigation = captureChatNavigation();
    const isCurrent = () => sameNavigation() && isChatOpen({ avatar: card.avatar }, fileName);
    const payload = await loadCharacterChatPayload({
        characterName: card.name, avatarUrl: card.avatar, fileName,
    });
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

    const card = !selected_group && characters[this_chid];
    const file = getCurrentChatId();
    if (card && file) {
        const directory = `chats/${resolveCharacterDirectoryId(card.name, card.avatar)}/`;
        if (paths.has(`${directory}${normalizeChatFileName(file)}.jsonl`) && !await refreshOpenChat(card, file, stillIdle)) return false;
        if (stillIdle() && document.getElementById('shadow_select_chat_popup')?.style.display === 'block'
            && [...paths].some(path => path.startsWith(directory))) await displayPastChats();
    } else if (!file && document.querySelector('#chat .welcomePanel')) {
        await openWelcomeScreen({ force: true });
    }
    return true;
}
