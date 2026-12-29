import type { ContinuitySelection, SyncScopeDatasetCatalog } from './SyncContract';

const BASIC_IDS = {
    chats: 'chat.character.history',
    characters: 'character.cards',
    worlds: 'world.info',
} as const;

const GROUP_META = 'chat.group.metadata';
const GROUP_CHATS = 'chat.group.history';

const ALLOWED_IDS = new Set([
    ...Object.values(BASIC_IDS), GROUP_CHATS,
    'character.avatars', 'settings.core', 'settings.appearance', 'settings.presets', 'settings.layout',
    'preset.openai', 'preset.novelai', 'preset.textgen', 'preset.kobold',
    'prompt.instruct', 'prompt.context', 'prompt.sysprompt', 'prompt.reasoning',
    'quick.replies', 'ui.themes', 'ui.moving', 'media.backgrounds', 'media.assets',
    'media.user_images', 'user.files', 'user.workflows', 'extensions.store',
]);

export function continuityScopeCatalog(catalog: SyncScopeDatasetCatalog): SyncScopeDatasetCatalog {
    const supported = catalog.nativeDatasetIds ?? Object.values(BASIC_IDS);
    return {
        policyVersion: catalog.policyVersion,
        supportedDatasetIds: supported.filter(id => ALLOWED_IDS.has(id)
            && (id !== GROUP_CHATS || supported.includes(GROUP_META))),
        defaultDatasetIds: [BASIC_IDS.chats, BASIC_IDS.characters],
    };
}

export function continuityScopeIds(selection: ContinuitySelection): string[] {
    const extras = new Set(selection.datasetIds ?? []);
    if (extras.delete(GROUP_META)) extras.add(GROUP_CHATS);
    const basic = Object.entries(BASIC_IDS).flatMap(([key, id]) => selection[key as keyof typeof BASIC_IDS] ? [id] : []);
    return [...new Set([...basic, ...extras])].filter(id => ALLOWED_IDS.has(id));
}

export function continuityScopePatch(ids: string[]): Omit<ContinuitySelection, 'deviceIds'> {
    const extras = new Set(ids.filter(id => ALLOWED_IDS.has(id)));
    const chats = extras.delete(BASIC_IDS.chats);
    const characters = extras.delete(BASIC_IDS.characters);
    const worlds = extras.delete(BASIC_IDS.worlds);
    if (extras.has(GROUP_CHATS)) extras.add(GROUP_META);
    return { chats, characters, worlds, datasetIds: [...extras].sort() };
}
