// @ts-check

// The helper uses v-html on an individual nested chunk, then teleports its
// iframe into a .TH-render around each pre. Replacing the chunk disconnects
// every frame even if only the paragraph after a panel has changed.
// Preflight the complete path to each panel before touching the live DOM.
// A different code block or container shape belongs to the helper as usual.

/**
 * @param {Element} current
 * @param {Element} next
 * @param {Array<() => void>} edits
 */
function planUpdate(current, next, edits) {
    const before = Array.from(current.childNodes);
    const after = Array.from(next.childNodes);
    for (let i = 0; i < Math.max(before.length, after.length); i++) {
        const old = before[i];
        const fresh = after[i];
        if (old instanceof Element && old.matches('.TH-render')) {
            const pre = old.querySelector(':scope > pre');
            if (!pre || !(fresh instanceof HTMLPreElement) || pre.textContent !== fresh.textContent) return false;
        } else if (old instanceof Element && old.querySelector('.TH-render')) {
            if (!(fresh instanceof Element) || !old.cloneNode(false).isEqualNode(fresh.cloneNode(false))) return false;
            if (!planUpdate(old, fresh, edits)) return false;
        } else if (!old) {
            if (!fresh) return false;
            edits.push(() => current.append(fresh));
        } else if (!fresh) {
            edits.push(() => old.remove());
        } else if (!old.isEqualNode(fresh)) {
            if (old.nodeType === Node.TEXT_NODE && fresh.nodeType === Node.TEXT_NODE) {
                edits.push(() => { old.nodeValue = fresh.nodeValue; });
            } else {
                edits.push(() => old.replaceWith(fresh));
            }
        }
    }
    return true;
}

/**
 * Only adapt a live, helper-owned nested chunk. Do not intercept innerHTML
 * on any prototype, the message source, the chat, or a top-level frame.
 * The accessor has the same lifetime as that one helper-created div.
 * @param {HTMLElement} wrapper
 */
export function preserveNestedStreamingFrames(wrapper) {
    const chunk = wrapper.closest('.TH-streaming > div');
    if (!(chunk instanceof HTMLDivElement) || chunk === wrapper || Object.hasOwn(chunk, 'innerHTML')) return;
    const native = Object.getOwnPropertyDescriptor(Element.prototype, 'innerHTML');
    if (!native?.get || !native.set || !Object.isExtensible(chunk)) return;
    const write = native.set;
    Object.defineProperty(chunk, 'innerHTML', {
        configurable: true,
        get: native.get,
        set(value) {
            if (this.isConnected && this.parentElement?.classList.contains('TH-streaming') && this.querySelector('.TH-render')) {
                const next = this.cloneNode(false);
                write.call(next, value);
                /** @type {Array<() => void>} */
                const edits = [];
                if (planUpdate(this, next, edits)) {
                    for (const edit of edits) edit();
                    return;
                }
            }
            write.call(this, value);
        },
    });
}
