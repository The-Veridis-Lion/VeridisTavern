export const GLOBAL_CHARACTER_ID = 100001;

// PromptManager supplies this order when there is no active order yet.
const defaultIdentifiers = [
    'agentSystemPrompt', 'main', 'worldInfoBefore', 'personaDescription',
    'charDescription', 'charPersonality', 'scenario', 'enhanceDefinitions',
    'nsfw', 'worldInfoAfter', 'dialogueExamples', 'agentTask',
    'chatHistory', 'jailbreak', 'agentResults',
];
const builtInIdentifiers = new Set(defaultIdentifiers);

const list = (value) => Array.isArray(value) ? value : [];
const copyJson = (value) => JSON.parse(JSON.stringify(value));
const identifierOf = (item) => typeof item?.identifier === 'string' && item.identifier ? item.identifier : null;

function indexPrompts(preset) {
    const prompts = new Map();
    for (const prompt of list(preset?.prompts)) {
        const id = identifierOf(prompt);
        if (id !== null && !prompts.has(id)) prompts.set(id, prompt);
    }
    return prompts;
}

function characterOrder(preset, characterId) {
    const orders = list(preset?.prompt_order);
    const index = orders.findIndex((entry) => entry != null && String(entry.character_id) === String(characterId));
    const order = list(orders[index]?.order);
    return { orders, index, order };
}

function effectiveOrder(order) {
    return order.length ? order : defaultIdentifiers.map((identifier) => ({
        identifier,
        enabled: identifier !== 'enhanceDefinitions',
    }));
}

function isProtected(prompt) {
    return Boolean(prompt.system_prompt || prompt.marker || builtInIdentifiers.has(prompt.identifier));
}

function describe(prompt, orderEntry, index) {
    return {
        identifier: prompt.identifier,
        name: prompt.name || prompt.identifier,
        enabled: orderEntry?.enabled === true,
        prompt,
        orderEntry,
        index,
        inOrder: orderEntry !== null,
        protected: isProtected(prompt),
    };
}

/** Read-only entry views. Unassigned definitions follow the active order. */
export function orderedEntries(preset, characterId = GLOBAL_CHARACTER_ID) {
    const remaining = indexPrompts(preset);
    const { order } = characterOrder(preset, characterId);
    const entries = [];
    for (const [index, row] of effectiveOrder(order).entries()) {
        const identifier = identifierOf(row);
        const prompt = remaining.get(identifier);
        if (!prompt) continue;
        entries.push(describe(prompt, row, index));
        remaining.delete(identifier);
    }
    for (const prompt of remaining.values()) entries.push(describe(prompt, null, null));
    return entries;
}

function sameJson(left, right) {
    if (left === right) return true;
    if (!left || !right || typeof left !== 'object' || typeof right !== 'object'
        || Array.isArray(left) !== Array.isArray(right)) return false;
    const keys = Object.keys(left);
    return keys.length === Object.keys(right).length
        && keys.every((key) => Object.prototype.hasOwnProperty.call(right, key) && sameJson(left[key], right[key]));
}

function sameDefinition(left, right) {
    const { identifier: leftId, ...leftBody } = left;
    const { identifier: rightId, ...rightBody } = right;
    return sameJson(leftBody, rightBody);
}

function copyPrefix(identifier) {
    return `${identifier}-veridis-copy`;
}

function findEquivalent(prompt, targetPrompts, sourceIdentifiers) {
    const original = targetPrompts.get(prompt.identifier);
    if (original && sameDefinition(original, prompt)) return prompt.identifier;

    const prefix = copyPrefix(prompt.identifier);
    for (const [identifier, targetPrompt] of targetPrompts) {
        if (sourceIdentifiers.has(identifier)) continue;
        const copyId = identifier === prefix
            || (identifier.startsWith(`${prefix}-`) && /^[1-9]\d*$/.test(identifier.slice(prefix.length + 1)));
        if (copyId && sameDefinition(targetPrompt, prompt)) return identifier;
    }
    return null;
}

function availableIdentifier(identifier, occupied, sourceIdentifiers) {
    if (!occupied.has(identifier)) return identifier;
    const prefix = copyPrefix(identifier);
    let candidate = prefix;
    for (let suffix = 2; occupied.has(candidate) || sourceIdentifiers.has(candidate); suffix++) {
        candidate = `${prefix}-${suffix}`;
    }
    return candidate;
}

function referencedIdentifiers(orders) {
    const used = new Set();
    for (const row of orders) {
        for (const entry of list(row?.order)) {
            const identifier = identifierOf(entry);
            if (identifier !== null) used.add(identifier);
        }
    }
    return used;
}

function insertionIndex(order, position, targetIdentifier) {
    if (position === 'start' || position === 'top') return 0;
    if (position === 'end' || position === 'bottom') return order.length;
    if (Number.isInteger(position) && position >= 0 && position <= order.length) return position;
    if (position === 'before' || position === 'after') {
        const anchorIndex = order.findIndex((row) => identifierOf(row) === targetIdentifier);
        if (anchorIndex !== -1) return anchorIndex + Number(position === 'after');
    }
    throw new RangeError('Invalid prompt insertion position');
}

