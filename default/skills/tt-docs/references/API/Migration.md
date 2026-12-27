# 从 SillyTavern 迁移前端扩展

**简体中文** · [English](Migration.en.md)

修改消息后用 `await SillyTavern.getContext().saveChat()` 保存。扩展设置可以按会话或全部聊天分别存储。

## 第 1 步：初始化 API

```js
await (window.__TAURITAVERN__?.ready ?? window.__TAURITAVERN_MAIN_READY__);
const api = window.__TAURITAVERN__.api.chat;
const handle = api.current.handle();
```

> 💡 **两端兼容**：用 `if (window.__TAURITAVERN__)` 判断运行环境，让同一个扩展在 SillyTavern 和 VeridisTavern 上都能工作。

## 第 2 步：替换"找最后一条消息"

```js
const hit = await handle.locate.findLastMessage({
  role: 'assistant',
  hasExtraKeys: ['MyExtData'],
  scanLimit: 2000,
});
// hit = { index, message } 或 null
```

## 第 3 步：替换关键词搜索

```js
const hits = await handle.searchMessages({
  query: '关键词 或 中文短语',
  limit: 20,
  filters: { role: 'assistant', scanLimit: 5000 },
});
```

## 第 4 步：迁移数据持久化

### 大数据 → `store.*`

```js
await handle.store.setJson({
  namespace: 'my-ext',
  key: 'index',
  value: hugeJsonObject,
});
```

独立存储，不影响聊天文件大小。

### 小配置 → `metadata.*`

```js
await handle.metadata.setExtension({
  namespace: 'my-ext',
  value: { lastProcessedFloor: 42, enabled: true },
});
```

存储在 `chat_metadata.extensions[namespace]`，语义清晰。

## 第 5 步：索引语义

如果你的扩展会持久化"已处理到第几楼"之类的进度，注意使用**绝对索引**：

```js
const info = await api.current.windowInfo();
const total = info.totalCount;       // 全量消息数
const absIndex = info.windowStartIndex + chatIndex;  // 当前固定等于 chatIndex
```

> ⚠️ 持久化时使用 0-based 绝对消息索引；JSONL header 不计入索引。

## 第 6 步（可选）：历史遍历

如果你确实需要遍历历史消息，使用分页读取：

```js
let page = await handle.history.tail({ limit: 100 });
while (true) {
  for (const msg of page.messages) { /* 处理消息 */ }
  if (!page.hasMoreBefore) break;
  page = await handle.history.before(page, { limit: 100 });
}
```
