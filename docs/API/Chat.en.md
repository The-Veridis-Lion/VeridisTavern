# `window.__TAURITAVERN__.api.chat` — API Reference

[简体中文](Chat.md) · **English**

## 0. Quick Start

```js
await (window.__TAURITAVERN__?.ready ?? window.__TAURITAVERN_MAIN_READY__);
const api = window.__TAURITAVERN__.api.chat;
const handle = api.current.handle();
```

## 1. Core Entry Points

Messages in `getContext().chat` are arranged in chronological order. Lazily loaded historical candidate slots may be `null`; use the reading interfaces below to retrieve their complete contents.

| Method | Return Value | Description |
| --- | --- | --- |
| `api.open(ref)` | `ChatHandle` | Open the specified chat |
| `api.current.ref()` | `ChatRef` | Reference to the current chat |
| `api.current.handle()` | `ChatHandle` | Operation handle for the current chat |
| `api.current.windowInfo()` | `Promise<WindowInfo>` | Compatibility state information for the current full history |

**`ChatRef` type:**

- Character chat: `{ kind: 'character', characterId, fileName }`
- Group chat: `{ kind: 'group', chatId }`

**`WindowInfo` type:**

| Field | Description |
| --- | --- |
| `mode` | Always `'off'` |
| `chatKind` | `'character' \| 'group'` |
| `chatRef` | Current `ChatRef` |
| `totalCount` | Total chat message count (excluding header) |
| `windowStartIndex` | Always `0` |
| `windowLength` | Full message count, equal to `totalCount` |

`windowInfo()` retains its Promise and field shape to stabilize the public ABI; it does not trigger a backend summary query or represent a configurable loading mode. Message array indices are absolute indices:

```js
const info = await api.current.windowInfo();
const absIndex = info.windowStartIndex + chatIndex; // 等同于 chatIndex
```

## 2. ChatHandle Capabilities

Obtain a `ChatHandle` through `api.open(ref)` or `api.current.handle()`.

---

### `locate.findLastMessage()` — Precise Location Without Manual Iteration

```js
const hit = await handle.locate.findLastMessage({
  role: 'assistant',                              // 可选：限定角色
  hasExtraKeys: ['myExtensionData'],     // 可选：消息必须包含的 extra 键
  scanLimit: 2000,                                 // 可选：最多扫描多少条
});
```

**Return value:**
- Match: `{ index, message }` — absolute index and original message object
- No match: `null`

---

### `searchMessages()` — Built-in Full-Text Search

```js
const hits = await handle.searchMessages({
  query: '是啊，吃什么',
  limit: 20,
  filters: {
    role: 'assistant',          // 可选：限定角色
    startIndex: 100,            // 可选：起始索引
    endIndex: 5000,             // 可选：结束索引
    scanLimit: 5000,            // 可选：从尾部向前最多扫描条数
  },
});
```

**Returns `SearchHit[]`:**
| Field | Description |
| --- | --- |
| `index` | Absolute index (0-based) |
| `score` | Match score (0–1; higher is more relevant) |
| `snippet` | Short excerpt suitable for direct UI display |
| `role` | `'user' \| 'assistant' \| 'system' \| 'tool'` |
| `text` | Complete `mes` text of the matching message |

`filters.scanLimit` limits the number of messages scanned backward from the end.

---

### `store.*` — Persistent Extension Data

Each chat has independent JSON storage.

```js
// 写入
await handle.store.setJson({ namespace: 'my-ext', key: 'index', value: largeData });

// 读取
const data = await handle.store.getJson({ namespace: 'my-ext', key: 'index' });

// 更新（对象会深度合并；非对象会直接替换）
await handle.store.updateJson({
  namespace: 'my-ext',
  key: 'index',
  value: { lastFloor: 42, updatedAt: Date.now() },
});

// 重命名 key
await handle.store.renameKey({
  namespace: 'my-ext',
  key: 'index',
  newKey: 'index-v2',
});

// 列出所有键
const keys = await handle.store.listKeys({ namespace: 'my-ext' });

// 删除
await handle.store.deleteJson({ namespace: 'my-ext', key: 'old-key' });
```

Compatibility: `updateJSON()` is an alias for `updateJson()`; `updateKey()` is an alias for `renameKey()`.

**Use cases:** Large JSON data such as tables, indices, and database snapshots. Data is completely decoupled from messages and will not bloat the chat file.

---

### `metadata.*` — Lightweight Configuration Storage

Suitable for small state such as progress, configuration items, and short summaries:

```js
// 读取 chat 元数据
const meta = await handle.metadata.get();

// 写入扩展配置
await handle.metadata.setExtension({ namespace: 'my-ext', value: { lastFloor: 42 } });

// 删除（value 设为 null）
await handle.metadata.setExtension({ namespace: 'my-ext', value: null });
```

Data is stored in `chat_metadata.extensions[namespace]` and migrates with the chat file. Each call modifies only the specified namespace; it does not automatically merge into the current page's live metadata.

---

### `summary()` / `stableId()`

```js
// 获取聊天摘要（不需要加载完整消息）
const summary = await handle.summary({ includeMetadata: true });

// 获取可持久化的稳定 ID
const id = await handle.stableId();
```

`summary()` returns only a lightweight summary by default. `includeMetadata: true` returns full metadata; read cost grows with the size of the returned data. The summary's `character_name` is the character chat's `characterId` and is an empty string for group chats.

---

### `history.*` — On-Demand Paginated Reads

Use when an extension wants to process history in bounded pages without creating another full array:

```js
let page = await handle.history.tail({ limit: 100 });
while (page.hasMoreBefore) {
  // page.messages: ChatMessage[]
  // page.startIndex: 本页首条消息的绝对索引
  page = await handle.history.before(page, { limit: 100 });
}
```

| Method | Description |
| --- | --- |
| `history.tail({ limit })` | Retrieve the latest N messages |
| `history.before(page, { limit })` | Fetch the preceding page |
| `history.beforePages(page, { limit, pages })` | Fetch multiple pages at once (reduces IPC round trips; recommended on mobile) |

The return value includes `startIndex` (absolute index of the first message on this page, 0-based) and `hasMoreBefore` (whether earlier messages exist).
