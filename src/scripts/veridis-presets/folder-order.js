import { normalizePresetListGroups } from './groups.js';

export function presetFolderOrder(state, names) {
    const assigned = new Set(Object.values(state.groups).flat());
    const known = new Set(state.order);
    return [...state.order, ...names.filter(name => !assigned.has(name) && !known.has('p:' + name)).map(name => 'p:' + name)];
}

// A group uses a preset name as its reference, the root uses an order token.
export function placePreset(state, names, preset, { group = '', reference, side }) {
    if (!names.includes(preset)) return;
    const next = normalizePresetListGroups(state);
    const root = presetFolderOrder(next, names);
    const token = 'p:' + preset;
    const source = Object.keys(next.groups).find(key => next.groups[key].includes(preset)) ?? '';
    if (group && !Object.hasOwn(next.groups, group)) return;
    const original = group ? next.groups[group] : root;
    const moving = group ? preset : token;
    if (reference === moving || (reference !== undefined && !original.includes(reference))) return;

    const sequence = original.filter(item => item !== moving);
    const index = reference === undefined ? (side === 'before' ? 0 : sequence.length)
        : sequence.indexOf(reference) + (side === 'after' ? 1 : 0);
    sequence.splice(index, 0, moving);
    if (source === group && sequence.every((item, idx) => item === original[idx])) return;

    if (source && source !== group) next.groups[source] = next.groups[source].filter(name => name !== preset);
    if (group) {
        next.groups[group] = sequence;
        next.order = root.filter(item => item !== token);
    } else {
        next.order = sequence;
    }
    return normalizePresetListGroups(next);
}
