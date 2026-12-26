# `window.__TAURITAVERN__.api.worldInfo` — API reference

**English** · [简体中文](WorldInfo.md)

## 0. Quick start

```js
await (window.__TAURITAVERN__?.ready ?? window.__TAURITAVERN_MAIN_READY__);
const worldInfo = window.__TAURITAVERN__.api.worldInfo;
```

## 1. Data structures

### `WorldInfoEntryRef`

```ts
type WorldInfoEntryRef = {
  world: string;
  uid: string | number;
};
```

### `WorldInfoActivationEntry`

```ts
type WorldInfoActivationEntry = {
  world: string;
  uid: string | number;
  displayName: string;
  constant: boolean;
  position?:
    | 'before'
    | 'after'
    | 'an_top'
    | 'an_bottom'
    | 'depth'
    | 'em_top'
    | 'em_bottom'
    | 'outlet';
};
```

### `WorldInfoActivationBatch`

```ts
type WorldInfoActivationBatch = {
  timestampMs: number;
  trigger: string;
  entries: WorldInfoActivationEntry[];
};
```

## 2. `getLastActivation()`

```js
const last = await worldInfo.getLastActivation();
if (last) {
  console.table(last.entries);
}
```

### Return value

- `Promise<WorldInfoActivationBatch | null>`
- `null` only indicates that no final activation result has been captured in the current chat yet.

### Semantics

- Returns the final result corresponding to the most recent actual generation process.
- Does not return intermediate states from loops in the scan process.

## 3. `subscribeActivations(handler)`

```js
const unsubscribe = await worldInfo.subscribeActivations((batch) => {
  console.log('Activated entries:', batch.entries.map((entry) => entry.displayName));
});
```

### Return value

- `Promise<unsubscribe>`

### Semantics

- Pushes only final activation batches.
- Does not replay historical results.
- If the UI needs to show the latest result during initialization, call `getLastActivation()` first.

## 4. `openEntry(ref)`

```js
const result = await worldInfo.openEntry({
  world: 'My Lorebook',
  uid: 42,
});

if (!result.opened) {
  console.warn('World info entry not found');
}
```

### Return value

```ts
Promise<{ opened: boolean }>
```

### Semantics

- `opened: true`
  - The host has successfully opened the target lorebook and attempted to locate the target entry.
- `opened: false`
  - The target lorebook or entry does not exist.
- Other exceptions are thrown directly.
  - This is intentional, so issues surface promptly during development.
