import { describePresetScripts, sameScriptSources } from './preset-script-layout.mjs';

// Both the field list and its validation belong to the computer. Diff only what
// the frontend changed after initialization, never send a replacement snapshot.
export function settingsPatch(before, after, editable) {
    const patch = {};
    const different = (a, b) => a !== b && JSON.stringify(a) !== JSON.stringify(b);
    function collect(section, previous, current) {
        for (const key of editable[section]) {
            const value = current?.[key];
            if (value !== undefined && different(previous?.[key], value)) {
                (patch[section] ??= {})[key] = value;
            }
        }
    }
    collect('common', before, after);
    collect('power_user', before.power_user, after.power_user);
    collect('oai_settings', before.oai_settings, after.oai_settings);
    collect('reasoning', before.power_user?.reasoning, after.power_user?.reasoning);
    collect('presetTransfer', before.extension_settings?.presetTransfer, after.extension_settings?.presetTransfer);
    const prev = before.extension_settings?.tavern_helper;
    const next = after.extension_settings?.tavern_helper;
    if (prev && next) {
        collect('render', prev.render, next.render);
        collect('macro', prev.macro, next.macro);
        const previous = prev.script?.enabled;
        const current = next.script?.enabled;
        if (previous && current) {
            if (previous.global !== current.global) patch.global = current.global;
            for (const scope of ['characters', 'presets', 'worldbooks']) {
                const old = new Set(previous[scope]);
                const active = new Set(current[scope]);
                for (const id of new Set([...old, ...active])) {
                    if (old.has(id) !== active.has(id)) (patch.scopes ??= []).push({ scope, id, enabled: active.has(id) });
                }
            }
        }
        if (different(prev.script?.scripts, next.script?.scripts)) {
            const a = describePresetScripts(prev.script?.scripts);
            const b = describePresetScripts(next.script?.scripts);
            if (sameScriptSources(a.sources, b.sources) && different(a.layout, b.layout)) patch.script_layout = b.layout;
        }
    }
    // A persona is a complete record stored in its avatar PNG. Send the name
    // and description together for changed ids, without touching other avatars.
    const fields = ['personas', 'persona_descriptions'];
    if (fields.some(k => patch.power_user?.[k])) {
        const ids = new Set();
        for (const key of fields) {
            delete patch.power_user[key];
            for (const [id, value] of Object.entries(after.power_user[key] ?? {})) {
                if (different(before.power_user?.[key]?.[id], value)) ids.add(id);
            }
        }
        for (const id of ids) {
            for (const key of fields) {
                const value = after.power_user[key]?.[id];
                if (value !== undefined) (patch.power_user[key] ??= Object.create(null))[id] = value;
            }
        }
    }
    return patch;
}
