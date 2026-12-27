// @ts-check

/** @typedef {{ indices: readonly number[] }} ChatProjection */

/**
 * Validates a committed projection without silently sorting, deduplicating or
 * clamping it. Callers must make their intended message set explicit.
 *
 * @param {readonly number[]} indices
 * @param {{ count: number }} options
 * @returns {ChatProjection}
 */
export function createChatProjection(indices, { count }) {
    if (!Array.isArray(indices)) {
        throw new TypeError('ChatSurface projection indices must be an array');
    }
    if (!Number.isInteger(count) || count < 0) {
        throw new TypeError('ChatSurface projection count must be a non-negative integer');
    }
    let previous = -1;
    for (const index of indices) {
        if (!Number.isInteger(index)) {
            throw new TypeError(`ChatSurface projection index must be an integer: ${String(index)}`);
        }
        if (index < 0 || index >= count) {
            throw new RangeError(`ChatSurface projection index ${index} is outside [0, ${count})`);
        }
        if (index <= previous) {
            throw new Error('ChatSurface projection indices must be unique and strictly increasing');
        }
        previous = index;
    }

    return Object.freeze({ indices: Object.freeze([...indices]) });
}
