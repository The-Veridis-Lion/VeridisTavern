// Only large, compact snapshots with many fields justify keeping a separate
// source slice. Sizes below are UTF-16 code units, not bytes.
const MIN_CHARS = 8192;
const SAMPLE_CHARS = 1024;
const MIN_FIELDS = 8;
const FIELD = '"variables":';
const unread = new WeakMap();

// Check the complete grammar of the skipped value before accepting the chat.
// This recognizes a subset of JSON (compact data, bounded nesting). Anything
// outside it is handled by the native parser, including error reporting.
// ASCII codes used below are the structural punctuation in compact JSON.
const QUOTE = 34, COMMA = 44, COLON = 58, BACKSLASH = 92;
const ARRAY = 91, ARRAY_END = 93, OBJECT = 123, OBJECT_END = 125;
const escape = /["\\/bfnrt]|u[\da-fA-F]{4}/y;
const fraction = /\.\d+(?:[eE][+-]?\d+)?|[eE][+-]?\d+/y;

function stringEnd(text, start) {
    for (let pos = start + 1; pos < text.length; pos++) {
        const code = text.charCodeAt(pos);
        if (code === QUOTE) return pos + 1;
        if (code < 32) return -1;
        if (code === BACKSLASH) {
            escape.lastIndex = pos + 1;
            if (!escape.test(text)) return -1;
            pos = escape.lastIndex - 1;
        }
    }
    return -1;
}

function numberEnd(text, pos) {
    if (text.charCodeAt(pos) === 45) pos++;
    const first = text.charCodeAt(pos) - 48;
    if (!(first >= 0 && first <= 9)) return -1;
    pos++;
    if (first > 0) {
        while (pos < text.length) {
            const digit = text.charCodeAt(pos) - 48;
            if (digit < 0 || digit > 9) break;
            pos++;
        }
    }
    const suffix = text.charCodeAt(pos);
    if (suffix !== 46 && suffix !== 69 && suffix !== 101) return pos;
    fraction.lastIndex = pos;
    return fraction.test(text) ? fraction.lastIndex : -1;
}

function valueEnd(text, start, depth) {
    const first = text.charCodeAt(start);
    if (first === QUOTE) return stringEnd(text, start);
    if (first === 116) return text.startsWith('true', start) ? start + 4 : -1;
    if (first === 110) return text.startsWith('null', start) ? start + 4 : -1;
    if (first === 102) return text.startsWith('false', start) ? start + 5 : -1;
    if (first !== ARRAY && first !== OBJECT) return numberEnd(text, start);
    if (depth >= 64) return -1;
    const close = first === ARRAY ? ARRAY_END : OBJECT_END;
    let pos = start + 1;
    if (text.charCodeAt(pos) === close) return pos + 1;
    while (pos < text.length) {
        if (first === OBJECT) {
            if (text.charCodeAt(pos) !== QUOTE) return -1;
            pos = stringEnd(text, pos);
            if (pos < 0 || text.charCodeAt(pos++) !== COLON) return -1;
        }
        pos = valueEnd(text, pos, depth + 1);
        if (pos < 0) return -1;
        const token = text.charCodeAt(pos++);
        if (token === close) return pos;
        if (token !== COMMA) return -1;
    }
    return -1;
}

// A message owns its snapshot even if it moves or becomes the last message.
// The first synchronous read returns the real object, including every swipe.
// An explicit write supersedes the old value without loading it.
function deferVariables(message, snapshot) {
    let resolved;
    function publish(value) {
        const descriptor = Object.getOwnPropertyDescriptor(message, 'variables');
        if (descriptor?.get === read && descriptor.configurable) {
            Object.defineProperty(message, 'variables', {
                value, writable: true, configurable: true, enumerable: descriptor.enumerable,
            });
        }
        resolved = value;
        unread.delete(read);
    }
    function read() {
        const shared = unread.get(read);
        if (shared) {
            if (shared.raw !== undefined) {
                shared.value = JSON.parse(shared.raw);
                shared.raw = undefined;
            }
            publish(shared.value);
        }
        return resolved;
    }
    Object.defineProperty(message, 'variables', {
        configurable: true, enumerable: true, get: read,
        set(value) {
            if (Object.isFrozen(message)) throw new TypeError('Cannot overwrite frozen message variables');
            publish(value);
        },
    });
    unread.set(read, snapshot);
    return message;
}

export function parseChatMessage(text) {
    if (text.length < MIN_CHARS) return JSON.parse(text);
    const key = text.indexOf(FIELD);
    if (key < 0) return JSON.parse(text);
    const start = key + FIELD.length;
    if (text.length - start < MIN_CHARS || (text[start] !== '[' && text[start] !== '{')) return JSON.parse(text);
    // Dense snapshots create many objects. For a handful of long strings the
    // native parser is cheaper than scanning and retaining a second slice.
    const sample = text.slice(start, start + SAMPLE_CHARS);
    let pos = 0;
    for (let i = 0; i < MIN_FIELDS; i++) {
        const colon = sample.indexOf('":', pos);
        if (colon < 0) return JSON.parse(text);
        pos = colon + 2;
    }
    const end = valueEnd(text, start, 0);
    if (end - start < MIN_CHARS) return JSON.parse(text);

    // Only substitute a unique, literal, top-level field. Ambiguous spellings
    // (including escaped and duplicate keys) retain native last-key semantics.
    const before = text.slice(0, key);
    const after = text.slice(end);
    if (before.includes('"variables"') || after.includes('"variables"') ||
        before.includes('\\u') || after.includes('\\u')) return JSON.parse(text);
    const message = JSON.parse(before + FIELD + 'null' + after);
    if (!message || !Object.hasOwn(message, 'variables') || message.variables !== null) return JSON.parse(text);
    return deferVariables(message, { raw: text.slice(start, end) });
}

// Keep the key order and any enumerable symbols. Accessors supplied by an
// extension must keep their usual evaluation order, so use native operations.
function copyPlainFields(message) {
    const shell = Object.create(null);
    for (const key of Reflect.ownKeys(message)) {
        const own = Object.getOwnPropertyDescriptor(message, key);
        if (!own?.enumerable) continue;
        if (key === 'variables') {
            shell[key] = null;
            continue;
        }
        if (!('value' in own)) return null;
        shell[key] = own.value;
    }
    return shell;
}

// Prompt assembly makes a shallow copy. Both messages must see the same
// nested data, but replacing either property must leave the other one intact.
export function copyMessageForPrompt(message) {
    const field = Object.getOwnPropertyDescriptor(message, 'variables');
    const snapshot = field?.get && unread.get(field.get);
    if (!snapshot || !field.enumerable) return { ...message };
    const shell = copyPlainFields(message);
    return shell ? deferVariables({ ...shell }, snapshot) : { ...message };
}

// Preserve an unread snapshot as a separate string until UTF-8 encoding.
// A null result means the caller must serialize the current message normally.
export function deferredMessageFragments(message) {
    if (!message || typeof message !== 'object') return null;
    const field = Object.getOwnPropertyDescriptor(message, 'variables');
    const raw = field?.get && unread.get(field.get)?.raw;
    if (raw === undefined || !field.enumerable || 'toJSON' in message) return null;

    const shell = copyPlainFields(message);
    if (!shell) return null;
    const text = JSON.stringify(shell);
    // Custom serialization of a sibling can access or replace this field.
    // Never reinsert a snapshot if ownership changed during serialization.
    if (unread.get(field.get)?.raw !== raw || Object.getOwnPropertyDescriptor(message, 'variables')?.get !== field.get) {
        return null;
    }
    const marker = '"variables":null';
    const pos = text.indexOf(marker);
    if (pos < 0 || text.indexOf(marker, pos + 1) >= 0) return null;
    return [text.slice(0, pos + FIELD.length), raw, text.slice(pos + marker.length)];
}
