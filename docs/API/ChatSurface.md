# 消息渲染扩展

**简体中文** · [English](ChatSurface.en.md)

## VeridisTavern 1.0.4 开发版

当前宿主的 `isManagedOwnershipRequired()` 返回 `false`，扩展保留普通渲染方式。仅当宿主明确返回 `true` 时启用托管渲染器。下文的 participant 生命周期适用于启用了该模式的宿主。当前开发版保留已加载的历史消息节点。

需要异步处理正文时，在首次消息投影前调用 `registerContentProcessor({ id, prepare })`。切换聊天时响应取消信号。外部模板依赖变化后调用注册对象的 `refresh()`。持久状态应独立于临时 DOM 节点。

先检测 `api.chatSurface` 是否可用。以下例子中的渲染、观察与清理函数由扩展自己实现。消息对应的页面元素可能随滚动挂载或移除，因此请按组件生命周期释放资源。

```js
const api = window.__TAURITAVERN__?.api?.chatSurface;
const managed = api?.isManagedOwnershipRequired?.() === true;

if (!managed) {
    startLegacyRenderer();
}

const registration = managed ? api.registerParticipant({
    id: 'my-extension/frontend-runtime',
    protocolVersion: api.protocolVersion,

    prepareContent({ content }, claims) {
        rewriteMacros(content);
        for (const source of content.querySelectorAll('[data-my-runtime]')) {
            claims.claim(source, ({ element, mesid, source, signal }) => {
                const runtime = mountRuntime({ element, mesid, source, signal });
                return () => runtime.dispose();
            });
        }
    },

    didMount({ element, signal }) {
        const observer = observeMessage(element);
        return () => observer.disconnect();
    },

    didCommitContent({ content, signal }) {
        return decorateContent(content, signal);
    },
}) : null;

// 扩展发生不可恢复的错误时，在错误处理分支中调用 registration?.fault(error)。
```

`isManagedOwnershipRequired()` 是本页启动时冻结的决策：

- `true`：只启用 participant owner，不再启动 legacy DOM watcher；
- `false` 或 API 不存在：保留上游 static renderer。

扩展不能从当前 DOM 形状推断 ownership。所有 participant 必须在第一次 projection 前完成注册；本页不支持热注册或热注销。

## 异步内容预处理

异步模板通过 `registerContentProcessor()` 计算显示 HTML，在 participant 申领 runtime source 之前完成。只处理内容的扩展无需注册 participant，也不参与通用代码块 renderer 的互斥判断。

扩展在 manifest 中声明独立的启动 hook：

```json
{ "hooks": { "chatSurface": "registerChatSurface" } }
```

bounded 启动会提前激活这些扩展，按现有 manifest 顺序等待 hook 完成，再允许首次聊天投影。hook 必须是 JS 入口的真实命名导出；初始化失败会阻止启动，不使用普通 activation 的诊断超时继续执行。上游 SillyTavern 忽略此 hook，扩展仍需保留自己的 static 路径。

```js
let registration;

export async function registerChatSurface() {
    await initializeTemplateData();
    registration = window.__TAURITAVERN__.api.chatSurface.registerContentProcessor({
        id: 'my-extension/message-content',
        async prepare({ message, mesid, signal }, renderBase) {
            await processRawMessage(message, mesid, signal);
            const html = await renderBase();
            return evaluateDisplayTemplate(html, { message, mesid, signal });
        },
    });
}

// 世界书、设置或其他模板依赖发生变化。
await registration.refresh();
```

- `prepare` 接收稳定的消息对象、本次请求的 `mesid` 和 `AbortSignal`，返回 HTML 字符串；不读写 live DOM，也不创建运行中的 iframe、observer 或 timer。
- `renderBase()` 取得后续处理器和宿主格式化的结果；同一次 `prepare` 中重复读取共用同一个 Promise，不会重复执行下游。先注册的处理器包裹后注册的处理器；消息请求串行执行。需要修改原文时，在首次调用 `renderBase()` 前完成；不要在 hook 中调用 `updateMessageBlock()`、重绘或 `refresh()`。
- 异步处理结果按消息对象缓存，内容与宿主格式化输出不变时可在重挂载时复用；同步格式化仍可重跑。世界书、变量等外部依赖变化须由扩展调用 `refresh()`。
- 宿主仅保存 participant 加入 wrapper/runtime 之前的 HTML 字符串，不保存 DOM、不写回 `extra.display_text`，聊天 epoch 结束后释放结果。
- 首次准备或更新等待期间，`.mes_text` 为空且标记 `aria-busy`；`didMount` 仍表达楼层挂载。准备完成后，通过现有内容事务提交，再运行 `prepareContent`、`didCommitContent` 与 runtime admission。
- 编辑与流式中间内容不执行处理器或启动 runtime。核心生成路径在 `MESSAGE_RECEIVED` 处理完成后提交最终内容，再发送 rendered 事件；同步 `addOneMessage()` / `updateMessageBlock()` 仍同步返回，异步显示完成以 `didCommitContent` 为准。
- 消息编辑器打开期间，正文更新（包括 `updateMessageBlock()`）不替换它；完成或取消编辑时按消息数据重新渲染。
- `refresh()` 更新已挂载的正文与 reasoning，保留 root 和 mount lease；流式内容与正在编辑的 reasoning 延至结束后更新。reasoning 不进入正文异步处理链。
- 内容被替代、处理中消息被删除或重编号、聊天切换时，signal abort，旧结果不得回写。扩展需要配合取消自己的异步操作；宿主无法回滚模板已经产生的业务副作用。
- 注册必须早于首次投影；重复 id、非法返回值与处理异常立即报错，处理异常带处理器 id 和消息位置并 fault 当前 epoch。`refresh()` 返回的 Promise 等待当前挂载消息完成准备并传播错误。

