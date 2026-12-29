import { getContext as context } from '../st-context.js';
import { transfer, removeEntries, orderedEntries, setEntryEnabled, GLOBAL_CHARACTER_ID } from './transfer.js';
import { normalizeEntryGroups, assignEntries, readPresetListGroups } from './groups.js';

export { context };
const manager = () => context().getPresetManager('openai');
const library = () => manager().getPresetList();
export const current = () => library().settings.preset_settings_openai;
export const names = () => Object.keys(library().preset_names);
export const order = preset => preset.prompt_order?.find(o => Number(o.character_id) === GLOBAL_CHARACTER_ID)?.order ?? [];
export const identifiers = preset => order(preset).map(row => row.identifier);
export const entryGroups = preset => normalizeEntryGroups(preset.extensions?.entryGrouping, identifiers(preset));

// This is the shared settings section exposed by VeridisTavern's paired browser.
export function folders() {
    let legacy;
    try { legacy = localStorage.getItem('pt-preset-list-grouping-state'); } catch {}
    return readPresetListGroups(context().extensionSettings, legacy);
}

export function saveFolders(next) {
    const shared = context().extensionSettings.presetTransfer ??= {};
    shared.presetListGroupingState = next;
    void import('../../script.js').then(({ saveSettings }) => saveSettings());
}

function cached(name) {
    const { presets, preset_names } = library();
    return presets[preset_names[name]];
}

const pending = new Map();
export async function load(name) {
    const saved = cached(name);
    if (!saved) throw Error('找不到预设，请重新选择。');
    if (!saved.__vtDeferred) return saved;
    // On /full the host sends names first. Fetching one file must not select it.
    if (!pending.has(name)) {
        const request = window.__VT_LAN_READ_PRESET__(name).then(preset => {
            const { presets, preset_names } = library();
            if (cached(name) === saved) presets[preset_names[name]] = preset;
            return cached(name);
        }).finally(() => pending.delete(name));
        pending.set(name, request);
    }
    return pending.get(name);
}

export function view(name) {
    const saved = cached(name);
    if (!saved || name !== current()) return saved;
    const { settings } = library();
    return {
        ...saved,
        prompts: settings.prompts ?? saved.prompts,
        prompt_order: settings.prompt_order ?? saved.prompt_order,
        extensions: {
            ...saved.extensions, ...settings.extensions,
            // /full restores the live script/regex snapshot separately. The
            // preset file owns grouping and can be newer than that snapshot.
            entryGrouping: saved.extensions?.entryGrouping ?? settings.extensions?.entryGrouping,
        },
    };
}

export function syncActiveGroups() {
    if (!window.__VT_LAN_SAVE_PRESET__) return;
    const groups = cached(current())?.extensions?.entryGrouping;
    const { settings } = library();
    if (groups) (settings.extensions ??= {}).entryGrouping = structuredClone(groups);
}

const grouped = (preset, groups) => ({ ...preset, extensions: { ...preset.extensions, entryGrouping: groups } });
const pauseKey = 'veridisPausedEntries';
export const isPaused = group => Array.isArray(group?.[pauseKey]);

let pendingMutation = Promise.resolve();
function mutate(operation) {
    const next = pendingMutation.then(operation);
    pendingMutation = next.catch(() => {});
    return next;
}

function prunePause(group) {
    if (!isPaused(group)) return;
    const members = new Set(group.memberIdentifiers);
    group[pauseKey] = group[pauseKey].filter(id => members.has(id));
}

function enabledMembers(preset, members) {
    return orderedEntries(preset).filter(entry => entry.enabled && members.has(entry.identifier)).map(entry => entry.identifier);
}

function pauseNewMembers(preset, group, members) {
    if (!isPaused(group)) return preset;
    const enabled = enabledMembers(preset, new Set(members));
    group[pauseKey] = [...new Set([...group[pauseKey], ...enabled])];
    return setEntryEnabled(preset, new Set(enabled), false);
}

function uniqueGroupId(groups, base) {
    let id = base;
    for (let suffix = 2; groups.some(group => group.id === id); suffix++) id = `${base}-${suffix}`;
    return id;
}

function inPromptOrder(preset, members) {
    const remaining = new Set(members);
    return [...identifiers(preset).filter(id => remaining.delete(id)), ...remaining];
}

