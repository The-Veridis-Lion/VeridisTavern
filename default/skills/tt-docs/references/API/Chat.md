# `window.__TAURITAVERN__.api.chat` — API 参考

**简体中文** · [English](Chat.en.md)

## 0. 快速上手

```js
await (window.__TAURITAVERN__?.ready ?? window.__TAURITAVERN_MAIN_READY__);
const api = window.__TAURITAVERN__.api.chat;
const handle = api.current.handle();
```

## 1. 核心入口

`getContext().chat` 中的消息按历史顺序排列。按需加载的历史候选槽位可能是 `null`，此时可用下面的读取接口获取完整内容。

| 方法 | 返回值 | 说明 |
| --- | --- | --- |
| `api.open(ref)` | `ChatHandle` | 打开指定聊天 |
| `api.current.ref()` | `ChatRef` | 当前聊天的引用 |
| `api.current.handle()` | `ChatHandle` | 当前聊天的操作句柄 |
| `api.current.windowInfo()` | `Promise<WindowInfo>` | 当前完整历史的兼容状态信息 |

**`ChatRef` 类型**：

- 角色聊天：`{ kind: 'character', characterId, fileName }`
- 群聊：`{ kind: 'group', chatId }`

**`WindowInfo` 类型**：

| 字段 | 说明 |
| --- | --- |
| `mode` | 固定为 `'off'` |
| `chatKind` | `'character' \| 'group'` |
| `chatRef` | 当前 `ChatRef` |
| `totalCount` | 聊天总消息数（不含 header） |
| `windowStartIndex` | 固定为 `0` |
| `windowLength` | 完整消息数，与 `totalCount` 相同 |

`windowInfo()` 保留 Promise 与字段形状是为了稳定公开 ABI；它不触发后端 summary 查询，也不对应可配置加载模式。消息数组索引就是绝对索引：

```js
const info = await api.current.windowInfo();
const absIndex = info.windowStartIndex + chatIndex; // 等同于 chatIndex
```

## 2. ChatHandle 能力

通过 `api.open(ref)` 或 `api.current.handle()` 获取 `ChatHandle`。

---

### `locate.findLastMessage()` — 精准定位，不再手动遍历

```js
const hit = await handle.locate.findLastMessage({
  role: 'assistant',                              // 可选：限定角色
  hasExtraKeys: ['myExtensionData'],     // 可选：消息必须包含的 extra 键
  scanLimit: 2000,                                 // 可选：最多扫描多少条
});
```

**返回值**：
- 命中：`{ index, message }` — 绝对索引 + 原始消息对象
- 未命中：`null`

---

### `searchMessages()` — 内置全文检索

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

**返回 `SearchHit[]`**：

| 字段 | 说明 |
| --- | --- |
| `index` | 绝对索引（0-based） |
| `score` | 匹配评分（0~1，越大越匹配） |
| `snippet` | 可直接用于 UI 展示的短片段 |
| `role` | `'user' \| 'assistant' \| 'system' \| 'tool'` |
| `text` | 命中消息的完整 `mes` 文本 |

`filters.scanLimit` 限定从末尾向前扫描的消息条数。

---

### `store.*` — 扩展数据持久化

每个聊天都有独立的 JSON 存储。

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

兼容：`updateJSON()` 是 `updateJson()` 的别名；`updateKey()` 是 `renameKey()` 的别名。

**适用场景**：表格、索引、数据库快照等大 JSON 数据。数据与消息彻底解耦，不会膨胀聊天文件。

---

### `metadata.*` — 轻量配置存储

适合存储进度、配置项、短摘要等小状态：

```js
// 读取 chat 元数据
const meta = await handle.metadata.get();

// 写入扩展配置
await handle.metadata.setExtension({ namespace: 'my-ext', value: { lastFloor: 42 } });

// 删除（value 设为 null）
await handle.metadata.setExtension({ namespace: 'my-ext', value: null });
```

数据存储在 `chat_metadata.extensions[namespace]` 中，与聊天文件一同迁移。每次调用只修改指定 namespace，不自动合并到当前页面的活 metadata。

---

### `summary()` / `stableId()`

```js
// 获取聊天摘要（不需要加载完整消息）
const summary = await handle.summary({ includeMetadata: true });

// 获取可持久化的稳定 ID
const id = await handle.stableId();
```

`summary()` 默认只返回轻量摘要。`includeMetadata: true` 返回完整 metadata，读取成本随返回数据大小增长。摘要中的 `character_name` 是角色聊天的 `characterId`，群聊为空串。

---

### `history.*` — 按需分页读取

扩展希望以有界页面处理历史、避免再创建一份全量数组时使用：

```js
let page = await handle.history.tail({ limit: 100 });
while (page.hasMoreBefore) {
  // page.messages: ChatMessage[]
  // page.startIndex: 本页首条消息的绝对索引
  page = await handle.history.before(page, { limit: 100 });
}
```

| 方法 | 说明 |
| --- | --- |
| `history.tail({ limit })` | 获取最新的 N 条消息 |
| `history.before(page, { limit })` | 向前翻一页 |
| `history.beforePages(page, { limit, pages })` | 一次拉多页（减少 IPC 往返，移动端推荐） |

返回值包含 `startIndex`（本页首条消息的绝对索引，0-based）和 `hasMoreBefore`（是否还有更早的消息）。
