---
name: tt-docs
description: VeridisTavern 扩展开发参考。编写插件、适配现有扩展或查询公开 API 时使用。
license: AGPL-3.0
---

# VeridisTavern 扩展 API

在扩展的异步函数中等待宿主就绪。先检查需要的接口是否可用，再调用它。

```js
await (window.__TAURITAVERN__?.ready ?? window.__TAURITAVERN_MAIN_READY__);
const store = window.__TAURITAVERN__?.api?.extension?.store;
if (store) {
    const saved = await store.tryGetJson({ namespace: 'my-extension', key: 'settings' });
    const settings = saved.found ? saved.value : {};
}
```

把 `my-extension` 换成自己的扩展标识。需要写入时使用同一命名空间和键。

## 按功能查阅

- `references/API/README.md` · 插件 API 入口与示例
- `references/API/Migration.md` · 适配现有的 SillyTavern 扩展
- `references/API/Chat.md` · 读取、检索聊天记录，保存单个聊天的数据
- `references/API/Extension.md` · 保存扩展设置和文件
- `references/API/WorldInfo.md` · 查询世界书激活结果，定位世界书条目
- `references/API/Macros.md` · 注册、调用宏
- `references/API/ChatSurface.md` · 在消息中显示扩展内容，响应消息变化
- `references/API/Layout.md` · 读取可用的屏幕区域，适配手机界面
- `references/API/Database.md` · 管理本地数据库，搜索文本和向量
