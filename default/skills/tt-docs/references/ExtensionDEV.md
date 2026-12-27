# VeridisTavern 扩展开发指南

**简体中文** · [English](ExtensionDEV.en.md)

已有 SillyTavern 前端扩展的作者可以从[迁移示例](API/Migration.md)开始。

## 安装与加载

扩展目录的根层放置 `manifest.json`，用 `js` 字段指定入口脚本。例如同一目录里有 `index.js` 时，可使用以下清单。

```json
{
  "display_name": "阅读助手",
  "version": "1.0.0",
  "js": "index.js"
}
```

- local：`data/default-user/extensions/<folder>`
- global：`data/extensions/third-party/<folder>`
- 同名时 **local 优先**

资源端点：`/scripts/extensions/third-party/<folder>/<path>`

## 等待宿主就绪

沿用 `window.__TAURITAVERN__` 接口名称。让扩展同时兼容 SillyTavern 时，先检测要调用的接口，在缺少接口时使用扩展原有的处理方式。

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

## 读取消息和保存设置

打开聊天后，用 `api.chat.current.handle()` 获取当前聊天的句柄。切换会话后重新获取句柄。

- [聊天接口](API/Chat.md)提供消息搜索、历史分页和单个聊天的存储。直接修改聊天消息后，调用 `await SillyTavern.getContext().saveChat()` 保存。
- [全局存储](API/Extension.md)适合扩展设置和文件。需要对文本、向量或关系进行检索时，使用[本地数据库](API/Database.md)。
- [世界书](API/WorldInfo.md)支持订阅激活结果并打开条目。自定义文本替换可参考[扩展宏](API/Macros.md)。

## 显示扩展界面

移动端按[内容视口](API/Layout.md)排版。需要处理消息正文或挂载交互组件时，参考[消息渲染](API/ChatSurface.md)。随楼层挂载的监听器和计时器应在释放回调中清理。

## 可选的扩展工具

需要让用户在对话中调用扩展功能时，可在扩展启动时注册一次工具。`extensionId` 使用扩展自己的标识，`contexts` 指定可用场景。用户还需在对应配置中选用该工具。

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

工具回调只返回调用所需的数据。重复注册同一工具会报错。扩展设置改变时，可用 `api.agent.tools.setEnabled('extension/reading-helper:read_settings', false)` 关闭后续调用。

## 1.0.4 的局域网网页

已配对的浏览器运行同一套前端，由权限有限的 Web Host 提供服务。优先使用 SillyTavern 的上下文和事件。已有单聊和世界书可写回电脑，设置、主题和扩展存储的变更只在当前页面有效。原生数据库查询、安装扩展、新建聊天和群聊写入需要回到应用。扩展应检查所需的宿主能力并处理不支持的调用。浏览器中的兼容接口可能存在，具体操作仍可能返回 `Unsupported`。

请将脚本依赖随扩展一起提供。网页主体限制跨站请求。酒馆助手的专用渲染框架只放行符合其来源规则的资源，例如指定 jsDelivr 路径下的脚本。内置 HTML 预览在隔离框架内执行，网络和原生接口均不可用。测试时分别检查启用和禁用扩展时的行为，并用角色卡实际依赖的脚本和资源走一遍手机网页。在桌面端的「局域网网页访问 → 管理手机访问」开启服务，核对两端显示的六位数后批准配对。
