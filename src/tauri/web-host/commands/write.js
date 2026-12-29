// @ts-check
import { characterAvatarFileNameFromStem } from '../../main/services/characters/character-identity.js';
import { readCharacter } from './read.js';
import { commandErrorForStatus } from '../../../scripts/util/command-error-utils.js';

/** @param {ReturnType<import('../backend.js').createBackend>} backend @returns {import('../install.js').CommandHandlers} */
export function createWriteCommands(backend) {
    const { request } = backend;
    /** @param {string} url @param {any} data @param {string} invalidMessage */
    async function savePresentationSettings(url, data, invalidMessage) {
        const response = await backend.send(url, JSON.stringify(data));
        if (response.status >= 200 && response.status < 300) return;
        const message = response.status === 409
            ? 'The computer has a different version. Refresh before overwriting.'
            : response.status === 400 ? invalidMessage : String(response.body);
        throw commandErrorForStatus(response.status, message);
    }
    return {
        save_preset: ({ dto }) => {
            if (dto.apiId !== 'reasoning') throw { Unsupported: 'Unsupported preset type' };
            return backend.json('/api/presets/save', dto);
        },
        save_theme: ({ dto }) => savePresentationSettings('/api/themes/save', dto,
            'This theme contains unsupported settings. Save it on the computer.'),
        save_quick_reply_set: ({ payload }) => savePresentationSettings('/api/quick-replies/save', payload,
            'The phone can only save plain-text Quick Replies without shortcuts or automatic triggers.'),
        update_character_card_data: async ({ name, dto }) => {
            if (dto.avatar_path != null || dto.crop != null) throw { Unsupported: 'Web Host does not edit character avatars' };
            const card = JSON.parse(dto.card_json);
            const data = card.data;
            const extensions = data.extensions ?? {};
            const fields = {
                ...Object.fromEntries(Object.entries(data).filter(([, value]) => typeof value === 'string')),
                ch_name: data.name, avatar_url: characterAvatarFileNameFromStem(name),
                chat: card.chat, create_date: card.create_date, json_data: dto.card_json,
                tags: (data.tags ?? []).join(','),
                fav: String(extensions.fav ?? false), talkativeness: String(extensions.talkativeness ?? 0.5),
                world: extensions.world ?? '',
                depth_prompt_prompt: extensions.depth_prompt?.prompt ?? '',
                depth_prompt_depth: String(extensions.depth_prompt?.depth ?? 4),
                depth_prompt_role: extensions.depth_prompt?.role ?? 'system',
            };
            /** @type {import('../install.js').FormEntries['entries']} */
            const entries = [];
            for (const [key, value] of Object.entries(fields)) {
                if (value !== undefined) entries.push([key, String(value)]);
            }
            for (const greeting of data.alternate_greetings ?? []) entries.push(['alternate_greetings', greeting]);
            await request('/api/characters/edit', { kind: 'form', entries });
            return readCharacter(backend, name);
        },
        merge_character_card_data: async ({ name, dto }) => {
            await request('/api/characters/merge-attributes', JSON.stringify({ ...dto.update, avatar: characterAvatarFileNameFromStem(name) }));
            return readCharacter(backend, name);
        },
        persist_character_chat_selection: async ({ dto }) => {
            await request('/api/characters/merge-attributes', JSON.stringify(dto));
        },
    };
}
