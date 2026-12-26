# Database API

[简体中文](Database.md) · **English**

`window.__TAURITAVERN__.api.db` provides local vector, JSON, graph relationship, and text indexing capabilities, as well as TQL, based on TriviumDB 0.8.8.

```js
await window.__TAURITAVERN__.ready;
const db = await window.__TAURITAVERN__.api.db.open('my-extension', {
    dim: 2,
    syncMode: 'full',
});
const id = await db.insert([1, 0], { text: 'Alice likes tea' });
await db.indexText(id, 'Alice likes tea');
await db.indexKeyword(id, 'Alice');
await db.buildTextIndex();
const hits = await db.search([1, 0], { queryText: 'Alice', topK: 5 });
```

Choose an independent namespace for your extension. Extensions on the same page share the access environment.

## Opening and Lifecycle

`open(namespace, options?) -> Promise<DatabaseHandle>` waits until the database is actually available and rejects on failure. A namespace consists of 1–128 lowercase ASCII letters, digits, `-`, or `_`. Each namespace uses a single database instance.

| Option | Default on First Open | Meaning |
| --- | --- | --- |
| dim | 1536 for a new database | For an existing database, omission reads its actual dimension; an explicit value must match |
| storageMode | mmap | mmap or rom; interpreted by the native storage implementation |
| syncMode | normal | normal, full, off; follows native WAL synchronization semantics |
| loadTextIndex | true | Text index preload preference; see below |
| autoBuildQuiver | true | Native automatic index building |
| memoryLimitMb | 0 | Native memory budget; 0 means no budget is set; it is not a process-wide RSS limit |

When a database with the same name is already open, unspecified options inherit the instance configuration. Explicitly supplied conflicting dimensions, storage/sync modes, memory budgets, or automatic build options cause a conflict error. Callers can close and reopen the database. Preloading occurs only during actual opening and does not reload an already-open instance.

The `namespace`, `dim`, and `options` fields on the handle represent the configuration actually in effect. If a text index already exists, `loadTextIndex` will be true.

`db.close()` closes the shared namespace, affecting all handles for that namespace. Closing failures retain the instance so the caller can retry. Operations after closing report that the database is not open; reopening with `open` allows the namespace to be used again. `api.db.listNamespaces()` lists only currently open namespaces.

The application attempts to flush when it goes into the background and waits for flushing before normal exit. If the exit flow keeps the application open because another save failed, the database remains usable. Forced process termination by a mobile operating system does not guarantee that these callbacks will execute.

## Nodes, Graphs, and Text

NodeId is a JS `number` in every interface, used as a non-negative safe integer (no greater than `Number.MAX_SAFE_INTEGER`, i.e., 9,007,199,254,740,991). Returned IDs can be used directly for CRUD, graph operations, and TQL parameters. A payload is ordinary JSON; the host does not rewrite its fields.

| Method | Result / Semantics |
| --- | --- |
| insert(vector, payload?) | New NodeId |
| batchInsert(vectors, payloads) | NodeId array; lengths must match, and the whole batch is committed atomically |
| upsert(id, vector, payload?) | Insert or overwrite using the specified ID |
| get(id) | `{ id, vector, payload, edges }` or null |
| updatePayload(id, payload) | Replace payload |
| patchPayload(id, patch) | Native patch semantics such as `$set`, `$inc`, and `$unset` |
| updateVector(id, vector) | Update vector |
| delete(id) | Delete node |
| link(src, dst, label='related', weight=1) | Create/update relationship |
| unlink(src, dst) | Remove the edge between this pair of nodes |
| shortestPath(source, target, options?) | NodeId array or null; options are maxDepth, label |
| subgraph(id, options?) | nodes, edges; options are maxDepth, labels, direction |
| indexText(id, text) | Add native text index content |
| indexKeyword(id, keyword) | Add native keyword index content |
| buildTextIndex() | Compile the text index and flush once |

`direction` is outgoing, incoming, or both. Edge fields include targetId, label, weight, and metadata; subgraph edges additionally include sourceId.

Store reconstructible source text in `payload` or the extension's own persistent storage. Call `buildTextIndex()` after batch index writes.

## Search

- `search(vector=null, options={}) -> Hit[]`: Providing queryText enables text retrieval by default. The filter option is retained as a convenience parameter for payloadFilter; if both are supplied, payloadFilter takes precedence.
- `searchBatch(vectors, options={}) -> Hit[][]`: Passes a batch of vectors to native batch search; parallelism is the native parallel execution setting, with 0 selecting the native default.
- `searchAdvanced(vector=null, config={}) -> { hits, context }`: Enables the advanced pipeline by default and returns timingsMs, stageCounts, and observations. Individual stages remain controlled by their corresponding switches.

A Hit is `{ id, score, payload }`. topK defaults to 5; other search fields use native defaults, overridden only by values supplied explicitly by the caller. Basic search disables the overall advanced pipeline switch by default, while advanced search enables it; both support explicit enableAdvancedPipeline. queryText is passed separately to the engine.

SearchOptions retains recallK, rerankK, expandDepth, expandLabels, maxEdgesPerNode, minEdgeWeight, edgeDirection, minScore, teleportAlpha, enableSparseResidual, fistaLambda, fistaThreshold, enableDpp, dppQualityWeight, enableRefractoryFatigue, enableInverseInhibition, lateralInhibitionThreshold, forceBruteForce, enableTextHybridSearch, textBoost, bm25K1, bm25B, payloadFilter, diffusionBias.

## TQL

```js
const result = await db.query('SEARCH VECTOR $vec TOP 5 RETURN *', { vec: [1, 0] });
const written = await db.query('CREATE ($payload)', { payload: { text: 'new memory' } });
const byId = await db.query('MATCH (n) WHERE n.id == $id RETURN n', { id });
```

`query(text, params={})` supports read and write statements, whole-vector, scalar, and JSON literal parameters. `$name` inside a parameter is not expanded a second time, `$id` does not affect `$id2`, and document filter keys such as `$gte:` retain their meaning. Missing parameters that are actually referenced cause an error; extra parameters do not affect execution.

Parameters are values and cannot replace keywords, field names, or native filter operators. Valid positions and data structures are still determined by TQL syntax. For example, CREATE property values in 0.8.8 do not support arbitrary nested objects; use insert/upsert directly to write complex JSON nodes.

Parameters use ordinary JSON values directly; numeric parameters remain numbers and string parameters remain strings. Integers are used within the JS safe integer range, with no additional type wrapper required.

The result is:

```ts
{ type: 'mutation', affected: number, createdIds: number[] }
// 或
{ type: 'query', rows: Array<Record<string, QueryValue>> }
```

Each QueryValue has a type and the corresponding value: node, edge, integer, float, string, bool, path, list; null has only a type. The value of both integer and float is a JS number, list is an ordinary JSON array, and node payload is also ordinary JSON. Numeric values follow the precision limits of JS number.

## Maintenance, Errors, and Data Migration

- `flush()`: Explicitly write to disk.
- `compact()`: Native compaction.
- `buildQuiverIndex()`: Explicitly build QuIVer.
- `stats()`: namespace, dim, nodeCount, estimatedMemoryBytes, graph.

Input, not-open, conflict, and actual IO/recovery errors are returned through Promise rejection. Callers may correct configuration or data and retry; the host does not automatically retry writes or cache, deduplicate, or defer query writebacks. Ceasing to wait does not cancel operations that have already entered native execution.

Database operations are suspended during archiving and database synchronization. Imports or incoming synchronizations close instances; after the operation completes (including failure or cancellation), the caller must `open(namespace)` again.
