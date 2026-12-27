import { invoke } from '../../../tauri-bridge.js';
import { translate } from '../../i18n.js';
import { isCommandCancelled } from '../../util/command-error-utils.js';
import { hostPlatform } from '../../util/host-identity.js';
import { toUserFacingErrorText } from '../../util/user-facing-error.js';

// The settings action only exists on the native desktop hosts that installed it.
export let openLanWeb;

export async function initLanWeb() {
    const platform = hostPlatform();
    if (openLanWeb || (platform !== 'windows' && platform !== 'macos')) return;

    const { readLanStatus, approvePhone, releasePhone, stopLanWeb } = await import('../../../tauri/lan-web/broker.js');
    const actions = {
        read: readLanStatus,
        pick: kind => invoke('lan_web_pick_file', { kind }),
        prepare: address => invoke('lan_web_prepare_certificate', { address }),
        lookup: address => invoke('lan_web_lookup_certificate', { address }),
        exportRoot: address => invoke('lan_web_export_certificate', { address }),
        start: config => invoke('lan_web_start', { config }),
        approve: approvePhone,
        reject: (ip, code) => invoke('lan_web_decide', { ip, code, approve: false }),
        revoke: releasePhone,
        stop: stopLanWeb,
        errorText: error => error === 'Cancelled' || isCommandCancelled(error) ? '' : toUserFacingErrorText(error),
    };

    // Keep the React bundle out of the startup path on desktops with access off.
    let panel;
    async function mount(status) {
        const [{ mountLanWeb }, { getTopmostModalLayer }] = await Promise.all([
            import(new URL('./dist/settings.bundle.js', import.meta.url).href),
            import('../../popup.js'),
        ]);
        const style = document.createElement('link');
        style.rel = 'stylesheet';
        style.href = new URL('./setting-panel/lan-web.css', import.meta.url).href;
        document.head.appendChild(style);
        const root = document.createElement('div');
        document.body.appendChild(root);
        return mountLanWeb(root, { initial: status, actions, tr: translate, getTopmostModalLayer });
    }

    openLanWeb = async () => {
        panel ??= readLanStatus().then(mount);
        try {
            (await panel).open();
        } catch (error) {
            panel = undefined;
            throw error;
        }
    };
    const status = await invoke('lan_web_resume');
    if (!panel && (status.running || status.busy || status.error)) {
        panel = mount(status);
        await panel;
    }
}
