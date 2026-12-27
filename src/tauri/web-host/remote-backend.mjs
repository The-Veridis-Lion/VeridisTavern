import { commitRemoteChat, commitRemoteWorld } from './native-chat-transport.mjs';
const routes = Object.freeze({
    'GET /version': 'version',
    'POST /api/settings/get': 'settingsRead',
    'POST /api/settings/save': 'settingsWrite',
    'POST /api/characters/all': 'characterList',
    'POST /api/characters/get': 'characterRead',
    'POST /api/characters/chats': 'chatList',
    'POST /api/characters/merge-attributes': 'chatSelect',
    'POST /api/groups/all': 'groupList',
    'POST /api/avatars/get': 'avatarList',
    'POST /api/secrets/read': 'providerPresence',
    'POST /api/backgrounds/all': 'backgroundList',
    'POST /api/backgrounds/folders': 'backgroundFolderList',
    'POST /api/image-metadata/all': 'backgroundMetadata',
    'GET /api/extensions/discover': 'extensionsList',
    'POST /api/quick-replies/save': 'quickReplyWrite',
    'POST /api/tokenizers/openai/batch': 'tokenBatch',
    'POST /api/tokenizers/openai/prefixes': 'tokenPrefixes',
    'POST /api/chats/get': 'chatRead',
    'POST /api/chats/search': 'chatSearch',
    'POST /api/chats/group/search': 'groupSearch',
    'POST /api/chats/recent': 'recentChats',
    'POST /api/chats/group/recent': 'recentGroupChats',
    'POST /api/chats/save': 'chatWrite',
    'POST /api/themes/save': 'themeWrite',
    'POST /api/backends/chat-completions/status': 'generationStatus',
    'POST /api/backends/chat-completions/generate': 'generationStart',
    'POST /api/worldinfo/get': 'worldRead',
    'POST /api/worldinfo/edit': 'worldWrite',
});
export async function pairRemote({ fetcher = fetch.bind(window), tab, onExpired, onOffline } = {}) {
    let csrf;
    const headers = () => ({ 'X-VT-Tab': tab, ...(csrf ? { 'X-VT-CSRF': csrf } : {}) });
    async function call(path, method = 'GET', body) {
        const controller = new AbortController();
        const timeout = setTimeout(() => controller.abort(), 10000);
        try {
            const r = await fetcher(path, { signal: controller.signal, method, mode: 'same-origin', referrerPolicy: 'same-origin', headers: { ...headers(), ...(body === undefined ? {} : { 'Content-Type': 'application/json' }) }, body: body === undefined ? undefined : JSON.stringify(body), credentials: 'same-origin', cache: 'no-store' });
            if (!r.ok)
                throw new Error('Remote access ' + r.status);
            return await r.json();
        }
        finally {
            clearTimeout(timeout);
        }
    }
    const state = await call('/status');
    if (state.state !== 'approved')
        return null;
    csrf = state.csrf;
    const profile = state.fullProfile;
    let browserSettings = null;
    function local(body) { return { status: 200, headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) }; }
    async function rpc(operation, payload) {
        const response = await fetcher('/capability', { method: 'POST', mode: 'same-origin', referrerPolicy: 'same-origin', headers: { ...headers(), 'Content-Type': 'application/json' }, body: JSON.stringify({ id: crypto.randomUUID(), operation, payload }), credentials: 'same-origin', cache: 'no-store' });
        const body = await response.text();
        return { status: response.status, headers: Object.fromEntries(response.headers), body };
    }
    function streamFor(stream) {
        const encoder = new TextEncoder();
        let after = 0, closed = false;
        async function close() { if (!closed) {
            closed = true;
            await write(() => rpc('generationClose', { stream }));
        } }
        return new ReadableStream({
            async pull(controller) {
                try {
                    const response = await rpc('generationRead', { stream, after });
                    if (response.status !== 200)
                        throw Error('Generation connection lost');
                    const result = JSON.parse(response.body);
                    for (const event of result.events) {
                        if (event.seq <= after)
                            continue;
                        after = event.seq;
                        if (event.type === 'chunk')
                            controller.enqueue(encoder.encode('data: ' + event.data + '\n\n'));
                        else if (event.type === 'error')
                            throw Error('Generation failed on computer');
                    }
                    if (result.status !== 'running') {
                        controller.enqueue(encoder.encode('data: [DONE]\n\n'));
                        controller.close();
                        await close();
                    }
                }
                catch (error) {
                    controller.error(error);
                    await close().catch(() => { });
                }
            },
            cancel: close
        });
    }
    // One writer lease has one native upload slot. Hold it for the entire
    // upload so a plugin's metadata save cannot interrupt a world book save.
    let writes = Promise.resolve();
    function write(action) {
        const result = writes.then(() => {
            if (closed) throw new Error('This browser no longer controls the chat');
            return action();
        });
        writes = result.catch(() => {});
        return result;
    }
    let checking = false, closed = false;
    async function check() {
        if (checking || closed || document.hidden)
            return;
        checking = true;
        try {
            const current = await call('/status');
            if (closed)
                return;
            if (current.state !== 'approved' || current.csrf !== csrf) {
                stop();
                onExpired(current);
            }
            else
                onOffline(false);
        }
        catch {
            if (!closed)
                onOffline(true);
        }
        finally {
            checking = false;
        }
    }
    const heartbeat = setInterval(check, 15000);
    window.addEventListener('online', check);
    window.addEventListener('pageshow', check);
    document.addEventListener('visibilitychange', check);
    function stop() {
        closed = true;
        clearInterval(heartbeat);
        window.removeEventListener('online', check);
        window.removeEventListener('pageshow', check);
        document.removeEventListener('visibilitychange', check);
    }
    return {
        platform: state.platform,
        async commitChatPayload(address, text, force) {
            await write(() => commitRemoteChat(rpc, { ...address, force }, text));
        },
        async handle({ method, url, body }) {
            const operation = Object.hasOwn(routes, method + ' ' + url) ? routes[method + ' ' + url] : null;
            if (!operation)
                throw { Unsupported: 'Browser host operation is not available' };
            if (operation === 'worldWrite')
                return write(() => commitRemoteWorld(rpc, body));
            const payload = typeof body === 'string' ? JSON.parse(body) : body;
            // Browser presentation settings live only in this tab. Native privileged
            // configuration and credentials are never modified by these startup saves.
            if (operation === 'settingsRead') {
                if (!browserSettings) {
                    const response = await rpc(operation, payload);
                    if (response.status !== 200)
                        return response;
                    browserSettings = JSON.parse(response.body);
                    const settings = JSON.parse(browserSettings.settings);
                    if (profile) {
                        // The server owns the immutable actual provider plan; the page is
                        // configured as a generic compatible provider only to enable chat composer.
                        settings.main_api = 'openai';
                        settings.oai_settings.custom_url = 'https://browser-managed.invalid/v1';
                        settings.oai_settings.custom_model = profile.model;
                        settings.oai_settings.chat_completion_source = 'custom';
                    }
                    browserSettings.settings = JSON.stringify(settings);
                }
                return local(browserSettings);
            }
            if (operation === 'settingsWrite' && browserSettings) {
                browserSettings.settings = JSON.stringify(payload);
                return local({ result: 'ok' });
            }
            if (operation === 'themeWrite' && browserSettings) {
                browserSettings.themes = [...(browserSettings.themes || []).filter(theme => theme.name !== payload.name), payload];
                return local({ ok: true });
            }
            if (operation === 'quickReplyWrite' && browserSettings) {
                browserSettings.quickReplyPresets = [...(browserSettings.quickReplyPresets || []).filter(x => x.name !== payload.name), payload];
                return local({ ok: true });
            }
            if (operation === 'generationStatus')
                return profile ? rpc(operation, { profile: profile.id }) : { status: 403, headers: {}, body: 'Provider not connected on computer' };
            if (operation === 'generationStart') {
                if (!profile)
                    return { status: 403, headers: {}, body: 'Provider not connected on computer' };
                const response = await write(() => rpc(operation, { profile: profile.id, messages: payload.messages }));
                if (response.status !== 200)
                    return response;
                const stream = JSON.parse(response.body).stream;
                return { status: 200, headers: { 'content-type': 'text/event-stream' }, body: streamFor(stream) };
            }
            if (operation === 'chatSelect') {
                if (typeof payload?.avatar !== 'string' || typeof payload.chat !== 'string' || Object.keys(payload).length !== 2) {
                    throw { Unsupported: 'Browser host can only select an existing chat' };
                }
                return write(() => rpc(operation, { avatar_url: payload.avatar, file_name: payload.chat }));
            }
            if (operation === 'chatWrite')
                return write(() => commitRemoteChat(rpc, payload));
            return rpc(operation, payload);
        },
        async preview(html) {
            const response = await rpc('previewCreate', { html });
            if (response.status !== 200)
                throw Error('Preview unavailable');
            const { path } = JSON.parse(response.body);
            if (!/^\/vt-preview\/[0-9a-f-]{36}$/i.test(path))
                throw Error('Preview unavailable');
            return path;
        },
        async approvedProvider() {
            if (!profile)
                return null;
            const response = await rpc('generationStatus', { profile: profile.id });
            return response.status === 200 ? profile.model : null;
        },
        async end() {
            await write(() => call('/end', 'POST', {}));
            stop();
        },
    };
}
