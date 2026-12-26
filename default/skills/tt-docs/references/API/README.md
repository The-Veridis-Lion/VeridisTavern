# VeridisTavern 插件 API

[编写第一个插件](https://github.com/The-Veridis-Lion/VeridisTavern/blob/main/docs/ExtensionDEV.md) · [迁移现有插件](Migration.md) · [接口类型](https://github.com/The-Veridis-Lion/VeridisTavern/blob/main/src/types.d.ts)

想让插件在用户换聊天时切换笔记，或在手机弹出键盘时调整面板？先按任务找到接口，再点进对应的示例。

## 先试一次

把下面的代码放在插件入口模块里。打开 VeridisTavern 后，控制台会显示当前可用区域的宽和高，单位为 CSS 像素。这个例子无需打开聊天，也不会读写消息。

```js
await (window.__TAURITAVERN__?.ready ?? window.__TAURITAVERN_MAIN_READY__);
const api = window.__TAURITAVERN__?.api;

if (api?.layout?.snapshot) {
    const { width, height } = api.layout.snapshot().viewport;
    console.log(`可用区域 ${width} × ${height}`);
}
```

为兼容 TauriTavern 插件，VeridisTavern 继续使用 `window.__TAURITAVERN__`。如果你的插件也运行在 SillyTavern 里，请先检查所需的方法是否存在。

## 按任务找接口

| 想做什么 | 从哪里开始 |
| --- | --- |
| 读最近几条消息、搜索历史、给一段聊天加笔记 | [`api.chat`](Chat.md) |
| 在一条消息里挂载按钮，消息移除时清理监听器 | [`api.chatSurface`](ChatSurface.md) |
| 跟随窗口、屏幕旋转和手机键盘调整面板大小 | [`api.layout`](Layout.md) |
| 查看上次生成激活了哪些世界书条目，跳转到对应条目 | [`api.worldInfo`](WorldInfo.md) |
| 让所有聊天共用插件设置或文件 | [`api.extension.store`](Extension.md) |
| 为插件建立文本、向量或关系索引 | [`api.db`](Database.md) |
| 注册文本宏，在消息或提示词中展开 | [宏与文本替换](Macros.md) |
| 把已有的 SillyTavern 插件带到四端 | [逐步迁移](Migration.md) |

## 切换聊天时更新消息数

打开一个已有聊天后，接着运行下面的代码。它先显示当前聊天的消息总数，切换聊天后再更新。这里只读取数量，无需遍历聊天正文。

```js
if (api?.chat?.current?.windowInfo && window.SillyTavern?.getContext) {
    const { eventSource, eventTypes } = SillyTavern.getContext();

    async function showCount() {
        const id = SillyTavern.getContext().chatId;
        if (!id) return;
        const { totalCount } = await api.chat.current.windowInfo();
        if (SillyTavern.getContext().chatId === id) {
            console.log(`当前聊天共 ${totalCount} 条消息`);
        }
    }

    eventSource.on(eventTypes.CHAT_CHANGED, showCount);
    await showCount();
    // 如果插件支持热卸载，请在卸载时执行以下操作。
    // eventSource.removeListener(eventTypes.CHAT_CHANGED, showCount);
}
```

`CHAT_CHANGED` 是页面事件。要搜索已保存的历史，请在切换后重新调用 `api.chat.current.handle()`。之前拿到的句柄仍指向原来的聊天。

## 把数据放在哪里

- **每个聊天一份**。例如书签和当前阅读进度，使用[聊天存储](Chat.md)。
- **同一插件共用**。例如面板字号和快捷键，使用[全局存储](Extension.md)。用自己插件的标识作为命名空间。
- **需要检索**。例如按内容查找相似片段，使用[本地数据库](Database.md)。

在创建或销毁界面组件时，为每次订阅安排对应的清理操作。重复打开面板时，同一次点击应该只触发一次处理。
