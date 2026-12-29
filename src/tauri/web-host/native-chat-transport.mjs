// Transfer the native chat payload as bounded frames under one server-side
// commit handle; never retry finish automatically after an ambiguous response.
function base64(bytes) {
    let binary = '';
    for (let i = 0; i < bytes.length; i += 8192)
        binary += String.fromCharCode(...bytes.subarray(i, i + 8192));
    return btoa(binary);
}
function json(response, phase) {
    if (response.status !== 200)
        throw Error(`Remote commit failed: ${response.status} (${phase})`);
    return JSON.parse(response.body);
}
export async function commitRemoteChat(rpc, payload, text) {
    if (payload.force)
        throw Error('Force-write is unavailable from browser');
    const first = text == null ? payload.chat?.[0] : JSON.parse(text.split('\n', 1)[0]);
    const integrity = first?.chat_metadata?.integrity;
    if (typeof integrity !== 'string' || !integrity)
        throw Error('Missing chat integrity');
    const bytes = new TextEncoder().encode(text ?? payload.chat.map(record => JSON.stringify(record)).join('\n'));
    const target = payload.chat_id !== undefined
        ? { chat_id: payload.chat_id }
        : { avatar_url: payload.avatar_url, file_name: payload.file_name };
    return upload(rpc, 'chatWriteBegin', { ...target, integrity }, bytes);
}
export function commitRemoteWorld(rpc, text) {
    return upload(rpc, 'worldWriteBegin', {}, new TextEncoder().encode(text));
}
// Negotiate per frame so older hosts, raw JSONL offsets and aborts keep working.
async function frame(bytes, offset, opened) {
    const raw = bytes.subarray(offset, offset + opened.max_frame_bytes);
    if (opened.gzip_frame_bytes > opened.max_frame_bytes && raw.length >= 32768
        && typeof CompressionStream === 'function') {
        const input = bytes.subarray(offset, offset + opened.gzip_frame_bytes);
        const stream = new Blob([input]).stream().pipeThrough(new CompressionStream('gzip'));
        const packed = new Uint8Array(await new Response(stream).arrayBuffer());
        if (packed.length < raw.length)
            return { data: base64(packed), gzip: true, length: input.length };
    }
    return { data: base64(raw), length: raw.length };
}
async function upload(rpc, begin, meta, bytes) {
    const opened = json(await rpc(begin, { ...meta, expected_size: bytes.length }), begin);
    let offset = 0;
    try {
        while (offset < bytes.length) {
            const { data, gzip, length } = await frame(bytes, offset, opened);
            const result = json(await rpc('writeChunk', { commit: opened.commit, offset, data, gzip }), 'writeChunk');
            if (result.offset !== offset + length)
                throw Error('Invalid commit offset');
            offset = result.offset;
        }
        const result = await rpc('writeFinish', { commit: opened.commit, expected_size: bytes.length });
        json(result, 'writeFinish');
        return result;
    }
    catch (error) {
        await rpc('writeAbort', { commit: opened.commit }).catch(() => { });
        throw error;
    }
}