// Transfer memberships by ID, resolving range-based groups before rows move.
function copyGroups(result, source, target) {
    const added = new Map(result.added.map(({ from, to }) => [from, to]));
    const groups = entryGroups(target);
    // Freeze old ranges before inserting a new row between their endpoints.
    let changed = Array.isArray(target.extensions?.entryGrouping)
        && groups.some((g, i) => g.memberIdentifiers && !target.extensions.entryGrouping[i]?.memberIdentifiers);
    for (const group of entryGroups(source)) {
        const members = group.memberIdentifiers?.map(id => added.get(id)).filter(Boolean);
        if (!members?.length) continue;
        const same = groups.find(g => g.name === group.name && Array.isArray(g.memberIdentifiers));
        if (same) {
            same.memberIdentifiers = inPromptOrder(result.target, [...same.memberIdentifiers, ...members]);
            result.target = pauseNewMembers(result.target, same, members);
        }
        else {
            const copy = { ...group, id: uniqueGroupId(groups, group.id), memberIdentifiers: members };
            if (isPaused(copy)) copy[pauseKey] = copy[pauseKey].map(id => added.get(id)).filter(Boolean);
            groups.push(copy);
        }
        changed = true;
    }
    if (changed) result.target = grouped(result.target, groups);
}

function assignTransfer(result, target, options, sourceGroup) {
    const groups = entryGroups(target);
    if (sourceGroup) {
        const copy = {
            ...sourceGroup,
            id: uniqueGroupId(groups, sourceGroup.id),
            memberIdentifiers: result.added.map(pair => pair.to),
        };
        if (isPaused(copy)) copy[pauseKey] = copy[pauseKey].map(id => result.mappings.get(id)).filter(Boolean);
        groups.push(copy);
    } else if (options.targetGroupId != null) {
        const destination = groups.find(group => group.id === options.targetGroupId && Array.isArray(group.memberIdentifiers));
        if (!destination) throw Error('目标分组已变更，请重新选择。');
        const members = result.added.map(pair => pair.to);
        destination.memberIdentifiers = inPromptOrder(result.target, [...destination.memberIdentifiers, ...members]);
        result.target = pauseNewMembers(result.target, destination, members);
    }
    // Resolve any legacy ranges before inserting rows, including ungrouped copies.
    if (groups.length) result.target = grouped(result.target, groups);
}

function withoutMembers(preset, removed) {
    const groups = entryGroups(preset);
    if (!groups.some(g => g.memberIdentifiers?.some(id => removed.has(id)))) return preset.extensions;
    for (const group of groups) {
        if (!group.memberIdentifiers) continue;
        group.memberIdentifiers = group.memberIdentifiers.filter(id => !removed.has(id));
        prunePause(group);
    }
    return { ...preset.extensions, entryGrouping: groups.filter(g => !g.memberIdentifiers || g.memberIdentifiers.length) };
}

// Only write prompt deltas into active settings. Its temperature, scripts,
// unsaved prompt text, other order rows and chat draft are owned by the host.
function applyActive(name, update, redraw) {
    if (current() !== name) return;
    const { settings } = library();
    const before = view(name);
    const after = update(before);
    if (before.prompts !== after.prompts) settings.prompts = after.prompts;
    if (before.prompt_order !== after.prompt_order) settings.prompt_order = after.prompt_order;
    if (before.extensions?.entryGrouping !== after.extensions?.entryGrouping) {
        (settings.extensions ??= {}).entryGrouping = after.extensions.entryGrouping;
    }
    const changedOrder = before.prompt_order !== after.prompt_order;
    if (redraw) {
        // render(false) updates the prompt list without generating a preview.
        void import('/scripts/openai.js').then(mod => mod.promptManager?.render(false))
            .catch(error => console.error('[Veridis Presets] 无法刷新提示词列表。', error));
    }
    return changedOrder;
}

async function persist(name, before, next, update, redraw = true) {
    if (cached(name) !== before) throw Error('这个预设刚被修改，请重试。');
    if (window.__VT_LAN_SAVE_PRESET__) {
        const changes = {};
        if (before.prompts !== next.prompts) changes.prompts = next.prompts;
        if (before.prompt_order !== next.prompt_order) changes.prompt_order = next.prompt_order;
        if (before.extensions?.entryGrouping !== next.extensions?.entryGrouping) {
            changes.extensions = { entryGrouping: next.extensions.entryGrouping };
        }
        await window.__VT_LAN_SAVE_PRESET__(name, name, changes);
    } else {
        await manager().savePreset(name, next, { skipUpdate: true });
    }
    const { presets, preset_names } = library();
    if (cached(name) === before) {
        const changedOrder = applyActive(name, update, redraw);
        presets[preset_names[name]] = next;
        if (name !== current()) return;
        // /full restores live prompt_order over the preset file. Commit both
        // before returning to the editor so an immediate reload cannot lose rows.
        if (changedOrder && window.__VT_LAN_SAVE_PRESET__) {
            const { saveSettings } = await import('/script.js');
            if (!await saveSettings()) {
                context().saveSettingsDebounced();
                toastr.warning('预设已保存，当前会话设置仍待同步。');
            }
            return;
        }
        context().saveSettingsDebounced();
    }
}

