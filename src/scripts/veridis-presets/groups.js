function isRecord(value) {
    return value !== null && typeof value === 'object' && !Array.isArray(value);
}

function cleanName(value) {
    return typeof value === 'string' ? value.trim() : '';
}

function namesOf(values) {
    return [...new Set((Array.isArray(values) ? values : []).map(cleanName).filter(Boolean))];
}

export function readPresetListGroups(extensionSettings, legacyStorageValue) {
    const old = extensionSettings?.presetTransfer?.presetListGroupingState;
    if (isRecord(old)) return normalizePresetListGroups(old);
    if (typeof legacyStorageValue === 'string') {
        try {
            legacyStorageValue = JSON.parse(legacyStorageValue);
        } catch {
            legacyStorageValue = undefined;
        }
    }
    return normalizePresetListGroups(legacyStorageValue);
}

export function normalizePresetListGroups(state) {
    const byName = new Map();
    const assigned = new Set();
    for (const [rawName, rawMembers] of Object.entries(state?.groups ?? {})) {
        const name = cleanName(rawName);
        if (!name) continue;
        const members = namesOf(rawMembers).filter(member => !assigned.has(member));
        if (!members.length) continue;
        for (const member of members) assigned.add(member);
        byName.set(name, [...(byName.get(name) ?? []), ...members]);
    }
    const collapsed = Object.fromEntries(Object.entries(state?.collapsed ?? {})
        .map(([name, value]) => [cleanName(name), Boolean(value)])
        .filter(([name]) => byName.has(name)));
    const tokens = new Set();
    for (const token of namesOf(state?.order)) {
        const prefix = token.slice(0, 2);
        const name = cleanName(token.slice(2));
        if (!name) continue;
        if ((prefix === 'g:' && byName.has(name)) || (prefix === 'p:' && !assigned.has(name))) {
            tokens.add(prefix + name);
        }
    }
    for (const name of byName.keys()) tokens.add('g:' + name);
    return { groups: Object.fromEntries(byName), order: [...tokens], collapsed };
}

export function assignPresets(state, names, group) {
    const next = normalizePresetListGroups(state);
    const targets = namesOf(names);
    if (!targets.length) return next;
    const targetSet = new Set(targets);
    const destination = cleanName(group);
    const destinationToken = 'g:' + destination;
    const hadDestination = destination && Object.hasOwn(next.groups, destination);
    const order = [];
    let inserted = false;
    for (const token of next.order) {
        const name = token.slice(2);
        if (token.startsWith('g:')) {
            const moved = next.groups[name].filter(member => targetSet.has(member));
            if (destination && !hadDestination && !inserted && moved.length) {
                order.push(destinationToken);
                inserted = true;
            }
            order.push(token);
            if (!destination) order.push(...moved.map(member => 'p:' + member));
        } else if (!targetSet.has(name) || !destination) {
            order.push(token);
        } else if (!hadDestination && !inserted) {
            order.push(destinationToken);
            inserted = true;
        }
    }
    for (const [name, members] of Object.entries(next.groups)) {
        if (name !== destination) next.groups[name] = members.filter(member => !targetSet.has(member));
    }
    if (destination) {
        const members = hadDestination ? next.groups[destination] : [];
        next.groups = { ...next.groups, [destination]: [...members, ...targets] };
        if (!hadDestination && !inserted) order.unshift(destinationToken);
    }
    next.order = order;
    return normalizePresetListGroups(next);
}