function setOrder(preset, slot, rows, characterId) {
    const orders = slot.orders.slice();
    if (slot.index === -1) orders.push({ character_id: characterId, order: rows });
    else orders[slot.index] = { ...orders[slot.index], order: rows };
    return { ...preset, prompt_order: orders };
}

export function setEntryEnabled(preset, ids, enabled) {
    if (!ids.size) return preset;
    const slot = characterOrder(preset, GLOBAL_CHARACTER_ID);
    const rows = effectiveOrder(slot.order);
    let changed = false;
    const next = rows.map(row => {
        if (!ids.has(identifierOf(row)) || (row.enabled === true) === enabled) return row;
        changed = true;
        return { ...row, enabled };
    });
    return changed ? setOrder(preset, slot, next, GLOBAL_CHARACTER_ID) : preset;
}

export function removeEntries(preset, ids, characterId = GLOBAL_CHARACTER_ID) {
    const slot = characterOrder(preset, characterId);
    const rows = slot.order.filter((row) => !ids.has(identifierOf(row)));
    const changed = rows.length === slot.order.length ? preset : setOrder(preset, slot, rows, characterId);
    const remaining = referencedIdentifiers(list(changed.prompt_order));
    const definitions = indexPrompts(preset);
    const prompts = list(preset.prompts).filter((prompt) => {
        const identifier = identifierOf(prompt);
        return !ids.has(identifier) || remaining.has(identifier) || definitions.get(identifier) !== prompt;
    });
    return prompts.length === list(preset.prompts).length ? changed : { ...changed, prompts };
}

/**
 * Copy or move selected definitions in their source order. Unchanged fields
 * are shared with the inputs. Duplicate destinations keep their existing row.
 */
export function transfer(source, target, identifiers, {
    move = false, characterId = GLOBAL_CHARACTER_ID, position = 'end', targetIdentifier,
    insertCopies = false, preserveRequestedOrder = false, alternateTarget,
} = {}) {
    if (!source || typeof source !== 'object' || Array.isArray(source)
        || !target || typeof target !== 'object' || Array.isArray(target)) {
        throw new TypeError('Source and target presets must be objects');
    }
    const requested = new Set(list(identifiers));
    const added = [];
    const skipped = [];
    const retained = [];
    const mappings = new Map();
    const removed = new Set();
    const result = () => ({ source, target, added, skipped, retained, moved: [...removed], mappings });
    if (source === target) {
        skipped.push(...requested);
        return result();
    }

    const sourceEntries = orderedEntries(source, characterId);
    const sourceIdentifiers = new Set(sourceEntries.map((entry) => entry.identifier));
    const byId = preserveRequestedOrder ? new Map(sourceEntries.map(entry => [entry.identifier, entry])) : null;
    const entries = byId ? [...requested].map(id => byId.get(id)).filter(Boolean) : sourceEntries;
    const targetSlot = characterOrder(target, characterId);
    const targetPrompts = indexPrompts(target);
    const occupied = referencedIdentifiers(targetSlot.orders);
    for (const identifier of targetPrompts.keys()) occupied.add(identifier);
    if (alternateTarget) {
        for (const identifier of referencedIdentifiers(list(alternateTarget.prompt_order))) occupied.add(identifier);
        for (const identifier of indexPrompts(alternateTarget).keys()) occupied.add(identifier);
    }
    const newPrompts = [];
    const newRows = [];
    for (const entry of entries) {
        const { identifier, prompt, enabled, orderEntry } = entry;
        if (!requested.delete(identifier)) continue;

        const equivalent = insertCopies ? null : findEquivalent(prompt, targetPrompts, sourceIdentifiers);
        if (equivalent !== null) {
            skipped.push(identifier);
            mappings.set(identifier, equivalent);
            if (move) retained.push(identifier);
            continue;
        }

        const destination = availableIdentifier(identifier, occupied, sourceIdentifiers);
        const copied = { ...copyJson(prompt), identifier: destination };
        occupied.add(destination);
        targetPrompts.set(destination, copied);
        newPrompts.push(copied);
        newRows.push({ ...copyJson(orderEntry), identifier: destination, enabled });
        added.push({ from: identifier, to: destination });
        mappings.set(identifier, destination);
        if (move && entry.protected) retained.push(identifier);
        else if (move) removed.add(identifier);
    }
    skipped.push(...requested);
    if (newRows.length) {
        const order = effectiveOrder(targetSlot.order);
        const index = insertionIndex(order, position, targetIdentifier);
        const inserted = new Set(newRows.map((row) => row.identifier));
        // A new built-in definition can replace its implicit order row.
        const keep = (row) => !inserted.has(identifierOf(row));
        const nextOrder = [...order.slice(0, index).filter(keep), ...newRows, ...order.slice(index).filter(keep)];
        target = { ...setOrder(target, targetSlot, nextOrder, characterId), prompts: [...list(target.prompts), ...newPrompts] };
    }
    if (removed.size) source = removeEntries(source, removed, characterId);
    return result();
}
