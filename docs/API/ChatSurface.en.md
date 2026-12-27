# Message Rendering Extensions

[简体中文](ChatSurface.md) · **English**

## VeridisTavern 1.0.4 development build

This host returns `false` from `isManagedOwnershipRequired()`. Keep ordinary rendering active. Register a participant only on a host that explicitly returns `true`. The participant lifecycle below describes that optional path. It does not describe the default scroll behavior in this build.

For asynchronous content, call `registerContentProcessor({ id, prepare })` before the first projection. Respect the abort signal if chat navigation invalidates the request. Call the registration’s `refresh()` when an external template dependency changes. Keep durable state separate from temporary DOM nodes.

First check whether `api.chatSurface` is available. The rendering, observation, and cleanup functions in the following examples are implemented by the extension itself. Page elements corresponding to messages may be mounted or removed while scrolling, so release resources according to the component lifecycle.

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

`isManagedOwnershipRequired()` is a decision frozen at page startup:

- `true`: Enable only the participant owner; do not start the legacy DOM watcher.
- `false` or API unavailable: Retain the upstream static renderer.

Extensions cannot infer ownership from the current DOM shape. All participants must register before the first projection; this page does not support hot registration or deregistration.

## Asynchronous Content Preprocessing

Asynchronous templates compute display HTML via `registerContentProcessor()`, before a participant claims a runtime source. Content-only extensions need not register a participant and do not participate in the mutual exclusion check for the general code block renderer.

The extension declares an independent startup hook in its manifest:

```json
{ "hooks": { "chatSurface": "registerChatSurface" } }
```

Bounded startup activates these extensions early, waits for their hooks to finish in the existing manifest order, and then allows the first chat projection. The hook must be an actual named export from the JS entry point; initialization failure blocks startup rather than proceeding with the diagnostic timeout used for ordinary activation. Upstream SillyTavern ignores this hook, so the extension must retain its own static path.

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

- `prepare` receives a stable message object, the current request's `mesid`, and an `AbortSignal`, and returns an HTML string. It does not read or write the live DOM or create running iframes, observers, or timers.
- `renderBase()` obtains the result of subsequent processors and host formatting; repeated reads within the same `prepare` share one Promise without re-executing downstream processors. Processors registered earlier wrap those registered later; message requests execute serially. When the source text needs modification, do so before the first call to `renderBase()`; do not call `updateMessageBlock()`, redraw, or `refresh()` in the hook.
- Asynchronous processing results are cached by message object and can be reused on remount when the content and host formatting output remain unchanged; synchronous formatting may still run again. When external dependencies such as world information or variables change, the extension must call `refresh()`.
- The host saves only the HTML string from before the participant adds wrappers/runtime; it does not save DOM or write back to `extra.display_text`, and it releases results when the chat epoch ends.
- During initial preparation or while waiting for an update, `.mes_text` is empty and marked `aria-busy`; `didMount` still indicates that the message row has mounted. Once preparation completes, the content is committed through the existing content transaction, followed by `prepareContent`, `didCommitContent`, and runtime admission.
- Editing and intermediate streaming content do not execute processors or start runtime. The core generation path commits final content after `MESSAGE_RECEIVED` processing completes and then emits the rendered event. Synchronous `addOneMessage()` / `updateMessageBlock()` still return synchronously; asynchronous display completion is indicated by `didCommitContent`.
- While the message editor is open, body content updates (including `updateMessageBlock()`) do not replace it. Completing or canceling edits rerenders from the message data.
- `refresh()` updates mounted body content and reasoning while preserving the root and mount lease. Updates to streaming content and reasoning being edited are deferred until they finish. Reasoning does not enter the asynchronous body processing chain.
- If content is superseded, a message being processed is deleted or renumbered, or the chat changes, the signal aborts and stale results must not be written back. Extensions must cooperate by canceling their own asynchronous operations; the host cannot roll back business side effects that templates have already produced.
- Registration must precede the first projection. Duplicate IDs, invalid return values, and processing exceptions throw immediately; processing exceptions include the processor ID and message position and fault the current epoch. The Promise returned by `refresh()` waits for preparation of the currently mounted messages to complete and propagates errors.

After ordinary HTML code blocks are generated, JSR can still claim them under participant v1. If an extension has its own iframe functionality, it must also output a claimable inert source and create and release iframes through the existing participant grant/revoke lifecycle.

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

`DetachedContext` contains only `mesid` and the detached `.mes_text` `content`. This hook may synchronously rewrite content and declare runtime sources, but must not create iframes, timers, or observers or launch asynchronous tasks.

```ts
claims.claim(source, activate)
```

- `source` must be a descendant of the current detached content.
- Each source may be claimed by only one participant.
- Claims are valid only during the synchronous `prepareContent` call.
- The hook must return `undefined`, not a Promise.
- The source retains its object identity and is committed into the live DOM along with its content.

### `didMount` and `didCommitContent`

The connected context contains:

```ts
{ mesid, element, content, signal }
```

A hook may return a cleanup function or an object with `dispose()`. The host aborts the `signal` first and then synchronously calls the disposer:

| Hook | Lifetime | Suitable Resources |
| --- | --- | --- |
| `didMount` | Entire message row mount → unmount | Root observer, message-row buttons, element references |
| `didCommitContent` | Current content version → replacement or unmount | Content decorator, wrapper/source references |

Extensions have exactly one way to provide cleanup: return a disposer.

### Runtime activation

A claimed source is activated only after receiving a runtime grant:

```ts
activate({ source, mesid, element, content, signal }) => Disposable
```

- At activation, the source is already connected and still belongs to the corresponding content.
- Activation must synchronously return a disposer; it must not return `void` or a Promise.
- Each `grant → revoke → grant` obtains a new signal and disposer.
- By the time revoke returns, iframes, timers, listeners, observers, and strong references must already be removed.
- When an active runtime is revoked, its stable host should leave an equally tall `inert` placeholder that holds none of these resources. Regrant passes this height to the new runtime first, after which the renderer's own height protocol calibrates it.
- The source is an anchor from which runtime can be reconstructed; it must not be moved into a detached stash or another message.

The host may choose not to activate a candidate. DOM residency and runtime admission are two independent limits; budgets, ordering, and viewport policy are outside the participant API.

## Error and Event Boundaries

- Invalid registration fields, protocol versions, or hook arguments throw immediately.
- Required renderer activation failures propagate the original error to the startup caller. Check for required participants only after the activation flow returns normally, to avoid masking the actual cause of a load or hook failure.
- Duplicate claims, ownership disagreement, asynchronous disposers, or synchronous write reentrancy fault the current bounded epoch.
- In bounded mode, the direct children of `#chat` consist only of message rows, spacers, and style pins. Any other direct child faults the current bounded epoch on the next projection commit; the error describes the element as `tag#id.class`. Extensions that need to display content at the end of the chat should place it outside `#chat` or inside a message row.
- If a participant cannot continue fulfilling its contract outside a hook, call `registration.fault(error)`.
- Faults preserve the complete `chat[]` and current bounded DOM without automatically expanding the full history.
- The mount/remount/content/runtime lifecycle does not emit `MESSAGE_UPDATED`, `MORE_MESSAGES_LOADED`, `USER_MESSAGE_RENDERED`, or `CHARACTER_MESSAGE_RENDERED`.
