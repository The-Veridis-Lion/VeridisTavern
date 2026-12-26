import { getMediaIndex } from '../../script.js';
import { MEDIA_TYPE } from '../../scripts/constants.js';
import { encodeBytesToBase64 } from '../main/binary-utils.js';

const MAX_BYTES = 8 * 1024 * 1024;
const TYPES = new Set(['image/png', 'image/jpeg', 'image/gif', 'image/webp']);

// Accept the upload API's user/images/ and the renderer's /user/images/ forms.
// No remote URL, traversal, double encoding, query string or SVG is forwarded.
export function messageImage(message) {
    const media = message.extra?.media?.[getMediaIndex(message)];
    if (media?.type !== MEDIA_TYPE.IMAGE || typeof media.url !== 'string') return;
    const path = media.url.startsWith('user/images/') ? '/' + media.url : media.url;
    if (!path.startsWith('/user/images/') || !/\.(png|jpe?g|gif|webp)$/i.test(path)) {
        return;
    }

    try {
        const segments = path.slice('/user/images/'.length).split('/').map(decodeURIComponent);
        if (segments.some(name => !name || /[. ]$/.test(name)
            || /[\\/%?#:]/.test(name) || [...name].some(c => c.charCodeAt(0) < 32))) {
            return;
        }
        return '/user/images/' + segments.map(encodeURIComponent).join('/');
    } catch {
        // A malformed attachment must not make the rest of the conversation unreadable.
        return;
    }
}

export async function readImage(url, signal) {
    const response = await fetch(url, { redirect: 'error', cache: 'no-store', signal });
    const mime = response.headers.get('content-type')?.split(';')[0].trim().toLowerCase();
    if (!response.ok || !response.body || !TYPES.has(mime)
        || Number(response.headers.get('content-length')) > MAX_BYTES) {
        await response.body?.cancel();
        throw new Error('Image unavailable');
    }

    const reader = response.body.getReader();
    const chunks = [];
    let length = 0;
    for (;;) {
        const { value, done } = await reader.read();
        if (done) break;
        length += value.byteLength;
        if (length > MAX_BYTES) {
            await reader.cancel();
            throw new Error('Image too large');
        }
        chunks.push(value);
    }
    if (!length) throw new Error('Empty image');
    const bytes = new Uint8Array(await new Blob(chunks).arrayBuffer());
    return { mime, base64: encodeBytesToBase64(bytes) };
}