export async function classifyEntries(name, ids, groupName, { groupId } = {}) {
    return mutate(async () => {
        const before = await load(name);
        const active = view(name);
        const previous = entryGroups(active);
        let groups;
        if (groupId) {
            const moved = new Set(ids);
            groups = entryGroups(active);
            const destination = groups.find(group => group.id === groupId && Array.isArray(group.memberIdentifiers));
            if (!destination) throw Error('目标分组已变更，请重新选择。');
            for (const group of groups) {
                if (!group.memberIdentifiers) continue;
                group.memberIdentifiers = group === destination
                    ? inPromptOrder(active, [...group.memberIdentifiers, ...moved])
                    : group.memberIdentifiers.filter(id => !moved.has(id));
            }
            groups = groups.filter(group => !group.memberIdentifiers || group.memberIdentifiers.length);
        } else {
            groups = assignEntries(active.extensions?.entryGrouping, identifiers(active), ids, groupName);
        }
        const newlyPaused = new Set();
        for (const group of groups) {
            if (!isPaused(group)) continue;
            prunePause(group);
            const existing = new Set(previous.find(candidate => candidate.id === group.id)?.memberIdentifiers);
            const added = new Set(group.memberIdentifiers.filter(id => !existing.has(id)));
            if (!added.size) continue;
            group[pauseKey] = [...new Set([...group[pauseKey], ...enabledMembers(active, added)])];
            for (const id of added) newlyPaused.add(id);
        }
        const change = preset => grouped(setEntryEnabled(preset, newlyPaused, false), groups);
        await persist(name, before, change(before), change, newlyPaused.size > 0);
    });
}

export async function toggleGroup(name, groupId) {
    return mutate(async () => {
        const before = await load(name);
        const active = view(name);
        const groups = entryGroups(active);
        const group = groups.find(group => group.id === groupId && Array.isArray(group.memberIdentifiers));
        if (!group) return;
        const resume = isPaused(group);
        const members = new Set(group.memberIdentifiers);
        let changed;
        if (resume) {
            const present = new Set(orderedEntries(active).map(entry => entry.identifier));
            changed = new Set(group[pauseKey].filter(id => members.has(id) && present.has(id)));
            delete group[pauseKey];
        } else {
            group[pauseKey] = enabledMembers(active, members);
            changed = members;
        }
        const change = preset => grouped(setEntryEnabled(preset, changed, resume), groups);
        await persist(name, before, change(before), change);
    });
}

export async function forgetPausedEntry(name, identifier) {
    if (!identifier) return;
    const remembersEntry = group => isPaused(group) && group.memberIdentifiers?.includes(identifier)
        && group[pauseKey].includes(identifier);
    const stored = cached(name)?.extensions?.entryGrouping;
    if (!Array.isArray(stored) || !stored.some(remembersEntry)) return;
    return mutate(async () => {
        const before = await load(name);
        const groups = entryGroups(view(name));
        const changed = groups.filter(remembersEntry);
        if (!changed.length) return;
        for (const group of changed) group[pauseKey] = group[pauseKey].filter(id => id !== identifier);
        const change = preset => grouped(preset, groups);
        await persist(name, before, change(before), change, false);
    });
}

export async function deleteGroup(name, groupId) {
    return mutate(async () => {
        const before = await load(name);
        const groups = entryGroups(view(name));
        const remaining = groups.filter(group => group.id !== groupId);
        if (remaining.length === groups.length) return;
        const change = preset => grouped(preset, remaining);
        await persist(name, before, change(before), change, false);
    });
}

// An anchor can exist only in an unsaved active draft. Position the on-disk
// copy beside its nearest saved neighbor without writing the whole draft.
function positionForSavedTarget(options, saved, active) {
    if (saved === active) return options;
    const savedIds = new Set(identifiers(saved));
    const activeIds = identifiers(active);
    const { position, targetIdentifier } = options;
    let index = position;
    if (position === 'before' || position === 'after') {
        if (savedIds.has(targetIdentifier)) return options;
        index = activeIds.indexOf(targetIdentifier);
        if (index === -1) return options;
        if (position === 'after') index++;
    }
    if (!Number.isInteger(index) || index < 0 || index > activeIds.length) return options;
    const neighbor = activeIds.slice(index).find(id => savedIds.has(id));
    return neighbor ? { ...options, position: 'before', targetIdentifier: neighbor } : { ...options, position: 'end' };
}

