// @ts-check

/** @typedef {{ messageId: number; element: HTMLElement }} DomProjectionEntry */

// Sending and deleting bring these last messages into view; style.css keeps them rendered.
const CHAT_END_MESSAGES = 3;

/** @param {HTMLElement} root */
function directMessages(root) {
    return /** @type {HTMLElement[]} */ ([...root.querySelectorAll(':scope > .mes')]);
}

/**
 * Owns only direct `.mes` children. Auxiliary children such as style pins,
 * welcome content and the static Show More control keep their existing owners.
 *
 * @param {{
 *   root: HTMLElement;
 *   onExternalRemoval?: (elements: HTMLElement[]) => void;
 * }} deps
 */
export function createChatDomAdapter({
    root,
    onExternalRemoval,
}) {
    if (!(root instanceof HTMLElement)) {
        throw new TypeError('ChatSurface root must be an HTMLElement');
    }
    if (onExternalRemoval !== undefined && typeof onExternalRemoval !== 'function') {
        throw new TypeError('ChatSurface onExternalRemoval must be a function');
    }

    const observer = new MutationObserver((records) => {
        /** @type {HTMLElement[]} */
        const externalRemovals = [];
        for (const record of records) {
            if (record.target !== root) {
                continue;
            }
            for (const node of record.removedNodes ?? []) {
                if (node instanceof HTMLElement && node.matches('.mes')) {
                    externalRemovals.push(node);
                }
            }
        }
        if (externalRemovals.length > 0) {
            onExternalRemoval?.(externalRemovals);
        }
    });

    observer.observe(root, { childList: true });

    /** @param {DomProjectionEntry[]} entries */
    function remove(entries) {
        for (const { element } of entries) {
            if (element.parentElement !== root) {
                continue;
            }
            element.remove();
        }
    }

    /** @param {HTMLElement} element @param {number} messageId */
    function setMessageId(element, messageId) {
        element.setAttribute('mesid', String(messageId));
        const display = element.querySelector('.mesIDDisplay');
        if (display instanceof HTMLElement) {
            display.textContent = `#${messageId}`;
        }
    }

    /** @param {HTMLElement} element */
    function nextDirectMessage(element) {
        let sibling = element.nextElementSibling;
        while (sibling) {
            if (sibling.matches('.mes')) {
                return sibling;
            }
            sibling = sibling.nextElementSibling;
        }
        return null;
    }

    /** @param {DomProjectionEntry[]} desired */
    function reorderRetained(desired) {
        /** @type {HTMLElement | null} */
        let next = null;
        for (let index = desired.length - 1; index >= 0; index -= 1) {
            const entry = desired[index];
            if (!entry) {
                throw new Error(`ChatSurface DOM projection is missing entry ${index}`);
            }
            const element = entry.element;
            if (element.parentElement !== root) {
                continue;
            }
            if (nextDirectMessage(element) !== next) {
                if (next) {
                    next.before(element);
                } else {
                    root.append(element);
                }
            }
            next = element;
        }
    }

    /** @param {DomProjectionEntry[]} desired */
    function insertDetachedRuns(desired) {
        let cursor = 0;
        while (cursor < desired.length) {
            const entry = desired[cursor];
            if (!entry) {
                throw new Error(`ChatSurface DOM projection is missing entry ${cursor}`);
            }
            if (entry.element.parentElement === root) {
                cursor += 1;
                continue;
            }

            /** @type {HTMLElement[]} */
            const run = [];
            while (cursor < desired.length) {
                const candidate = desired[cursor];
                if (!candidate || candidate.element.parentElement === root) {
                    break;
                }
                run.push(candidate.element);
                cursor += 1;
            }

            const nextEntry = desired[cursor];
            const nextRetained = nextEntry?.element.parentElement === root
                ? nextEntry.element
                : null;
            if (nextRetained) {
                nextRetained.before(...run);
            } else {
                root.append(...run);
            }
        }
    }

    /** @param {{ removed: DomProjectionEntry[]; desired: DomProjectionEntry[] }} change */
    function validateCommit({ removed, desired }) {
        const desiredElements = desired.map(entry => entry.element);
        const removedElements = removed.map(entry => entry.element);
        const desiredSet = new Set(desiredElements);
        if (desiredSet.size !== desiredElements.length) {
            throw new Error('ChatSurface DOM projection contains a duplicate element');
        }
        if (new Set(desired.map(entry => entry.messageId)).size !== desired.length) {
            throw new Error('ChatSurface DOM projection contains a duplicate mesid');
        }
        if (removedElements.some(element => desiredSet.has(element))) {
            throw new Error('ChatSurface DOM projection removes and retains the same element');
        }
        for (const element of removedElements) {
            if (element.parentElement !== root) {
                throw new Error('ChatSurface cannot remove a message outside its root');
            }
        }
        for (const element of desiredElements) {
            if (element.isConnected && element.parentElement !== root) {
                throw new Error('ChatSurface desired message is connected outside its root');
            }
        }

        const expectedCurrent = new Set([
            ...removedElements,
            ...desiredElements.filter(element => element.parentElement === root),
        ]);
        const current = directMessages(root);
        if (current.length !== expectedCurrent.size || current.some(element => !expectedCurrent.has(element))) {
            throw new Error('ChatSurface DOM root diverged from the committed residency set');
        }
    }

    /** @param {DomProjectionEntry[]} desired */
    function assertCommitted(desired) {
        const current = directMessages(root);
        if (
            current.length !== desired.length
            || desired.some((entry, index) => current[index] !== entry.element)
            || desired.some(entry => entry.element.getAttribute('mesid') !== String(entry.messageId))
        ) {
            throw new Error('ChatSurface committed DOM projection is inconsistent');
        }
    }

    /**
     * Commits the complete message projection while leaving auxiliary children
     * untouched. Walking backwards keeps already-correct retained runs stable.
     *
     * @param {{ removed: DomProjectionEntry[]; desired: DomProjectionEntry[] }} change
     */
    function commit({ removed, desired }) {
        validateCommit({ removed, desired });

        remove(removed);
        for (const entry of desired) {
            setMessageId(entry.element, entry.messageId);
        }

        reorderRetained(desired);
        insertDetachedRuns(desired);
    }

    /** @param {number} finalMessageId */
    function syncChatEnd(finalMessageId) {
        for (const element of directMessages(root)) {
            const messageId = Number(element.getAttribute('mesid'));
            element.classList.toggle('last_mes', messageId === finalMessageId);
            element.toggleAttribute('data-tt-chat-end', messageId > finalMessageId - CHAT_END_MESSAGES);
        }
    }

    /** @param {Iterable<HTMLElement>} elements */
    function discard(elements) {
        const discarded = new Set(elements);
        for (const element of discarded) {
            element.remove();
        }
    }

    function clearMessages() {
        discard(directMessages(root));
    }

    function clearAll() {
        clearMessages();
        root.replaceChildren();
    }

    return Object.freeze({
        root,
        validateCommit,
        assertCommitted,
        commit,
        clearMessages,
        clearAll,
        discard,
        syncChatEnd,
        dispose: () => observer.disconnect(),
    });
}
