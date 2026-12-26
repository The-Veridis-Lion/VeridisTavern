# 消息渲染扩展

扩展可以直接检测接口版本。下面的示例从 manifest 声明的启动 hook 注册一个 participant。若同时支持上游 SillyTavern，可在没有该接口时保留原有的渲染实现。

```js
export function registerChatSurface() {
    const api = window.__TAURITAVERN__?.api?.chatSurface;
    if (api?.protocolVersion !== 1) return;
    api.registerParticipant({
        id: 'my-extension/frontend-runtime',
        protocolVersion: api.protocolVersion,

        prepareContent({ content }, claims) {
            for (const source of content.querySelectorAll('[data-my-runtime]')) {
                claims.claim(source, ({ source, signal }) => {
                    const button = document.createElement('button');
                    button.textContent = 'Show details';
                    button.addEventListener('click', () => {
                        button.textContent = source.dataset.myRuntime;
                    }, { signal });
                    source.append(button);
                    return () => button.remove();
                });
            }
        },
    });
}
```

兼容接口 `isManagedOwnershipRequired()` 始终返回 `false`。使用原有 DOM 观察器的渲染器可继续工作。扩展也可以主动注册 participant。每个内容块只应由一种实现渲染。所有 participant 都须在首次聊天渲染前注册。

## 异步内容预处理

异步模板通过 `registerContentProcessor()` 计算显示 HTML，在 participant 申领 runtime source 之前完成。只处理内容的扩展无需注册 participant，也不参与通用代码块 renderer 的互斥判断。

扩展在 manifest 中声明独立的启动 hook：

```json
{ "hooks": { "chatSurface": "registerChatSurface" } }
```

宿主按 manifest 顺序等待声明了 `hooks.chatSurface` 的扩展完成初始化，再首次渲染聊天。hook 必须是脚本入口的命名导出。初始化失败会向启动流程报告错误。上游 SillyTavern 会忽略此 hook。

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
- 首次准备或更新等待期间，`.mes_text` 为空且标记 `aria-busy`。`didMount` 仍对应楼层挂载。内容就绪后，宿主执行 `prepareContent`、提交正文、调用 `didCommitContent`，再激活已申领的来源。
- 编辑与流式中间内容不执行处理器或启动 runtime。核心生成路径在 `MESSAGE_RECEIVED` 处理完成后提交最终内容，再发送 rendered 事件；同步 `addOneMessage()` / `updateMessageBlock()` 仍同步返回，异步显示完成以 `didCommitContent` 为准。
- 消息编辑器打开期间，正文更新（包括 `updateMessageBlock()`）不替换它；完成或取消编辑时按消息数据重新渲染。
- `refresh()` 更新已挂载的正文与 reasoning，保留 root 和 mount lease；流式内容与正在编辑的 reasoning 延至结束后更新。reasoning 不进入正文异步处理链。
- 内容被替代、处理中消息被删除或重编号、聊天切换时，signal abort，旧结果不得回写。扩展需要配合取消自己的异步操作；宿主无法回滚模板已经产生的业务副作用。
- 注册必须早于首次投影；重复 id、非法返回值与处理异常立即报错，处理异常带处理器 id 和消息位置并 fault 当前 epoch。`refresh()` 返回的 Promise 等待当前挂载消息完成准备并传播错误。

自行渲染 iframe 的 participant 可在 `prepareContent` 中标记来源，待内容提交后再创建 iframe。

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

内容提交后，宿主先校验这一批所有申领的来源，再同步调用各自的 `activate`。

```ts
activate({ source, mesid, element, content, signal }) => Disposable
```

- 激活时 `source` 已连接到页面，且仍属于对应内容。
- `activate` 必须同步返回清理函数或带 `dispose()` 的对象。
- 替换内容或卸载消息时，宿主先取消 `signal`，再执行清理。扩展应撤销已创建的 iframe、定时器、事件监听和观察器，并释放引用。
- 保持 `source` 在原楼层中。不要移动到其他消息或页面外的容器。

## 错误与事件边界

- 不合法的字段、协议版本、重复 id、重复申领来源或异步清理函数会触发错误。
- 扩展无法继续工作时，使用 `registerParticipant()` 返回的 `registration.fault(error)` 报告错误。
- 注册、挂载、释放和内容提交本身不会发送 `MESSAGE_UPDATED`、`MORE_MESSAGES_LOADED`、`USER_MESSAGE_RENDERED` 或 `CHARACTER_MESSAGE_RENDERED`。
