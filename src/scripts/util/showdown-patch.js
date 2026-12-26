/**
 * Map the marker positions without reading any span. A before listener can
 * supply the values dynamically, in which case the order of reads matters.
 * @param {string} text
 * @param {number} length
 * @returns {{parts: string[], slots: Uint32Array} | null}
 */
function indexHtmlSpans(text, length) {
    if (typeof text !== 'string' || !Number.isInteger(length) || length < 2 || length * 4 > text.length) return null;
    const slots = new Uint32Array(length);
    const parts = [];
    let cursor = 0;
    for (let count = 0; count < length; count++) {
        const start = text.indexOf('\u00a8C', cursor);
        if (start < 0) return null;
        const end = text.indexOf('C', start + 2);
        if (end < 0) return null;
        const key = text.slice(start + 2, end);
        const id = Number(key);
        if (!Number.isInteger(id) || id < 0 || id >= length || String(id) !== key || slots[id]) return null;
        parts.push(text.slice(cursor, start), text.slice(start, end + 1));
        slots[id] = parts.length - 1;
        cursor = end + 1;
    }
    if (text.indexOf('\u00a8C', cursor) !== -1) return null;
    parts.push(text.slice(cursor));
    return { parts, slots };
}

/**
 * Patches showdown to unrestrictedly unhash HTML spans.
 * @param {import('showdown')} showdown The showdown object to patch
 * @param {boolean} [batchHtmlSpans] Restore independent HTML tags in one pass on older WebKit.
 */
export function addShowdownPatch(showdown, batchHtmlSpans = false) {
    showdown.subParser('unhashHTMLSpans', function (text, options, globals) {
        'use strict';
        text = globals.converter._dispatch('unhashHTMLSpans.before', text, options, globals);

        let length = globals.gHtmlSpans.length;
        let batch = batchHtmlSpans ? indexHtmlSpans(text, length) : null;
        for (var i = 0; i < length; ++i, length = globals.gHtmlSpans.length) {
            var repText = globals.gHtmlSpans[i],
                // limiter to prevent infinite loop (assume 10 as limit for recurse)
                limit = 0;

            if (batch) {
                // Independent tags cannot form a new marker across a join.
                if (i < batch.slots.length && typeof repText === 'string' && repText.startsWith('<') &&
                    repText.endsWith('>') && !repText.includes('\u00a8C') && !repText.includes('$')) {
                    batch.parts[batch.slots[i]] = repText;
                    continue;
                }
                // Resume at this tag, keeping previous reads and pending markers.
                text = batch.parts.join('');
                batch = null;
            }

            while (/¨C(\d+)C/.test(repText)) {
                var num = RegExp.$1;
                repText = repText.replace('¨C' + num + 'C', globals.gHtmlSpans[num]);
                if (limit === 10000) {
                    console.error('maximum nesting of 10000 spans reached!!!');
                    break;
                }
                ++limit;
            }
            text = text.replace('¨C' + i + 'C', repText);
        }

        if (batch) text = batch.parts.join('');
        text = globals.converter._dispatch('unhashHTMLSpans.after', text, options, globals);
        return text;
    });
}
