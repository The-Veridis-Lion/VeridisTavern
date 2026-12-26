// @ts-check

/** Fill missing DTO fields without replacing saved settings with defaults. @param {any} defaults @param {any} saved */
function mergeDefaults(defaults, saved) {
    const result = { ...defaults, ...saved };
    for (const key of Object.keys(defaults)) {
        if (defaults[key] !== null && typeof defaults[key] === 'object' && !Array.isArray(defaults[key])) {
            result[key] = mergeDefaults(defaults[key], saved?.[key]);
        }
    }
    return result;
}

/** Match the native host's startup migration while preserving other session data.
 * @param {Record<string, any>} value @param {Record<string, any>} defaults */
function normalizeRuntimeSettings(value, defaults) {
    let changed = false;
    for (const key of ['panel_runtime_profile', 'chat_virtualization_enabled', 'cold_swipes_enabled']) {
        if (Object.hasOwn(value, key)) {
            delete value[key];
            changed = true;
        }
    }
    for (const key of ['embedded_runtime_profile', 'codemirror_editor_enabled']) {
        if (value[key] !== defaults[key]) {
            value[key] = defaults[key];
            changed = true;
        }
    }
    return changed;
}

/** @param {import('./install.js').HostStatePart} store @param {() => Promise<any>} loadDefaults */
export function createSettings(store, loadDefaults) {
    /** Option fields ignore null; arrays and scalar values replace, objects update declared fields. @param {any} target @param {any} patch @param {any} shape */
    function applyOptions(target, patch, shape) {
        for (const key of Object.keys(shape)) {
            const value = patch[key];
            if (value == null) continue;
            if (shape[key] !== null && typeof shape[key] === 'object' && !Array.isArray(shape[key])) {
                applyOptions(target[key], value, shape[key]);
            } else target[key] = value;
        }
    }
    /** @param {any} initial */
    const read = initial => structuredClone(mergeDefaults(initial, store.load() ?? {}));
    return {
        async get() {
            const initial = await loadDefaults();
            const value = read(initial);
            if (normalizeRuntimeSettings(value, initial)) store.save(structuredClone(value));
            return value;
        },
        /** @param {any} patch */
        async update(patch) {
            patch = structuredClone(patch);
            const initial = await loadDefaults();
            const value = read(initial);
            // Not in the update DTO; each has its own command.
            const { updates, allow_keys_exposure: _keys, request_proxy: _proxy, ...options } = patch;
            applyOptions(value, options, initial);
            normalizeRuntimeSettings(value, initial);
            // This DTO contains required fields rather than nested Option patches.
            if (updates != null) {
                if (updates.channel != null) value.updates.channel = updates.channel;
                value.updates.startup_popup.dismissed_release_token = updates.startup_popup.dismissed_release_token ?? null;
            }
            store.save(value);
            return structuredClone(value);
        },
    };
}
