// Transfer the native chat payload as bounded frames under one server-side
// commit handle; never retry finish automatically after an ambiguous response.
function base64(bytes) {
    let binary = '';
    for (let i = 0; i < bytes.length; i += 8192)
        binary += String.fromCharCode(...bytes.subarray(i, i + 8192));
    return btoa(binary);
}
function json(response) {
    if (response.status !== 200)
        throw Error('Remote commit failed: ' + response.status);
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
    return upload(rpc, 'chatWriteBegin', { avatar_url: payload.avatar_url, file_name: payload.file_name, integrity }, bytes);
}
export function commitRemoteWorld(rpc, text) {
    return upload(rpc, 'worldWriteBegin', {}, new TextEncoder().encode(text));
}
async function upload(rpc, begin, meta, bytes) {
    const opened = json(await rpc(begin, { ...meta, expected_size: bytes.length }));
    let offset = 0;
    try {
        while (offset < bytes.length) {
            const next = bytes.subarray(offset, offset + Math.min(opened.max_frame_bytes, 128 * 1024));
            const result = json(await rpc('writeChunk', { commit: opened.commit, offset, data: base64(next) }));
            if (result.offset !== offset + next.length)
                throw Error('Invalid commit offset');
            offset = result.offset;
        }
        const result = await rpc('writeFinish', { commit: opened.commit, expected_size: bytes.length });
        json(result);
        return result;
    }
    catch (error) {
        await rpc('writeAbort', { commit: opened.commit }).catch(() => { });
        throw error;
    }
}
