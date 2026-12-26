# Macro evaluation

**English** · [简体中文](Macros.md)

`SillyTavern.getContext().macros` provides interfaces for macro registration, the macro engine, and independent evaluation.

Ordinary `substituteParams()` reads the current chat, character, and variables. This document refers to that as the live environment. When evaluation must use a fixed set of inputs, first save the inputs with `captureContext()`, then call `evaluateWithContext()`. Both methods run synchronously; evaluation does not switch the current chat or preset.

```js
const { macros } = SillyTavern.getContext();
const context = macros.captureContext();

macros.evaluateWithContext('{{setvar::topic::调查}}', context);
const text = macros.evaluateWithContext('{{getvar::topic}} / {{char}}', context);
// topic 写入 context.variables.local，当前聊天变量不变。

const other = structuredClone(context); // 从当前结果另开一个独立分支
```

## Capture and evaluation

`captureContext()` saves the current names, raw character templates, chat data, settings, time, original local/global variable values, and module data. Capturing the context itself neither expands character templates nor invokes registered macro handlers.

`evaluateWithContext(text, context, options?)` returns the expanded string. `text` must be a string. An empty string is returned immediately without executing macros in the character card. `context` can be the captured result or a complete set of data supplied by the caller according to the `MacroContext` type.

`options` correspond to those of `substituteParams()`:

- `original`: The original content of this text segment, available to `{{original}}` once.
- `dynamicMacros`: Dynamic macros used for this call.
- `postProcessFn`: A function that post-processes macro results.
- `name1Override`, `name2Override`, `groupOverride`: Name overrides for the user, character, and group.
- `replaceCharacterCard`: Whether to expand character card fields.

The context records whether the new or legacy engine was selected when it was captured. The syntax and evaluation order of each engine remain unchanged; switching the UI toggle later does not change the engine recorded in this context.

Extensions using the low-level interface directly can still call `macros.envBuilder.buildFromRawEnv()` and pass the result to `macros.engine.evaluate()`. The builder prepares the environment for the new engine by default. Ordinary `substituteParams()` and `captureContext()` use the engine currently selected in the UI.

## Context and runtime environment

MacroContext is caller-owned data that can be saved; MacroEnv is the runtime environment passed to macro handlers while processing a text segment.

Consecutive evaluations using the same context share variables and the banned-words list `bannedWords`. Each segment records its own text and hash, and the usage count for `original` is reset. Character fields are expanded when first accessed, and the results are cached only within that text segment. To perform multiple independent assemblies using the same input, copy the context before each assembly.

Inside a handler, `resolve()` processes nested content using the current MacroEnv. To process a different text segment, use `evaluateWithContext()` or call `env.functions.substitute()` to reuse the current input and variables.

Variable operations are provided by `env.variables.local` and `env.variables.global`, including `get`, `set`, `add`, `inc`, `dec`, `has`, and `del`. The ordinary live variable API reads the current storage on every operation, so if an extension replaces the entire variable object, subsequent macros can access the new object.

Chat data and runtime state in the live environment are read-only; every read retrieves the current value. `captureContext()` copies those values into plain data. Names, model overrides, the `extra` container, and per-segment state are still prepared for each call. Live character fields use the existing lazy expansion functions; explicit contexts expand saved templates. Both paths use the same macro definitions and variable rules.

## Extension macros

Macros that need to support independent evaluation should read their context from the `env` received by the handler. Extensions can register providers to put their own data in `env.extra`; this data must be copyable with `structuredClone`. Here, `extensionSettings` represents the extension's own settings object:

```js
const liveData = Object.freeze({
    get label() { return extensionSettings.label; },
});
macros.envBuilder.registerProvider(env => {
    env.extra.myExtension = liveData;
});
macros.register('myLabel', {
    handler: ({ env }) => env.extra.myExtension?.label ?? '',
});
```

Providers run when preparing the live environment and capturing a context. They can provide plain values or enumerable getters: live evaluation invokes getters on demand, while capture saves the values returned by the getters. The read-only object above stores no evaluation state and can be shared between calls. State specific to a text segment should be placed in that call's env.

`evaluateWithContext()` does not run providers again. For example, a character nickname set by a provider at capture time is saved with the context and does not change when the chat is switched later. Session constructs the context using its own inputs and does not call the current chat's providers.

Existing registry, processor, dynamic macro, and legacy registration interfaces remain available. Callbacks registered with `MacrosParser.registerMacro()` still receive nonce as their first argument and MacroEnv as their second; both arguments are also passed when the new engine invokes legacy callbacks.

Extension callbacks still run as ordinary JavaScript. When a callback accesses global variables directly, manipulates the DOM, or calls ordinary `substituteParams()`, it still accesses the live environment. First-party macros and their downstream functions read data from `env`; global reads and writes by third-party callbacks are not automatically redirected to the context.

Macro error display and recovery retain their existing behavior. If explicit evaluation lacks the required context, it throws an error instead of filling in missing data from the current chat.
