# Migrating frontend extensions from SillyTavern

**English** · [简体中文](Migration.md)

After modifying messages, save them with `await SillyTavern.getContext().saveChat()`. Extension settings can be stored separately per chat or across all chats.

## Step 1: Initialize the API

```js
await (window.__TAURITAVERN__?.ready ?? window.__TAURITAVERN_MAIN_READY__);
const api = window.__TAURITAVERN__.api.chat;
const handle = api.current.handle();
```

> 💡 **Compatibility with both platforms**: Check the runtime with `if (window.__TAURITAVERN__)` so that the same extension can work on both SillyTavern and VeridisTavern.

## Step 2: Replace "find the last message"

```js
const hit = await handle.locate.findLastMessage({
  role: 'assistant',
  hasExtraKeys: ['MyExtData'],
  scanLimit: 2000,
});
// hit = { index, message } 或 null
```

## Step 3: Replace keyword search

```js
const hits = await handle.searchMessages({
  query: '关键词 或 中文短语',
  limit: 20,
  filters: { role: 'assistant', scanLimit: 5000 },
});
```

## Step 4: Migrate data persistence

### Large data → `store.*`

```js
await handle.store.setJson({
  namespace: 'my-ext',
  key: 'index',
  value: hugeJsonObject,
});
```

Stored independently, without increasing the chat file size.

### Small configuration → `metadata.*`

```js
await handle.metadata.setExtension({
  namespace: 'my-ext',
  value: { lastProcessedFloor: 42, enabled: true },
});
```

Stored in `chat_metadata.extensions[namespace]`, with clear semantics.

## Step 5: Index semantics

If your extension persists progress such as "the last processed message number", make sure to use **absolute indices**:

```js
const info = await api.current.windowInfo();
const total = info.totalCount;       // 全量消息数
const absIndex = info.windowStartIndex + chatIndex;  // 当前固定等于 chatIndex
```

> ⚠️ Use 0-based absolute message indices when persisting progress; the JSONL header is not counted.

## Step 6 (optional): Iterate through history

If you do need to iterate over historical messages, use paginated reads:

```js
let page = await handle.history.tail({ limit: 100 });
while (true) {
  for (const msg of page.messages) { /* 处理消息 */ }
  if (!page.hasMoreBefore) break;
  page = await handle.history.before(page, { limit: 100 });
}
```
