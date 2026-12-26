# `window.__TAURITAVERN__.api.layout` — Content viewport

**English** · [简体中文](Layout.md)

On mobile, the host restricts the content viewport to the interactive area. System bars, display cutouts, and docked keyboards have already been excluded from its dimensions. Extensions can lay out their content using ordinary browser rules without detecting the host or subtracting insets. Floating and split keyboards do not shrink the viewport.

```css
.my-panel {
    position: fixed;
    inset: 0;
    display: flex;
    flex-direction: column;
}
.my-panel-content {
    flex: 1;
    min-height: 0;
    overflow: auto;
}
```

`100vh`, `100dvh`, `window.innerHeight`, `position: fixed`, `<dialog>`, and iframes all use their normal browser coordinate systems. `--doc-height` is a static CSS alias: `100dvh` where supported, otherwise `100vh`.

## Reading and subscribing

```js
const layout = window.__TAURITAVERN__.api.layout;
const snapshot = layout.snapshot();
const unsubscribe = await layout.subscribe(snapshot => {
    console.log(snapshot.viewport.width, snapshot.viewport.height);
});
await unsubscribe();
```

The host has `abiVersion: 2`; the layout snapshot has `version: 2`. Lengths are measured in CSS pixels:

- `timestampMs`: Time of reading.
- `viewport`: The visual viewport's `{ left, top, width, height, right, bottom }`; if the VisualViewport API is unavailable, the layout viewport is used.
- `safeFrame`: Identical to `viewport`.
- `safeInsets`: `{ top: 0, right: 0, bottom: 0, left: 0 }`.
- `ime`: `{ bottom: 0, viewportBottomInset: 0, keyboardOffset: 0 }`.

`safeInsets` and `ime` describe the space within the viewport that the page must still avoid. The host has already accounted for all of it, so these values are zero. Subscribing delivers an initial snapshot immediately. Subsequent window resize and visual viewport resize/scroll events are coalesced per frame before delivery. The listeners are removed when the last subscription is canceled.

## Legacy contract

- `ime.activeSurface` and `ime.kind` have been removed.
- `--tt-inset-*` remains an alias for `env(safe-area-inset-*, 0px)`; `--tt-viewport-bottom-inset` is an alias for `--tt-inset-bottom`.
- `--tt-ime-bottom` and `--tt-base-viewport-height` have been removed.
- The `data-tt-mobile-surface` attribute and `SURFACE`/`applySurface()` in `layout-kit.js` no longer affect layout. They are retained only for compatibility with existing calls.
- `getLayoutApi()`, `waitForHostReady()`, and `subscribeLayout()` in `layout-kit.js` remain available.

Extensions that use legacy keyboard offsets, spacers, or safe-area compensation should remove that code and lay out content directly within the content viewport.
