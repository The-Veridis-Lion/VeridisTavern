export const CHARACTER_FILTER_TYPES = {
    CHARACTER: 'character',
    TAG: 'tag',
    PERSONA: 'persona',
};

export const CHARACTER_FILTER_STATES = {
    ONE_OF: 'oneOf',
    REQUIRED: 'required',
    EXCLUDED: 'excluded',
};

const { CHARACTER, TAG, PERSONA } = CHARACTER_FILTER_TYPES;
const { ONE_OF, REQUIRED, EXCLUDED } = CHARACTER_FILTER_STATES;
const types = new Set(Object.values(CHARACTER_FILTER_TYPES));
const states = new Set(Object.values(CHARACTER_FILTER_STATES));

export function isCharacterFilterItem(item) {
    return types.has(item?.type) && typeof item.name === 'string' && states.has(item.state);
}

export function migrateCharacterFilter(filter) {
    if (Array.isArray(filter)) {
        // Early versions used an exclude flag on each item.
        if (!filter.some(item => item && Object.hasOwn(item, 'exclude') && !states.has(item.state))) return filter;
        return filter.map(item => {
            if (!item || !types.has(item.type) || !Object.hasOwn(item, 'exclude') || states.has(item.state)) return item;
            const { exclude, ...rest } = item;
            return { ...rest, state: exclude ? EXCLUDED : ONE_OF };
        });
    }

    const names = Array.isArray(filter?.names) ? filter.names : [];
    const tags = Array.isArray(filter?.tags) ? filter.tags : [];
    const nameState = filter?.isExclude ? EXCLUDED : ONE_OF;
    // SillyTavern 1.20 converts combined character and tag inclusion to required tags.
    const tagState = filter?.isExclude ? EXCLUDED : (names.length ? REQUIRED : ONE_OF);
    return [
        ...names.map(name => ({ type: CHARACTER, name, state: nameState })),
        ...tags.map(name => ({ type: TAG, name, state: tagState })),
    ];
}

export function evaluateCharacterFilter(filter, { character, tags, persona }) {
    let needsOneOf = false;
    let matchesOneOf = false;
    for (const item of filter) {
        if (!isCharacterFilterItem(item)) continue;
        const matches = item.type === CHARACTER ? item.name === character
            : item.type === PERSONA ? item.name === persona : tags.includes(item.name);
        switch (item.state) {
            case EXCLUDED:
                if (matches) return { pass: false, reason: 'excluded item matched' };
                break;
            case REQUIRED:
                if (!matches) return { pass: false, reason: 'required item not matched' };
                break;
            case ONE_OF:
                needsOneOf = true;
                matchesOneOf ||= matches;
                break;
        }
    }
    if (needsOneOf && !matchesOneOf) return { pass: false, reason: 'no oneOf item matched' };
    return { pass: true, reason: '' };
}