生成普通 HTML 代码块后，JSR 可继续按 participant v1 申领它们。扩展若有自己的 iframe 功能，也必须输出可申领的惰性 source，并通过现有 participant 的 grant/revoke 生命周期创建和释放 iframe。

## Participant

```ts
interface ChatSurfaceParticipantV1 {
    id: string;
    protocolVersion: 1;
    prepareContent?(context: DetachedContext, claims: RuntimeClaims): void;
    didMount?(context: MountedContext): void | Disposable;
    didCommitContent?(context: MountedContext): void | Disposable;
}
```

### `prepareContent`

`DetachedContext` 只包含 `mesid` 与 detached `.mes_text` `content`。该 hook 可以同步改写内容并声明 runtime source，但不得创建 iframe、timer、observer 或启动异步任务。

```ts
claims.claim(source, activate)
```

- `source` 必须是当前 detached content 的后代；
- 同一 source 只能由一个 participant claim；
- claims 只在 `prepareContent` 同步调用期间有效；
- hook 必须返回 `undefined`，不得返回 Promise；
- source 会保留对象身份并随内容提交到 live DOM。

### `didMount` 与 `didCommitContent`

connected context 包含：

```ts
{ mesid, element, content, signal }
```

hook 可以返回一个 cleanup function 或带 `dispose()` 的对象。宿主先 abort `signal`，再同步调用 disposer：

| hook | 寿命 | 适合持有 |
| --- | --- | --- |
| `didMount` | 整楼 mount → unmount | root observer、楼层按钮、element 引用 |
| `didCommitContent` | 当前内容版本 → 替换或 unmount | 内容 decorator、wrapper/source 引用 |

扩展只有一种 cleanup 交付方式：返回 disposer。

### Runtime activation

被 claim 的 source 只有获得 runtime grant 后才会 activation：

```ts
activate({ source, mesid, element, content, signal }) => Disposable
```

- activation 时 source 已 connected，且仍属于对应内容；
- activation 必须同步返回 disposer，不得返回 `void` 或 Promise；
- 每次 `grant → revoke → grant` 都获得新的 signal 与 disposer；
- revoke 返回时必须已经撤销 iframe、timer、listener、observer 和强引用；
- active runtime 被 revoke 时，其稳定 host 应留下不持有上述资源的等高 `inert` placeholder；regrant 先把该高度交给新 runtime，再由 renderer 自己的高度协议校准；
- source 是可重建 runtime 的锚点，不得转移给 detached stash 或其他消息。

宿主可以不 activation 某个 candidate。DOM residency 与 runtime admission 是两个独立上限，预算、顺序和 viewport policy 不进入 participant API。

## 错误与事件边界

- registration 字段、协议版本和 hook 参数不合法时立即抛错；
- 必需 renderer 激活失败时向启动调用者传播原始错误；只有激活流程正常返回后才检查 required participant，避免掩盖加载或 hook 的实际失败原因；
- duplicate claim、ownership 分歧、异步 disposer 或同步写重入会 fault 当前有界 epoch；
- 有界模式下 `#chat` 的直接子元素只有楼层、spacer 与 style pins。其他直接子元素在下一次投影提交时 fault 当前有界 epoch，错误以 `tag#id.class` 描述该元素；扩展要在聊天末尾显示内容，应放在 `#chat` 之外或楼层内部；
- participant 在 hook 外无法继续履约时调用 `registration.fault(error)`；
- fault 保留完整 `chat[]` 和当前有界 DOM，不自动展开完整历史；
- mount/remount/content/runtime lifecycle 不发送 `MESSAGE_UPDATED`、`MORE_MESSAGES_LOADED`、`USER_MESSAGE_RENDERED` 或 `CHARACTER_MESSAGE_RENDERED`。
