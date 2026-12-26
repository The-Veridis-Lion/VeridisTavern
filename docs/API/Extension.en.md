# `window.__TAURITAVERN__.api.extension.store` — API Reference

[简体中文](Extension.md) · **English**

An extension's global data can migrate with user data. Use JSON for settings and Blob for files.

## 0. Quick Start

```js
await (window.__TAURITAVERN__?.ready ?? window.__TAURITAVERN_MAIN_READY__);
const store = window.__TAURITAVERN__.api.extension.store;
```

### KV JSON Storage

```js
await store.setJson({ namespace: 'my-ext', key: 'settings', value: { enabled: true } });
const settings = await store.getJson({ namespace: 'my-ext', key: 'settings' });

const maybeSettings = await store.tryGetJson({ namespace: 'my-ext', key: 'settings' });
if (!maybeSettings.found) {
  // Use in-code defaults; write only when the user changes settings.
}
```

### Multiple JSON Tables (Additional json / table)

> If `table` is not supplied, the default primary table `main` is used.

```js
await store.setJson({
  namespace: 'my-ext',
  table: 'index',
  key: 'v1',
  value: { lastId: 42 },
});

const tables = await store.listTables({ namespace: 'my-ext' });
```

### Blob Storage

```js
await store.setBlob({
  namespace: 'my-ext',
  key: 'icon.png',
  data: myBlob, // Blob | ArrayBuffer | Uint8Array | base64 string
});

const blob = await store.getBlob({ namespace: 'my-ext', key: 'icon.png' });
```

Large files can be read in chunks using `getBlobStream()`; cancel the stream when stopping early:

```js
const stream = await store.getBlobStream({ namespace: 'my-ext', key: 'archive.bin' });
await stream.pipeTo(destination); // destination 是调用方的 WritableStream
```

## 1. KV JSON Methods

All KV methods support an optional `table` field:

- Omit: use the default primary table `main`
- Specify: write data into the corresponding table

### When to Use KV JSON?

KV JSON is recommended in most cases; treat it as structured data storage for an extension:

- Extension settings (settings / feature flags)
- Indices, maps, and state snapshots (index / map / progress)
- Cases that require deep merging of objects with `updateJson()`

| Method | Return Value | Description |
| --- | --- | --- |
| `getJson({ namespace, key, table? })` | `Promise<any>` | Read a JSON value |
| `tryGetJson({ namespace, key, table? })` | `Promise<{ found: boolean; value?: any }>` | Optional read; returns `{ found: false }` when the key does not exist, but still throws other errors |
| `setJson({ namespace, key, value, table? })` | `Promise<void>` | Write a JSON value (overwrite) |
| `updateJson({ namespace, key, value, table? })` | `Promise<void>` | Merge update: objects are deeply merged; non-objects are replaced directly |
| `renameKey({ namespace, key, newKey, table? })` | `Promise<void>` | Rename the key |
| `deleteJson({ namespace, key, table? })` | `Promise<void>` | Delete the key |
| `listKeys({ namespace, table? })` | `Promise<string[]>` | List all keys in the table |
| `listTables({ namespace })` | `Promise<string[]>` | List existing tables (union of KV and Blob) |
| `deleteTable({ namespace, table })` | `Promise<void>` | Delete the table (including all KV and Blob entries in it) |

Compatibility: `updateJSON()` is an alias of `updateJson()`; `updateKey()` is an alias of `renameKey()`.

## 2. Blob Methods

### When to Use Blob?

Use when necessary to store large files:

- Binary data such as images, audio, archives, and model files
- Large content for which JSON formatting would waste processing power (e.g., large plain-text caches)
- Cases where data must be supplied directly to a Web API (the returned value is a `Blob` and can be used with `URL.createObjectURL()`)

| Method | Return Value | Description |
| --- | --- | --- |
| `getBlob({ namespace, key, table? })` | `Promise<Blob>` | Read a blob (file mimeType is inferred from the key's file extension) |
| `getBlobStream({ namespace, key, table? })` | `Promise<ReadableStream<Uint8Array>>` | Read raw bytes at the consumption rate; cancellation closes the reader |
| `setBlob({ namespace, key, data, table? })` | `Promise<void>` | Write a blob; empty contents are allowed |
| `deleteBlob({ namespace, key, table? })` | `Promise<void>` | Delete the blob |
| `listBlobKeys({ namespace, table? })` | `Promise<string[]>` | List all blob keys in the table |

## 3. Naming Rules (namespace / table / key)

- Allowed characters only: `[A-Za-z0-9_.-]`
- Cannot be empty
- Cannot start with `.`
- `.` / `..` are not allowed

## 4. `table` (Multiple Tables) Semantics

`table` is a **logical grouping**: it separates different data domains belonging to an extension and enables clearing an entire group in one step (`deleteTable`).

Small, self-contained state can use a fixed key; continuously growing data should be split into multiple keys and read as needed.

## 5. Read and Write Boundaries

- Writes save a snapshot taken at the time of the call and publish it through atomic replacement of a single file; failure exposes no partial content and power-loss durability is not guaranteed. Wait for writes that require confirmation before reloading the page.
- Concurrent modifications take effect in publication order; reading, merging, and publishing for `updateJson()` occur as one atomic update. Deletion does not cancel writes in flight, and there are no cross-key transactions.
- Already-open reads retain their original file version and are unaffected by subsequent overwrites or deletions.
- `getJson()` / `getBlob()` return complete values; JSON writes and base64 input still incur the memory cost of the entire data. For large binary data, prefer writing as Blob and reading with `getBlobStream()`.