export async function send(from, to, selected, options = {}) {
    return mutate(() => sendPresetEntries(from, to, selected, options));
}

async function sendPresetEntries(from, to, selected, options) {
    if (!from || !to || from === to) throw Error('请选两个不同的预设。');
    const [original, target] = await Promise.all([load(from), load(to)]);
    const source = view(from);
    const targetView = view(to);
    const explicitDestination = options.sourceGroupId != null || options.targetGroupId !== undefined;
    const sourceGroup = options.sourceGroupId == null ? null
        : entryGroups(source).find(group => group.id === options.sourceGroupId && Array.isArray(group.memberIdentifiers));
    if (options.sourceGroupId != null && !sourceGroup) throw Error('来源分组已变更，请重新选择。');
    const copyOptions = explicitDestination ? {
        ...options, move: sourceGroup ? false : options.move,
        insertCopies: true, preserveRequestedOrder: Boolean(sourceGroup),
    } : options;
    const placeGroups = (result, destination) => {
        if (explicitDestination) assignTransfer(result, destination, options, sourceGroup);
        else copyGroups(result, source, destination);
    };
    const requested = sourceGroup?.memberIdentifiers ?? selected;
    const result = transfer(source, target, requested, {
        ...positionForSavedTarget(copyOptions, target, targetView),
        alternateTarget: explicitDestination && target !== targetView ? targetView : undefined,
    });
    if (!result.added.length) return result;
    placeGroups(result, target);
    const ids = result.added.map(pair => pair.from);
    const appendLive = live => {
        const liveResult = transfer(source, live, ids, {
            ...positionForSavedTarget(copyOptions, live, targetView),
            move: false, alternateTarget: explicitDestination ? target : undefined,
        });
        placeGroups(liveResult, live);
        return liveResult.target;
    };
    // A move is copy-first. Never remove the source until the destination acknowledges.
    await persist(to, target, result.target, appendLive);
    if (result.moved.length) {
        const removed = new Set(result.moved);
        const remove = preset => ({
            ...(preset === source ? result.source : removeEntries(preset, removed)),
            extensions: withoutMembers(preset, removed),
        });
        try {
            await persist(from, original, remove(original), remove);
        } catch {
            throw Error('目标已保存，来源未能移除。两边都保留了条目。');
        }
    }
    return result;
}

// Move only the selected global order entry. Per-character orders and prompt
// definitions (including unsaved text) belong to the host and stay intact.
export function moveRule(name, id, destination) {
    return mutate(async () => {
        const saved = await load(name);
        if (current() !== name) return;
        const live = view(name);
        const groups = entryGroups(live);
        const target = groups.find(g => g.id === destination.groupId);
        const source = groups.find(g => g.memberIdentifiers?.includes(id));
        const row = order(live).find(item => item.identifier === id);
        if (!row || (destination.groupId && !target)) return;
        if (source !== target) {
            const enabled = row.enabled || Boolean(source?.[pauseKey]?.includes(id));
            if (source) {
                source.memberIdentifiers = source.memberIdentifiers.filter(member => member !== id);
                prunePause(source);
            }
            if (target) {
                target.memberIdentifiers.push(id);
                if (enabled && isPaused(target)) target[pauseKey].push(id);
            }
            destination = { ...destination, enabled: enabled && (!target || !isPaused(target)) };
        }
        function change(preset) {
            const rows = order(preset).slice();
            const index = rows.findIndex(r => r.identifier === id);
            if (index < 0) return preset;
            const [item] = rows.splice(index, 1);
            const { position, targetIdentifier } = positionForSavedTarget(destination, preset, live);
            const anchor = rows.findIndex(r => r.identifier === targetIdentifier);
            const at = position === 'start' ? 0 : anchor < 0 ? rows.length : anchor + Number(position === 'after');
            rows.splice(at, 0, destination.enabled === undefined ? item : { ...item, enabled: destination.enabled });
            const next = { ...preset, prompt_order: preset.prompt_order.map(slot =>
                Number(slot.character_id) === GLOBAL_CHARACTER_ID ? { ...slot, order: rows } : slot) };
            return grouped(next, groups.filter(g => g.memberIdentifiers?.length !== 0).map(g =>
                g === target ? { ...g, memberIdentifiers: inPromptOrder(next, g.memberIdentifiers) } : g));
        }
        const next = change(saved);
        if (next !== saved) await persist(name, saved, next, change);
        else {
            applyActive(name, change, true);
            context().saveSettingsDebounced();
        }
    });
}
