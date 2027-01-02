import { getRequestHeaders } from '../script.js';
import { sha256 } from '../lib.js';
import { eventSource, event_types } from './events.js';
import { debounce_timeout } from './constants.js';
import { debounce, cancelDebounce } from './utils.js';
import { StructuredCloneMap } from './util/StructuredCloneMap.js';
import { migrateCharacterFilter } from './world-info-character-filter.js';
import { registerLifecycleFlushHandler } from '../tauri/main/services/lifecycle/lifecycle-flush-service.js';

/** Working documents and their original server revision. A stamp is shared
 * by copies of the same local edit lineage, never by a newer remote read. */
const stamps = new Map();
const documents = new WeakMap();
// Only reads through the ST extension API can authorize a rebuilt { entries }.
// Internal prefetch, editor refresh and sync cannot lend their newer revision.
const entrySnapshots = new WeakMap();
const extensionReads = new Map();
class WorldDocumentCache extends StructuredCloneMap {
    get(name) {
        const data = super.get(name);
        const stamp = stamps.get(name);
        if (data && stamp) {
            // A clone is an independent editing snapshot, not authority to
            // borrow another object's later successful revision. A clone of
            // a pending draft may advance only if that exact base was saved.
            const fork = {name, revision: stamp.revision};
            if (dirty.has(name)) {
                fork.parent = stamp;
                fork.baseRevision = sha256(JSON.stringify(data));
            }
            documents.set(data, fork);
        }
        return data;
    }
}
export const worldInfoCache = new WorldDocumentCache({ cloneOnGet: true, cloneOnSet: false });
export const worldInfoActivity = new EventTarget();
const reads = new Map();
const dirty = new Map();
let revision = 0;
// Serialize document writes and deletes.
let writes = Promise.resolve();

export function hasPendingWorldInfoSaves() {
    return dirty.size > 0;
}

function enqueueWrite(task) {
    const pending = writes.then(task);
    // One failed operation must not prevent a later save or retry.
    writes = pending.catch(() => {});
    return pending;
}

async function requireSuccess(response, name, operation) {
    if (response.ok) return;
    let message = await response.text();
    try {
        const error = JSON.parse(message);
        const detail = error?.error ?? error?.message;
        if (typeof detail === 'string') message = detail;
    } catch {
        // Command failures may have a plain-text body.
    }
    throw new Error(`World info ${operation} failed for "${name}" (${response.status}): ${message}`);
}

function normalizeCharacterFilters(data) {
    for (const entry of Object.values(data?.entries ?? {})) {
        if (entry?.characterFilter != null) entry.characterFilter = migrateCharacterFilter(entry.characterFilter);
    }
}

export async function loadWorldInfo(name) {
    name = String(name ?? '');
    if (name === '') return;
    // Pending edits are user data: no refresh or remote result may replace them.
    if (dirty.has(name)) return worldInfoCache.get(name);
    if (reads.has(name)) {
        await reads.get(name);
        return worldInfoCache.get(name);
    }
    const cached = worldInfoCache.has(name) ? stamps.get(name) : undefined;
    const pending = (async () => {
        const response = await fetch('/api/worldinfo/get', {
            method: 'POST',
            headers: getRequestHeaders(),
            body: JSON.stringify({ name, cache_revision: cached?.revision ?? '' }),
            cache: 'no-cache',
        });
        await requireSuccess(response, name, 'read');
        const result = await response.json();
        if (!result || typeof result.unchanged !== 'boolean' ||
            typeof result.revision !== 'string' ||
            !/^(?:missing|[a-f0-9]{64})$/.test(result.revision)) {
            throw new Error('World info server did not return a document revision');
        }
        // A completion that lost its read slot must never replace a newer edit
        // or reinstall an invalidated document.
        if (dirty.has(name)) return worldInfoCache.get(name);
        if (reads.get(name) !== pending) return loadWorldInfo(name);
        if (result.unchanged) {
            if (!cached || result.revision !== cached.revision || !worldInfoCache.has(name))
                throw new Error('World info cache revision mismatch');
            return worldInfoCache.get(name);
        }
        if (!result.data || typeof result.data !== 'object')
            throw new Error('World info server did not return a document');
        const data = result.data;
        normalizeCharacterFilters(data);
        const stamp = {name, revision: result.revision};
        stamps.set(name, stamp);
        documents.set(data, stamp);
        worldInfoCache.set(name, data);
        return worldInfoCache.get(name);
    })();
    reads.set(name, pending);
    try {
        return await pending;
    } finally {
        if (reads.get(name) === pending) reads.delete(name);
    }
}

