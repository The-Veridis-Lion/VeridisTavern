// @ts-check

import { eventSource, event_types } from '../../../../scripts/events.js';
import { getTauriTavernSettings } from '../../../../tauri-bridge.js';
import { installChatEmbeddedRuntimeAdapters } from '../../adapters/embedded-runtime/chat-embedded-runtime-adapter.js';
import { createEmbeddedRuntimeService } from './embedded-runtime-service.js';
import { setEmbeddedRuntimeBootstrapProfileName } from './embedded-runtime-profile-state.js';

export function installEmbeddedRuntime() {
    const ready = getTauriTavernSettings().then((settings) => {
        const profileName = setEmbeddedRuntimeBootstrapProfileName(settings.embedded_runtime_profile);
        const service = createEmbeddedRuntimeService({ profileName });

        eventSource.on(event_types.APP_READY, () => {
            installChatEmbeddedRuntimeAdapters({ manager: service.manager });
        });

        return service;
    });

    return { ready };
}