export function renamePresetGroup(state, oldName, newName) {
    const next = normalizePresetListGroups(state);
    const oldGroup = cleanName(oldName);
    const newGroup = cleanName(newName);
    if (!Object.hasOwn(next.groups, oldGroup) || (newGroup && Object.hasOwn(next.groups, newGroup))) {
        return next;
    }
    const members = next.groups[oldGroup];
    const oldToken = 'g:' + oldGroup;
    if (newGroup) {
        next.groups = { ...next.groups, [newGroup]: members };
        if (Object.hasOwn(next.collapsed, oldGroup)) {
            next.collapsed = { ...next.collapsed, [newGroup]: next.collapsed[oldGroup] };
        }
    }
    delete next.groups[oldGroup];
    delete next.collapsed[oldGroup];
    next.order = next.order.flatMap(token => {
        if (token !== oldToken) return [token];
        return newGroup ? ['g:' + newGroup] : members.map(member => 'p:' + member);
    });
    return next;
}

function orderedRange(group, orderedIdentifiers) {
    if (!Array.isArray(orderedIdentifiers)) return [];
    let first = group.startIndex;
    let last = group.endIndex;
    if (!(Number.isInteger(first) && Number.isInteger(last))) {
        first = group.legacyStartIndex;
        last = group.legacyEndIndex;
        if (typeof group.startIdentifier === 'string' || typeof group.endIdentifier === 'string') {
            first = orderedIdentifiers.indexOf(group.startIdentifier);
            last = orderedIdentifiers.indexOf(group.endIdentifier);
        }
    }
    if (!Number.isInteger(first) || !Number.isInteger(last)) return [];
    if (Math.min(first, last) < 0 || Math.max(first, last) >= orderedIdentifiers.length) return [];
    return namesOf(orderedIdentifiers.slice(Math.min(first, last), Math.max(first, last) + 1));
}

function nextGroupId(usedIds, start = 1) {
    let number = start;
    while (usedIds.has('veridis-preset-group-' + number)) number++;
    const id = 'veridis-preset-group-' + number;
    usedIds.add(id);
    return id;
}

export function normalizeEntryGroups(raw, orderedIdentifiers = []) {
    const groups = (Array.isArray(raw) ? raw : [raw]).filter(isRecord);
    const ids = new Set(groups.map(group => cleanName(group.id)).filter(Boolean));
    return groups.map((group, index) => {
        const explicit = [group.memberIdentifiers, group.memberIds, group.members].find(Array.isArray);
        const members = explicit ? namesOf(explicit) : orderedRange(group, orderedIdentifiers);
        if (!members.length) return { ...group };
        const {
            memberIds, members: oldMembers, startIdentifier, endIdentifier,
            startIndex, endIndex, legacyStartIndex, legacyEndIndex, unresolved, ...metadata
        } = group;
        return {
            ...metadata,
            id: cleanName(group.id) || nextGroupId(ids, index + 1),
            name: cleanName(group.name) || cleanName(group.groupName) || '分组',
            memberIdentifiers: members,
            mode: group.mode || 'inclusive',
        };
    });
}

export function assignEntries(raw, orderedIdentifiers, ids, groupName) {
    const groups = normalizeEntryGroups(raw, orderedIdentifiers);
    const moved = namesOf(ids);
    if (!moved.length) return groups;
    const movedSet = new Set(moved);
    const name = cleanName(groupName);
    const destination = name && groups.find(group =>
        group.name === name && Array.isArray(group.memberIdentifiers));
    const inPromptOrder = members => {
        const remaining = new Set(members);
        const ordered = (orderedIdentifiers ?? []).filter(id => remaining.delete(id));
        return [...ordered, ...remaining];
    };
    const result = [];
    for (const group of groups) {
        if (!Array.isArray(group.memberIdentifiers)) {
            result.push(group);
            continue;
        }
        if (group === destination) {
            group.memberIdentifiers = inPromptOrder([...group.memberIdentifiers, ...moved]);
        } else {
            group.memberIdentifiers = group.memberIdentifiers.filter(id => !movedSet.has(id));
        }
        if (group.memberIdentifiers.length) result.push(group);
    }
    if (name && !destination) {
        const usedIds = new Set(groups.map(group => group.id));
        result.push({ id: nextGroupId(usedIds), name, memberIdentifiers: inPromptOrder(moved), mode: 'inclusive' });
    }
    return result;
}
