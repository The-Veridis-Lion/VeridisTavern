// @ts-check

import { CHAT_SURFACE_PROTOCOL_VERSION } from '../services/chat-surface/participant-registry.js';
import {
    getChatSurfaceParticipantRegistry,
    getChatSurfaceContentPreparation,
} from '../services/chat-surface/runtime.js';

/** @param {TauriTavernHostApi} api */
export function installChatSurfaceApi(api) {
    const registry = getChatSurfaceParticipantRegistry();
    api.chatSurface = Object.freeze({
        protocolVersion: CHAT_SURFACE_PROTOCOL_VERSION,
        // Protocol v1 renderers use this to decide whether they must take ownership.
        isManagedOwnershipRequired: () => false,
        registerParticipant: registry.register,
        registerContentProcessor: /** @param {any} definition */ definition => getChatSurfaceContentPreparation().register(definition),
    });
}
