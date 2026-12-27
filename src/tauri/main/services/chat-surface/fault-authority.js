// @ts-check

/** @param {unknown} value */
function toError(value) {
    return value instanceof Error ? value : new Error(String(value));
}

export function createChatSurfaceFaultAuthority() {
    /** @type {Error | null} */
    let current = null;

    /** @param {unknown} value */
    function set(value) {
        if (current === null) {
            current = toError(value);
        }
        return current;
    }

    return Object.freeze({
        get current() { return current; },
        set,
        clear: () => { current = null; },
    });
}