/** Revalidate cached books by short revision; unchanged books do not transfer
 * their body. The host computes the revision from its actual stored bytes. */
export async function prefetchWorldInfos(names) {
    for (const name of names) {
        if (name !== '') await loadWorldInfo(name);
    }
}

export function rememberExtensionRead(data) {
    const stamp = documents.get(data);
    if (!stamp || !data.entries || typeof data.entries !== 'object') return data;
    // A clean cache entry is replaced, never edited in place. Share its
    // metadata privately until a rebuilt document actually needs a copy.
    // Drafts and reads overtaken by another revision still need isolation.
    const cached = !stamp.parent && !dirty.has(stamp.name) && stamps.get(stamp.name)?.revision === stamp.revision
        ? Map.prototype.get.call(worldInfoCache, stamp.name) : undefined;
    const { entries, ...fields } = cached ?? data;
    const snapshot = { stamp: { ...stamp }, fields: cached ? fields : structuredClone(fields) };
    entrySnapshots.set(data.entries, snapshot);

    // A plugin can rebuild every entry, losing even the entries object's identity.
    // Offer one base only. Two different outstanding bases are ambiguous.
    const previous = extensionReads.get(stamp.name);
    const base = stamp.baseRevision ?? stamp.revision;
    if (previous && !previous.rejected) {
        previous.shared = true;
        previous.conflict ||= previous.base !== base;
    } else {
        extensionReads.set(stamp.name, { base, snapshot, shared: false, conflict: false });
    }
    return data;
}

export async function loadExtensionWorldInfo(name) {
    return rememberExtensionRead(await loadWorldInfo(name));
}

export async function saveExtensionWorldInfo(name, data, immediately = false) {
    name = String(name ?? '');
    if (!name || !data) return;
    const read = extensionReads.get(name);
    const retained = entrySnapshots.get(data.entries);
    const snapshot = retained ?? read?.snapshot;
    // Two callers may have read the same base. Do not let the first one's
    // read-back arm the second one's still-running transformation.
    if (read?.conflict && !retained && !documents.has(data)) {
        // A retry is not a fresh read. In particular, it must not recreate
        // a deleted document by falling through to the "missing" default.
        extensionReads.set(name, { conflict: true, rejected: true });
        throw new Error(`World info conflict for "${name}": multiple edit snapshots. Reopen the book before saving.`);
    }
    extensionReads.delete(name);
    if (read?.shared && !read.conflict) extensionReads.set(name, { ...read, conflict: true });
    if (!documents.has(data) && snapshot?.stamp.name === name) {
        // Fork the original revision. Successful writes by another object
        // must never advance this draft. Preserve opaque top-level fields.
        documents.set(data, { ...snapshot.stamp });
        for (const [key, value] of Object.entries(snapshot.fields)) {
            if (!Object.hasOwn(data, key)) {
                Object.defineProperty(data, key, { value: structuredClone(value), enumerable: true, configurable: true, writable: true });
            }
        }
    }
    return saveWorldInfo(name, data, immediately);
}

async function persist(name, entry) {
    // Capture an immutable UTF-8 representation before transport can yield.
    // The raw data substring is exactly what the native publisher stores.
    const dataJson = JSON.stringify(entry.data);
    const expected = entry.stamp.revision;
    const body = '{"name":' + JSON.stringify(name) + ',"expected_revision":' +
        JSON.stringify(expected) + ',"data":' + dataJson + '}';
    const nextRevision = sha256(dataJson);
    const response = await fetch('/api/worldinfo/edit', {
        method: 'POST',
        headers: getRequestHeaders(),
        body,
    });
    await requireSuccess(response, name, 'save');
    // Confirmed edits in this same lineage can continue from the saved bytes.
    // A lost acknowledgement leaves the old stamp in place and cannot silently
    // overwrite a remote revision on retry.
    entry.stamp.revision = nextRevision;
    // A read of staged bytes isn't a new anonymous transaction. Objects that
    // still carry their identity keep their exact parent through documents.
    if (extensionReads.get(name)?.snapshot?.stamp.parent === entry.stamp) extensionReads.delete(name);
    if (dirty.get(name)?.revision === entry.revision) {
        dirty.delete(name);
        // Detach the clean cache from the caller's still-editable object;
        // the immutable captured bytes, not late mutations, were published.
        worldInfoCache.set(name, JSON.parse(dataJson));
    }
    return entry.data;
}

