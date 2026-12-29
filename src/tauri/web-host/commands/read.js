// @ts-check
// Synchronous SHA-256 keeps the revision comparison and backend write in one task.
import { sha256 } from '../../../lib.js';
import { commandErrorForStatus } from '../../../scripts/util/command-error-utils.js';
import { personaRecords } from '../../main/kernel/persona-projection.js';
import { characterAvatarFileNameFromStem } from '../../main/services/characters/character-identity.js';

/** @param {string} settings */
export function settingsRevision(settings) {
    return { hash_algorithm: 'web-host-settings-sha256-v1', settings_hash: sha256(settings) };
}

/** Keep ST's raw card body and metadata in the native command DTO. @param {any} character */
function characterDto(character) {
    return { ...character, extensions: character.data?.extensions ?? character.extensions, json_data: character.json_data ?? null };
}

/** @param {ReturnType<import('../backend.js').createBackend>} backend @param {string} name */
export async function readCharacter({ json }, name) {
    const avatar = characterAvatarFileNameFromStem(name);
    const character = await json('/api/characters/get', { avatar_url: avatar });
    if (typeof character.json_data !== 'string') throw new Error(`/api/characters/get (${avatar}): expected raw card text in json_data`);
    return characterDto(character);
}

/** @param {ReturnType<import('../backend.js').createBackend>} backend @returns {import('../install.js').CommandHandlers} */
export function createReadCommands(backend) {
    const { json } = backend;
    const getAllCharacters = async () => (await json('/api/characters/all')).map(characterDto);
    return {
        get_all_characters: getAllCharacters,
        get_all_groups: () => json('/api/groups/all'),
        get_group: async ({ id }) => {
            const groups = await json('/api/groups/all');
            return groups.find(/** @param {{ id: string }} group */ group => String(group.id) === String(id)) ?? null;
        },
        count_openai_tokens_batch: ({ dto }) => json('/api/tokenizers/openai/batch', { requests: dto.requests }),
        count_openai_token_prefixes: ({ dto }) => json('/api/tokenizers/openai/prefixes', {
            base: dto.base, suffixes: dto.suffixes, stop_at: dto.stop_at,
        }),
        list_chat_summaries: ({ character_filter, include_metadata }) => json('/api/chats/search', { character_filter, include_metadata }),
        search_chats: ({ characterFilter, query }) => json('/api/chats/search', { character_filter: characterFilter, query }),
        list_group_chat_summaries: ({ chat_ids, include_metadata }) => json('/api/chats/group/search', { chat_ids, include_metadata }),
        search_group_chats: ({ chat_ids, query }) => json('/api/chats/group/search', { chat_ids, query }),
        list_recent_chat_summaries: ({ include_metadata, max_entries, pinned }) => json('/api/chats/recent', { include_metadata, max_entries, pinned }),
        list_recent_group_chat_summaries: ({ chat_ids, include_metadata, max_entries, pinned }) => json('/api/chats/group/recent', { chat_ids, include_metadata, max_entries, pinned }),
        get_client_version: () => json('/version', undefined, 'GET'),
        list_active_agent_runs: () => [],
        get_bootstrap_metadata: async () => {
            const [characters, groups, avatars, secret_state] = await Promise.all([
                getAllCharacters(), json('/api/groups/all'), json('/api/avatars/get'), json('/api/secrets/read'),
            ]);
            return { characters, groups, avatars, secret_state };
        },
        get_sillytavern_settings: async () => {
            const response = await json('/api/settings/get');
            response.tauritavern_settings_revision = settingsRevision(response.settings);
            return new TextEncoder().encode(JSON.stringify(response));
        },
        get_personas: async () => backend.listPersonas
            ? backend.listPersonas()
            : personaRecords(JSON.parse((await json('/api/settings/get')).settings)),
        read_secret_state: () => json('/api/secrets/read'),
        get_character: ({ name }) => readCharacter(backend, name),
        get_character_chats_by_id: async ({ dto }) => {
            const chats = await json('/api/characters/chats', { avatar_url: characterAvatarFileNameFromStem(dto.name), simple: dto.simple });
            if (!Array.isArray(chats)) throw new Error('/api/characters/chats: expected an array');
            return chats.map(chat => ({
                file_name: chat.file_name, file_size: chat.file_size, chat_items: chat.chat_items,
                last_message: chat.mes, last_message_date: chat.last_mes,
            }));
        },
        get_all_backgrounds: async () => (await json('/api/backgrounds/all')).images,
        get_background_folders: () => json('/api/backgrounds/folders'),
        get_all_background_metadata: args => json('/api/image-metadata/all', args),
        get_world_info: async ({ dto }) => {
            const response = await backend.send('/api/worldinfo/get', JSON.stringify(dto));
            if (response.status !== 200) throw commandErrorForStatus(response.status, String(response.body));
            if (typeof response.body !== 'string') throw new Error('Expected a world info document');
            return new TextEncoder().encode(response.body);
        },
        list_world_info: async () => new TextEncoder().encode(JSON.stringify(await json('/api/worldinfo/list'))),
        normalize_world_info_name: ({ dto }) => json('/api/worldinfo/sanitize-name', dto),
    };
}
