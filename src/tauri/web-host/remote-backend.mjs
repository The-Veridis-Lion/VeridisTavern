import { commitRemoteChat, commitRemoteWorld } from './native-chat-transport.mjs';
import { describePresetScripts, sameScriptSources, trackPresetScriptEdits } from './preset-script-layout.mjs';
import { settingsPatch } from './settings-patch.mjs';
const routes = Object.freeze({
    'GET /version': 'version',
    'POST /api/settings/get': 'settingsRead',
    'POST /api/settings/save': 'settingsWrite',
    'POST /api/presets/save': 'reasoningWrite',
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
    'POST /api/chats/group/get': 'groupChatRead',
    'POST /api/chats/search': 'chatSearch',
    'POST /api/chats/group/search': 'groupSearch',
    'POST /api/chats/recent': 'recentChats',
    'POST /api/chats/group/recent': 'recentGroupChats',
    'POST /api/chats/save': 'chatWrite',
    'POST /api/themes/save': 'themeWrite',
    'POST /api/backends/chat-completions/status': 'generationStatus',
    'POST /api/backends/chat-completions/generate': 'generationStart',
    'POST /api/worldinfo/get': 'worldRead',
    'POST /api/worldinfo/list': 'worldList',
    'POST /api/worldinfo/sanitize-name': 'worldName',
    'POST /api/worldinfo/edit': 'worldWrite',
});
const MAX_CREATE_AVATAR_BYTES = 320 * 1024;

async function prepareAvatar(file, crop) {
    if (file.size <= MAX_CREATE_AVATAR_BYTES) return { file, crop };
    const url = URL.createObjectURL(file);
    try {
        const image = new Image();
        image.src = url;
        await image.decode();
        const scale = Math.min(1, 512 / Math.max(image.naturalWidth, image.naturalHeight));
        const canvas = document.createElement('canvas');
        canvas.width = Math.max(1, Math.round(image.naturalWidth * scale));
        canvas.height = Math.max(1, Math.round(image.naturalHeight * scale));
        canvas.getContext('2d').drawImage(image, 0, 0, canvas.width, canvas.height);
        const resized = await new Promise(resolve => canvas.toBlob(resolve, 'image/jpeg', 0.85));
        if (!resized || resized.size > MAX_CREATE_AVATAR_BYTES) throw new Error('Avatar is too large');
        return {
            file: resized,
            crop: crop && {
                x: Math.round(crop.x * scale),
                y: Math.round(crop.y * scale),
                width: Math.max(1, Math.round(crop.width * scale)),
                height: Math.max(1, Math.round(crop.height * scale)),
                want_resize: crop.want_resize,
            },
        };
    } finally {
        URL.revokeObjectURL(url);
    }
}

