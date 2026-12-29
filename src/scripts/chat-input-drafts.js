const WRITE_DELAY = 250;
const EMPTY_DRAFT = { text: '', start: 0, end: 0, direction: 'none', editorTop: null };

export function composerDraftScope(user, { groupId, avatar, chatId } = {}) {
    return JSON.stringify([user, groupId ? 'group' : avatar ? 'character' : 'home', groupId ? String(groupId) : avatar, chatId]);
}

/**
 * Drafts belong to the composer that was restored, even while an asynchronous
 * chat switch has already changed the application's selected character.
 */
export function installComposerDrafts({ textarea, editor, getScope, getLegacyKey, shouldRestore }) {
    const keyFor = scope => 'veridis:composer:' + scope;
    const visited = new Map();
    let scope = getScope();
    let editorTop = null;
    let timer;
    let restoring = false;

    function read(target) {
        if (visited.has(target)) return visited.get(target);
        if (shouldRestore()) {
            try {
                const draft = JSON.parse(localStorage.getItem(keyFor(target)));
                if (typeof draft?.text === 'string' && Number.isInteger(draft.start) && Number.isInteger(draft.end)) {
                    return draft;
                }
            } catch (error) {
                console.warn('Could not read the saved composer draft.', error.name);
            }
        }
        return EMPTY_DRAFT;
    }

    function write(target, draft) {
        visited.set(target, draft);
        try {
            if (draft.text) localStorage.setItem(keyFor(target), JSON.stringify(draft));
            else localStorage.removeItem(keyFor(target));
            return true;
        } catch (error) {
            console.warn('Could not save the composer draft on this device.', error.name);
            return false;
        }
    }

    let saved = read(scope);

    function snapshot() {
        const expanded = editor.snapshot();
        if (expanded) {
            editorTop = expanded.editorTop;
            return expanded;
        }
        return {
            text: textarea.value,
            start: textarea.selectionStart,
            end: textarea.selectionEnd,
            direction: textarea.selectionDirection,
            editorTop,
        };
    }

    function flush(draft = snapshot()) {
        clearTimeout(timer);
        editorTop = draft.editorTop;
        if (draft.text === saved.text && (!draft.text || (
            draft.start === saved.start && draft.end === saved.end &&
            draft.direction === saved.direction && draft.editorTop === saved.editorTop
        ))) return;
        if (write(scope, draft)) saved = draft;
    }

    function restore(draft) {
        restoring = true;
        try {
            saved = draft;
            editorTop = draft.editorTop ?? null;
            const changed = textarea.value !== draft.text;
            textarea.value = draft.text;
            textarea.setSelectionRange(draft.start, draft.end, draft.direction);
            if (changed) textarea.dispatchEvent(new Event('input', { bubbles: true }));
        } finally {
            restoring = false;
        }
    }

    function changed() {
        if (restoring) return;
        clearTimeout(timer);
        // Clearing the composer on send must also clear its persisted copy.
        if (!textarea.value && !editor.snapshot()) {
            editorTop = null;
            flush();
            return;
        }
        timer = setTimeout(flush, WRITE_DELAY);
    }

    function migrateLegacy() {
        if (!shouldRestore() || saved.text || snapshot().text) return;
        try {
            const key = getLegacyKey();
            const text = localStorage.getItem(key);
            if (!text) return;
            const draft = { ...EMPTY_DRAFT, text, start: text.length, end: text.length };
            if (write(scope, draft)) localStorage.removeItem(key);
            restore(draft);
        } catch (error) {
            console.warn('Could not migrate the previous composer draft.', error.name);
        }
    }

    textarea.addEventListener('input', changed);
    window.addEventListener('pagehide', () => flush());
    document.addEventListener('visibilitychange', () => {
        if (document.hidden) flush();
    });

    if (saved.text) restore(saved);

    return {
        changed,
        flush,
        migrateLegacy,
        isCurrent: () => scope === getScope(),
        getEditorTop: () => editorTop,
        onChatChanged() {
            const next = getScope();
            if (scope === next) return;
            flush();
            editor.close({ reason: 'chat-change' });
            scope = next;
            restore(read(scope));
        },
        rename(from, to) {
            if (from === to || read(to).text || (scope === to && snapshot().text)) return;
            const draft = read(from);
            if (draft.text && write(to, draft)) {
                write(from, EMPTY_DRAFT);
                if (scope === to) restore(draft);
            }
        },
        moveHomeDraft(home, expectedText) {
            const draft = read(home);
            if (scope === home || scope !== getScope() || snapshot().text || draft.text !== expectedText) return false;
            if (write(scope, draft)) write(home, EMPTY_DRAFT);
            restore(draft);
            return true;
        },
    };
}