const saveDebounced = debounce(() => {
    flushWorldInfoSaves().catch(reportSaveError);
}, debounce_timeout.relaxed);

function reportSaveError(error) {
    console.error(error);
    toastr.error(error.message);
}

/** Flush all edits, or just the books needed by a read/generation operation. */
export async function flushWorldInfoSaves(reason = 'worldinfo_flush', names = null) {
    if (names === null) cancelDebounce(saveDebounced);
    const failures = [];
    for (const name of names === null ? [...dirty.keys()] : names) {
        try {
            const data = await enqueueWrite(() => {
                const entry = dirty.get(name);
                return entry ? persist(name, entry) : undefined;
            });
            // Observers can save again; do not hold the write queue while awaiting them.
            if (data !== undefined) await eventSource.emit(event_types.WORLDINFO_UPDATED, name, data);
        } catch (error) {
            failures.push(error);
        }
    }
    if (failures.length === 1) throw failures[0];
    if (failures.length > 1) {
        throw new AggregateError(failures, `World info saves failed (${reason})`);
    }
}

export async function saveWorldInfo(name, data, immediately = false) {
    name = String(name ?? '');
    if (name === '' || !data) return;
    normalizeCharacterFilters(data);
    reads.delete(name);
    // A data object from another book (duplicate/rename) or a newly created
    // document may only create a new name. It must not inherit a newer remote
    // revision simply because another reader refreshed the cache.
    const known = documents.get(data);
    const stamp = known?.name === name ? known : {name, revision: 'missing'};
    // Never replace an independently edited queued draft before its CAS can
    // settle. Preserve it on failure; on success the second stale draft must
    // use its original revision and will conflict safely instead of overwriting.
    const queued = dirty.get(name);
    if (queued && queued.stamp !== stamp) {
        await flushWorldInfoSaves('worldinfo_independent_draft', [name]);
        if (dirty.has(name) && dirty.get(name).stamp !== stamp) {
            throw new Error('Another world info draft is still awaiting persistence');
        }
    }
    if (stamp.parent) {
        // Only an exact snapshot of the bytes that really committed may
        // follow its parent. A stale clean clone never acquires that revision.
        if (stamp.baseRevision === stamp.parent.revision) stamp.revision = stamp.baseRevision;
        delete stamp.parent;
        delete stamp.baseRevision;
    }
    documents.set(data, stamp);
    stamps.set(name, stamp);
    worldInfoCache.set(name, data);
    dirty.set(name, { data, stamp, revision: ++revision });
    worldInfoActivity.dispatchEvent(new Event('change'));
    if (immediately) {
        try {
            await flushWorldInfoSaves('worldinfo_immediate_save', [name]);
        } catch (error) {
            reportSaveError(error);
            throw error;
        }
    } else {
        saveDebounced();
    }
}

/** Discard the working document and pending edits after an external write or deletion. */
export function discardWorldInfoDocument(name) {
    // A detached transform may still be running. It cannot create a deleted
    // book or borrow the revision of its replacement, even under the same name.
    if (extensionReads.has(name)) extensionReads.set(name, { conflict: true });
    dirty.delete(name);
    reads.delete(name);
    worldInfoCache.delete(name);
    stamps.delete(name);
}

/** Drop only the cached read after a sync commit. Keep a newer working edit. */
export function invalidateSyncedWorldInfo(name) {
    if (dirty.has(name)) return false;
    discardWorldInfoDocument(name);
    return true;
}

export function deleteWorldInfoDocument(name) {
    return enqueueWrite(async () => {
        const response = await fetch('/api/worldinfo/delete', {
            method: 'POST',
            headers: getRequestHeaders(),
            body: JSON.stringify({ name }),
        });
        if (!response.ok) return false;
        discardWorldInfoDocument(name);
        return true;
    });
}

// Iframe listeners read world info from disk through /api, so flush pending edits first.
for (const event of [
    event_types.CHAT_CHANGED,
    event_types.CHAT_LOADED,
    event_types.GENERATION_STARTED,
    event_types.GENERATE_BEFORE_COMBINE_PROMPTS,
]) {
    eventSource.makeFirst(event, () => flushWorldInfoSaves(`event:${event}`));
}

registerLifecycleFlushHandler('world-info', reason => {
    if (!dirty.size) return Promise.resolve();
    return flushWorldInfoSaves(reason).catch(reportSaveError);
});