function avatarBase64(file) {
    return new Promise((resolve, reject) => {
        const reader = new FileReader();
        reader.onload = () => resolve(String(reader.result).split(',', 2)[1]);
        reader.onerror = () => reject(reader.error);
        reader.readAsDataURL(file);
    });
}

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
    const usePresetScriptIntent = trackPresetScriptEdits(document);
    const presetScripts = new Map();
    function rememberPresetScripts(name, preset) {
        if (name && preset && !preset.__vtDeferred) {
            presetScripts.set(name, describePresetScripts(preset.extensions?.tavern_helper?.scripts));
        }
    }
    let browserSettings = null;
    let worldCatalogueDirty = false, worldCatalogueEpoch = 0;
    async function refreshWorldCatalogue() {
        if (!browserSettings || !worldCatalogueDirty) return;
        const epoch = worldCatalogueEpoch;
        try {
            const list = await rpc('worldList', {});
            if (list.status !== 200) throw Error('World catalogue unavailable');
            const rows = JSON.parse(list.body);
            if (!Array.isArray(rows) || rows.some(entry => typeof entry?.file_id !== 'string')) throw Error('Invalid world catalogue');
            if (epoch !== worldCatalogueEpoch) return;
            browserSettings.world_names = rows.map(entry => entry.file_id);
            worldCatalogueDirty = false;
        } catch {
            // The publication receipt remains valid. Keep the existing list
            // and retry a read only; never repeat a document write.
            console.warn('World info saved; catalogue refresh will be retried.');
        }
    }
    let editable, ready = false;
    function local(body) { return { status: 200, headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) }; }
    async function rpc(operation, payload) {
        // Recheck between upload frames too. An iPhone may have slept mid-transfer.
        await ensureAccess();
        let response, body;
        try {
            response = await fetcher('/capability', { method: 'POST', mode: 'same-origin', referrerPolicy: 'same-origin', headers: { ...headers(), 'Content-Type': 'application/json' }, body: JSON.stringify({ id: crypto.randomUUID(), operation, payload }), credentials: 'same-origin', cache: 'no-store' });
            body = await response.text();
        } catch (error) {
            disconnected();
            throw error;
        }
        // A refusal can be specific to this resource. Confirm ownership without
        // repeating the request, especially after losing a commit acknowledgement.
        if (response.status === 403) await check();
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
    let pendingWrites = 0;
    function write(action) {
        pendingWrites++;
        const result = writes.then(ensureAccess).then(action).finally(() => { pendingWrites--; });
        writes = result.catch(() => {});
        return result;
    }
    let checking, closed = false, lastCheck = Date.now();
    function disconnected() {
        lastCheck = -Infinity;
        if (!closed) onOffline?.(true);
    }
    function check() {
        if (closed || checking) return checking;
        const started = Date.now();
        checking = call('/status').then(current => {
            if (closed) return;
            if (current.state !== 'approved' || current.csrf !== csrf) {
                stop();
                onExpired?.(current, pendingWrites > 0);
                return;
            }
            lastCheck = started;
            onOffline?.(false);
        }, disconnected).finally(() => { checking = null; });
        return checking;
    }
    async function ensureAccess() {
        if (checking || Date.now() - lastCheck >= 30000) await check();
        if (closed) throw new Error('This browser no longer controls the chat');
        if (!Number.isFinite(lastCheck)) throw new Error('Computer unavailable');
    }
    function resume() {
        if (document.hidden) {
            lastCheck = -Infinity;
        } else {
            void check();
        }
    }
    const heartbeat = setInterval(() => { if (!document.hidden) void check(); }, 15000);
    window.addEventListener('online', resume);
    window.addEventListener('pageshow', resume);
    document.addEventListener('visibilitychange', resume);
    function stop() {
        closed = true;
        clearInterval(heartbeat);
        window.removeEventListener('online', resume);
        window.removeEventListener('pageshow', resume);
        document.removeEventListener('visibilitychange', resume);
    }
    return {
        platform: state.platform,
        async readUserFile(name) {
            const response = await rpc('userFileRead', { name });
            if (response.status !== 200) return new Response(null, { status: 404 });
            const bytes = Uint8Array.from(atob(JSON.parse(response.body).data), c => c.charCodeAt(0));
            return new Response(bytes, { headers: {
                'Content-Type': 'application/octet-stream',
                'Content-Disposition': 'attachment',
                'X-Content-Type-Options': 'nosniff',
                'Content-Security-Policy': "sandbox; default-src 'none'",
            } });
        },
        async uploadUserFile(name, data) {
            const response = await write(() => rpc('userFileUpload', { name, data }));
            if (response.status !== 200) throw new Error('File upload failed');
            return JSON.parse(response.body);
        },
        async deleteUserFile(path) {
            const match = /^\/users?\/files\/([^/]+)$/.exec(path);
            if (!match) throw new Error('Invalid file path');
            const response = await write(() => rpc('userFileDelete', { name: match[1] }));
            if (response.status !== 200) throw new Error('File deletion failed');
        },
        enableSettingsEdits() { ready = true; },
        async listPersonas() {
            const response = await rpc('personaList', {});
            if (response.status !== 200) throw new Error('Could not load personas');
            return JSON.parse(response.body);
        },
        async uploadPersonaAvatar(file, overwriteName, crop) {
            const prepared = await prepareAvatar(file, crop);
            const payload = {
                avatar: await avatarBase64(prepared.file),
                overwrite_name: overwriteName,
                crop: prepared.crop,
            };
            const response = await write(() => rpc('personaAvatarUpload', payload));
            if (response.status !== 200) throw new Error('Persona avatar upload failed: ' + response.status);
            return JSON.parse(response.body);
        },
        async saveCharacter(dto, file = null, crop = null, avatarUrl = null) {
            // The computer allocates the card identity. Raw card import is a separate operation.
            const { file_name: _fileName, json_data: _rawCard, ...character } = dto;
            const prepared = file && await prepareAvatar(file, crop);
            const payload = {
                avatar_url: avatarUrl,
                character,
                avatar: prepared ? await avatarBase64(prepared.file) : null,
                crop: prepared?.crop ?? null,
            };
            const operation = avatarUrl ? 'characterEdit' : 'characterCreate';
            const response = await write(() => rpc(operation, payload));
            if (response.status !== 200) throw new Error('Character save failed on computer: ' + response.status);
            return JSON.parse(response.body);
        },
        async readCompletionPreset(name) {
            const response = await rpc('completionPresetRead', { name });
            if (response.status !== 200) throw new Error('Could not load preset');
            const preset = JSON.parse(response.body);
            rememberPresetScripts(name, preset);
            return preset;
        },
        async saveCompletionPreset(name, source, changes) {
            const response = await write(() => rpc('completionPresetSave', { name, source, changes }));
            if (response.status === 409) throw new Error('That preset already exists or was changed on the computer.');
            if (response.status !== 200) throw new Error('Could not save preset on computer.');
            const saved = JSON.parse(response.body);
            if (source && presetScripts.has(source)) presetScripts.set(saved.name, presetScripts.get(source));
            return saved;
        },
        async saveCompletionPresetScripts(name, scripts) {
            if (!usePresetScriptIntent(name)) return false;
            const next = describePresetScripts(scripts);
            return write(async () => {
                const saved = presetScripts.get(name);
                if (!saved || !sameScriptSources(saved.sources, next.sources)) {
                    const chinese = navigator.language.toLowerCase().startsWith('zh');
                    throw new Error(chinese ? '请在电脑上添加、移除脚本或修改脚本代码。' : 'Add, remove or change script code on the computer.');
                }
                if (JSON.stringify(saved.layout) === JSON.stringify(next.layout)) return true;
                const response = await rpc('completionPresetSave', {
                    name,
                    source: name,
                    changes: {},
                    script_layout: next.layout,
                });
                if (response.status !== 200) throw new Error('Could not save preset scripts on computer.');
                presetScripts.set(name, next);
                return true;
            });
        },
        async selectGroupChat(groupId, chatId) {
            const response = await write(() => rpc('groupChatSelect', { group_id: String(groupId), chat_id: chatId }));
            if (response.status !== 200) throw Error(`Group chat selection failed: ${response.status}`);
        },
        async commitChatPayload(address, text, force) {
            await write(() => commitRemoteChat(rpc, { ...address, force }, text));
        },
        async handle({ method, url, body }) {
            const operation = Object.hasOwn(routes, method + ' ' + url) ? routes[method + ' ' + url] : null;
            if (!operation)
                throw { Unsupported: 'Browser host operation is not available' };
            if (operation === 'worldWrite') {
                const saved = await write(() => commitRemoteWorld(rpc, body));
                // ST repopulates the world editor from /settings/get after create.
                // Refresh only that catalogue, preserving the live settings revision.
                if (browserSettings && !browserSettings.world_names?.includes(JSON.parse(body).name)) {
                    worldCatalogueDirty = true;
                    worldCatalogueEpoch++;
                    await refreshWorldCatalogue();
                }
                return saved;
            }
            const payload = typeof body === 'string' ? JSON.parse(body) : body;
            if (operation === 'settingsRead') {
                if (!browserSettings) {
                    const response = await rpc(operation, payload);
                    if (response.status !== 200)
                        return response;
                    browserSettings = JSON.parse(response.body);
                    editable = browserSettings.editable;
                    delete browserSettings.editable;
                    const settings = JSON.parse(browserSettings.settings);
                    const name = settings.oai_settings?.preset_settings_openai;
                    const index = browserSettings.openai_setting_names?.indexOf(name) ?? -1;
                    if (index >= 0) rememberPresetScripts(name, JSON.parse(browserSettings.openai_settings[index]));
                    const helper = settings.extension_settings?.tavern_helper;
                    // JSR defaults to resetting context to 2M after startup. The desktop
                    // already applied its optimizations before handing off this session.
                    if (helper && settings.oai_settings?.openai_max_context) {
                        helper.optimize = { ...helper.optimize, maximize_preset_context_length: false };
                    }
                    // JSR counts depth from the end of the entire chat, not the viewport.
                    // Let it render the loaded page, including earlier pages on scroll.
                    // The mobile runtime still limits how many iframes stay mounted.
                    const render = helper?.render;
                    if (render?.enabled && render.depth > 0 && settings.power_user) {
                        const pageSize = Math.max(12, render.depth);
                        settings.power_user.chat_truncation = Math.min(settings.power_user.chat_truncation || 100, pageSize);
                        render.depth = 0;
                    }
                    if (profile) {
                        // Source and format matter for prompt assembly and reply parsing.
                        // The native plan owns the actual connection and credentials.
                        settings.main_api = 'openai';
                        settings.oai_settings.chat_completion_source = profile.source;
                        if (profile.source === 'custom') {
                            settings.oai_settings.custom_url = 'https://browser-managed.invalid/v1';
                            settings.oai_settings.custom_model = profile.model;
                        }
                    }
                    browserSettings.settings = JSON.stringify(settings);
                }
                await refreshWorldCatalogue();
                return local(browserSettings);
            }
            if (operation === 'settingsWrite' && browserSettings) {
                if (ready) {
                    const patch = settingsPatch(JSON.parse(browserSettings.settings), payload, editable);
                    if (Object.keys(patch).length) {
                        const response = await write(() => rpc('settingsPatch', patch));
                        if (response.status !== 200) return response;
                    }
                }
                browserSettings.settings = JSON.stringify(payload);
                return local({ result: 'ok' });
            }
            if (operation === 'reasoningWrite' && browserSettings) return write(async () => {
                const { name, preset } = payload;
                const formats = browserSettings.reasoning ??= [];
                const current = formats.find(item => item.name === name);
                const fields = ({ prefix, suffix, separator = '' }) => ({ name, prefix, suffix, separator });
                const data = fields(preset);
                const response = await rpc(operation, { data, expected: current ? fields(current) : null });
                if (response.status === 200) {
                    if (current) Object.assign(current, data);
                    else formats.push(data);
                }
                return response;
            });
            if (operation === 'themeWrite' && browserSettings) return write(async () => {
                const { custom_css: customCss, ...data } = payload;
                const themes = browserSettings.themes ?? [];
                const current = themes.find(theme => theme.name === data.name);
                if (typeof customCss === 'string' && customCss !== (current?.custom_css ?? '')) {
                    return { status: 403, headers: {}, body: 'Custom CSS can only be saved on the computer.' };
                }
                const baselines = browserSettings.browserThemeBaselines ?? [];
                const expected = baselines.find(theme => theme.name === data.name) ?? null;
                const response = await rpc(operation, { data, expected });
                if (response.status !== 200) return response;
                const { theme } = JSON.parse(response.body);
                browserSettings.themes = [...themes.filter(item => item.name !== data.name), { ...current, ...theme }];
                browserSettings.browserThemeBaselines = [...baselines.filter(item => item.name !== data.name), theme];
                return response;
            });
            if (operation === 'quickReplyWrite' && browserSettings) return write(async () => {
                const sets = browserSettings.quickReplyPresets ?? [];
                const baselines = browserSettings.browserQuickReplyBaselines ?? [];
                const expected = baselines.find(set => set.name === payload.name) ?? null;
                if (!expected && sets.some(set => set.name === payload.name)) {
                    return { status: 403, headers: {}, body: 'This Quick Reply set can only be edited on the computer.' };
                }
                const response = await rpc(operation, { data: payload, expected });
                if (response.status !== 200) return response;
                browserSettings.quickReplyPresets = [...sets.filter(set => set.name !== payload.name), payload];
                browserSettings.browserQuickReplyBaselines = [...baselines.filter(set => set.name !== payload.name), payload];
                return response;
            });
            if (operation === 'generationStatus')
                return profile ? rpc(operation, { profile: profile.id }) : { status: 403, headers: {}, body: 'Provider not connected on computer' };
            if (operation === 'generationStart') {
                if (!profile)
                    return { status: 403, headers: {}, body: 'Provider not connected on computer' };
                const { messages, ...parameters } = payload;
                const response = await write(() => rpc(operation, { profile: profile.id, messages, parameters }));
                if (response.status !== 200)
                    return response;
                if (parameters.stream === false)
                    return response;
                const { stream } = JSON.parse(response.body);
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
