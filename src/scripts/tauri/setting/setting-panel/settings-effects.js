// @ts-check

import { DYNAMIC_THEME_CHANGED_EVENT } from '../../../../tauri/main/services/dynamic-theme/constants.js';

/**
 * @param {ReturnType<import('./settings-patch.js').buildTauriTavernSettingsUpdate>} update
 * @param {Record<string, any>} updatedSettings
 */
export function applyTauriTavernSettingsUpdateEffects(update, updatedSettings) {
    if (Object.hasOwn(update.patch, 'dynamic_theme')) {
        window.dispatchEvent(new CustomEvent(DYNAMIC_THEME_CHANGED_EVENT, {
            detail: updatedSettings.dynamic_theme,
        }));
    }

    if (Object.hasOwn(update.patch, 'avatar_persona_original_images_enabled')) {
        window.location.reload();
    }
}
