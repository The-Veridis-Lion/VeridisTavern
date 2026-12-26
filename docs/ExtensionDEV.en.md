# VeridisTavern extension development guide

**English** · [简体中文](ExtensionDEV.md)

Authors of existing SillyTavern frontend extensions can start with the [migration examples](API/Migration.en.md).

## Installation and loading

Place `manifest.json` at the root of the extension directory, using the `js` field to specify the entry script. For example, if the same directory contains `index.js`, use the following manifest.

```json
{
  "display_name": "阅读助手",
  "version": "1.0.0",
  "js": "index.js"
}
```

- local: `data/default-user/extensions/<folder>`
- global: `data/extensions/third-party/<folder>`
- If the names match, **local takes precedence**.

Resource endpoint: `/scripts/extensions/third-party/<folder>/<path>`

## Wait for the host to be ready

The existing `window.__TAURITAVERN__` interface name is retained. To keep an extension compatible with SillyTavern as well, check for the interface before calling it and fall back to the extension's existing behavior when the interface is unavailable.

```js
await (window.__TAURITAVERN__?.ready ?? window.__TAURITAVERN_MAIN_READY__);
const api = window.__TAURITAVERN__?.api;
if (api?.extension?.store) {
  const settings = await api.extension.store.tryGetJson({
    namespace: 'reading-helper', key: 'settings'
  });
  const enabled = settings.found ? settings.value.enabled : true;
  // 在这里按 enabled 初始化扩展。
}
```

## Read messages and save settings

After opening a chat, use `api.chat.current.handle()` to obtain its handle. Obtain a new handle after switching chats.

- The [chat API](API/Chat.en.md) provides message search, paginated history, and per-chat storage. After modifying chat messages directly, call `await SillyTavern.getContext().saveChat()` to save them.
- [Global storage](API/Extension.en.md) is suitable for extension settings and files. For text, vector, or relationship queries, use the [local database](API/Database.en.md).
- [World Info](API/WorldInfo.en.md) supports subscribing to activation results and opening entries. For custom text replacement, see [extension macros](API/Macros.en.md).

## Display an extension UI

On mobile, lay out content according to the [content viewport](API/Layout.en.md). For processing message contents or mounting interactive components, see [message rendering](API/ChatSurface.en.md). Listeners and timers attached to a message should be cleaned up in the disposal callback.

## Optional extension tools

When users need to invoke extension functionality from a conversation, register a tool once when the extension starts. Use the extension's own identifier for `extensionId`; `contexts` specifies where the tool is available. Users must also select the tool in the corresponding configuration.

```js
if (api?.agent?.tools?.register) {
  await api.agent.tools.register({
    extensionId: 'reading-helper',
    name: 'read_settings',
    description: '读取阅读助手的启用状态。',
    inputSchema: { type: 'object', properties: {} },
    contexts: ['chat', 'session']
  }, async () => {
    const saved = await api.extension.store.tryGetJson({
      namespace: 'reading-helper', key: 'settings'
    });
    return { enabled: saved.found ? saved.value.enabled : true };
  });
}
```

Tool callbacks should return only the data needed for the call. Registering the same tool twice throws an error. When extension settings change, use `api.agent.tools.setEnabled('extension/reading-helper:read_settings', false)` to disable subsequent calls.
