import { callGenericPopup, POPUP_RESULT, POPUP_TYPE } from '../../../popup.js';
import { getCurrentLocale, t, translate } from '../../../i18n.js';
import { invoke, listen } from '../../../../tauri-bridge.js';
import { getHostAbi } from '../../../tauritavern/layout-kit.js';
import { isCommandCancelled } from '../../../util/command-error-utils.js';
import {
    LAN_SYNC_DEVICES_CHANGED_EVENT,
    SYNC_AUTOMATION_CHANGED_EVENT,
    SYNC_AUTOMATION_STATUS_CHANGED_EVENT,
    TT_SYNC_SERVERS_CHANGED_EVENT,
} from './constants.js';
import { runTaskOrPopup, showErrorPopup } from './popup-utils.js';
import { formatBytes } from './formatters.js';
import { callTauriTavernPanelPopup, createTauriTavernPanelPopup } from '../panel-popup.js';
import { showSyncReportResult } from './sync-listeners.js';
import { addRemoteServer, connectLanAddress, renameLocalDevice } from './sync-device-dialogs.js';
import * as continuity from './continuity.js';
import {
    clearSyncTargetAlias,
    getSyncDatasetSelection,
    getSyncTargetAlias,
    setSyncDatasetSelection,
    setSyncTargetAlias,
} from './sync-state.js';

const SYNC_STYLE_ID = 'tauritavern-sync-style';

function ensureSyncStyle() {
    if (document.getElementById(SYNC_STYLE_ID)) {
        return;
    }

    const link = document.createElement('link');
    link.id = SYNC_STYLE_ID;
    link.rel = 'stylesheet';
    link.href = new URL('./sync-app.css', import.meta.url).href;
    document.head.appendChild(link);
}

async function importSyncBundle() {
    return import(new URL('../dist/sync.bundle.js', import.meta.url).href);
}

function createPopupColumn() {
    const root = document.createElement('div');
    root.className = 'flex-container flexFlowColumn';
    root.style.gap = '10px';
    return root;
}

async function showOverwritePolicyHelp() {
    const content = createPopupColumn();
    const title = document.createElement('b');
    title.textContent = translate('When files conflict');
    content.appendChild(title);

    for (const [labelKey, descriptionKey] of [
        ['Initiator wins (default)', "The initiator's copy replaces the other side."],
        ['Newer copy wins', 'Modification time decides which copy wins. Keep device clocks synchronized; Mirror can still delete destination-only files.'],
    ]) {
        const item = document.createElement('div');
        item.className = 'flex-container flexFlowColumn';
        item.style.gap = '2px';

        const label = document.createElement('b');
        label.textContent = translate(labelKey);
        const description = document.createElement('div');
        description.textContent = translate(descriptionKey);
        item.append(label, description);
        content.appendChild(item);
    }

    await callGenericPopup(content, POPUP_TYPE.TEXT, '', {
        okButton: translate('Close'),
        allowVerticalScrolling: true,
        wide: false,
        large: false,
    });
}

function buildMirrorWarningContent(titleText, detailText) {
    const content = createPopupColumn();

    const header = document.createElement('div');
    header.className = 'flex-container alignItemsBaseline';
    header.style.gap = '8px';

    const icon = document.createElement('i');
    icon.className = 'fa-solid fa-triangle-exclamation';
    icon.style.color = 'var(--fullred)';
    header.appendChild(icon);

    const title = document.createElement('b');
    title.textContent = translate(titleText);
    header.appendChild(title);

    content.appendChild(header);

    const details = document.createElement('div');
    details.style.opacity = '0.95';
    details.style.whiteSpace = 'pre-wrap';
    details.textContent = translate(detailText);
    content.appendChild(details);

    return content;
}

function normalizeStatus(status) {
    const overwritePolicy = status?.overwrite_policy;
    if (overwritePolicy !== 'exact' && overwritePolicy !== 'prefer-newer') {
        throw new Error(`lan_sync_get_status returned invalid overwrite_policy: ${String(overwritePolicy)}`);
    }

    return {
        running: Boolean(status?.running),
        deviceName: String(status?.device_name || 'VeridisTavern'),
        address: String(status?.address || ''),
        availableAddresses: Array.isArray(status?.available_addresses)
            ? status.available_addresses
            : [],
        syncMode: status?.sync_mode ?? 'Incremental',
        syncModeOverridden: Boolean(status?.sync_mode_overridden),
        overwritePolicy,
    };
}

function normalizeDatasetCatalog(catalog) {
    const supportedDatasetIds = ensureArray(
        catalog?.supported_dataset_ids,
        'sync_get_dataset_catalog.supported_dataset_ids',
    ).map(String);
    const defaultDatasetIds = ensureArray(
        catalog?.default_dataset_ids,
        'sync_get_dataset_catalog.default_dataset_ids',
    ).map(String);

    return {
        policyVersion: Number(catalog?.policy_version),
        supportedDatasetIds,
        defaultDatasetIds,
        nativeDatasetIds: Array.isArray(catalog?.native_dataset_ids) ? catalog.native_dataset_ids.map(String) : undefined,
    };
}

function normalizeLanDevice(device) {
    const id = String(device.device_id || '');
    const name = String(device.device_name || id);

    return {
        type: 'lan',
        id,
        name,
        alias: getSyncTargetAlias('lan', id),
        platform: String(device.platform || ''),
        lastKnownAddress: device.last_known_address || '',
        lastSyncMs: device.last_sync_ms ?? null,
    };
}

function normalizeNearbyDevices(devices) {
    return ensureArray(devices, 'lan_sync_discover_devices').map(device => ({
        id: String(device.device_id),
        name: String(device.device_name || device.device_id),
        platform: String(device.platform || ''),
        baseUrls: ensureArray(device.base_urls, 'LAN discovery base_urls').map(String),
    }));
}

function normalizeTtSyncServer(server) {
    const id = String(server.server_device_id || '');
    const name = String(server.server_device_name || id);

    return {
        type: 'tt',
        id,
        name,
        alias: getSyncTargetAlias('tt', id),
        baseUrl: String(server.base_url || ''),
        permissions: server.permissions || {},
        lastSyncMs: server.last_sync_ms ?? null,
    };
}

function normalizeAutomationTarget(target) {
    if (target?.type === 'tt' && target.server_device_id) {
        return {
            type: 'tt',
            id: String(target.server_device_id || ''),
        };
    }
    return null;
}

function serializeAutomationTarget(target) {
    if (!target) {
        return null;
    }
    if (target.type === 'tt') {
        return {
            type: 'tt',
            server_device_id: target.id,
        };
    }
    throw new Error(`Unsupported auto sync target type: ${target.type}`);
}

function normalizeAutomationConfig(config) {
    const target = normalizeAutomationTarget(config?.target);
    return {
        lanServerAutoStart: Boolean(config?.lan_server_auto_start),
        autoSyncEnabled: Boolean(target && config?.auto_sync_enabled),
        intervalMinutes: Number(config?.interval_minutes || 30),
        target,
        syncMode: config?.sync_mode || 'Incremental',
    };
}

function serializeAutomationConfig(config, syncSelection) {
    return {
        lan_server_auto_start: Boolean(config?.lanServerAutoStart),
        auto_sync_enabled: Boolean(config?.autoSyncEnabled),
        interval_minutes: Number(config?.intervalMinutes || 30),
        target: serializeAutomationTarget(config?.target),
        sync_mode: config?.syncMode || 'Incremental',
        selection: syncSelection,
    };
}

function normalizeAutomationStatus(status) {
    return {
        running: Boolean(status?.running),
        nextRunAtMs: status?.next_run_at_ms ?? null,
        lastAttemptAtMs: status?.last_attempt_at_ms ?? null,
        lastSuccessAtMs: status?.last_success_at_ms ?? null,
        lastRequestAcceptedAtMs: status?.last_request_accepted_at_ms ?? null,
        lastErrorAtMs: status?.last_error_at_ms ?? null,
        lastError: status?.last_error || '',
    };
}

function ensureArray(value, commandName) {
    if (!Array.isArray(value)) {
        throw new Error(`${commandName} returned non-array`);
    }
    return value;
}

function createSyncClient() {
    return {
        async loadState() {
            const [
                rawStatus,
                rawDevices,
                rawServers,
                rawCatalog,
                rawAutomationConfig,
                rawAutomationStatus,
            ] = await Promise.all([
                invoke('lan_sync_get_status'),
                invoke('lan_sync_list_devices'),
                invoke('tt_sync_list_servers'),
                invoke('sync_get_dataset_catalog'),
                invoke('sync_automation_get_config'),
                invoke('sync_automation_get_status'),
            ]);
            const status = normalizeStatus(rawStatus);
            const datasetCatalog = normalizeDatasetCatalog(rawCatalog);
            const syncSelection = getSyncDatasetSelection(datasetCatalog);

            return {
                status,
                datasetCatalog,
                syncSelection,
                automationConfig: normalizeAutomationConfig(rawAutomationConfig),
                automationStatus: normalizeAutomationStatus(rawAutomationStatus),
                devices: ensureArray(rawDevices, 'lan_sync_list_devices').map(normalizeLanDevice),
                servers: ensureArray(rawServers, 'tt_sync_list_servers').map(normalizeTtSyncServer),
            };
        },
        startLanServer: () => invoke('lan_sync_start_server'),
        stopLanServer: () => invoke('lan_sync_stop_server'),
        createPairingCode: async () => {
            const value = await getHostAbi().invoke.safeInvoke('lan_sync_create_pairing_code');
            if (typeof value?.code !== 'string' || !/^[0-9]{6}$/.test(value.code)
                || !Number.isSafeInteger(value.expiresAtMs) || value.expiresAtMs <= Date.now()) {
                throw new Error(translate('Could not create a verification code. Try again.'));
            }
            return { code: value.code, expiresAtMs: value.expiresAtMs };
        },
        discoverLanDevices: () => invoke('lan_sync_discover_devices').then(normalizeNearbyDevices),
        async subscribeLanDevices(handler) {
            return listen('lan_sync:devices_changed', event => handler(normalizeNearbyDevices(event.payload)));
        },
        pairLanDevice: (deviceId, verificationCode) => getHostAbi().invoke.safeInvoke('lan_sync_pair_device', {
            deviceId, verificationCode, locale: getCurrentLocale(),
        }),
        connectLanAddress: (address) => invoke('lan_sync_connect_address', { address, locale: getCurrentLocale() }),
        setDeviceName: (name) => invoke('lan_sync_set_device_name', { name }),
        removeLanDevice: async (deviceId) => {
            const result = await callGenericPopup(translate('Unpair this device? Your local chats and character cards will stay here.'), POPUP_TYPE.CONFIRM, '', {
                okButton: translate('Unpair'),
                cancelButton: translate('Cancel'),
                defaultResult: POPUP_RESULT.NEGATIVE,
            });
            if (result !== POPUP_RESULT.AFFIRMATIVE) return;
            await invoke('lan_sync_remove_device', { deviceId });
            window.dispatchEvent(new Event(LAN_SYNC_DEVICES_CHANGED_EVENT));
        },
        pullLanDevice: (deviceId, options) => invoke('lan_sync_sync_from_device', { deviceId, options }),
        pushLanDevice: (deviceId, options) => invoke('lan_sync_push_to_device', { deviceId, options }),
        setLanSyncMode: (mode, persist) => invoke('lan_sync_set_sync_mode', { mode, persist }),
        clearLanSyncModeOverride: () => invoke('lan_sync_clear_sync_mode_override'),
        setOverwritePolicy: (overwritePolicy) => invoke('lan_sync_set_overwrite_policy', { overwritePolicy }),
        pairTtSync: (pairUri) => invoke('tt_sync_pair', { pairUri, locale: getCurrentLocale() }),
        removeTtSyncServer: (serverDeviceId) => invoke('tt_sync_remove_server', { serverDeviceId }),
        pullTtSyncServer: (serverDeviceId, mode, options) => invoke('tt_sync_pull', { serverDeviceId, mode, options }),
        pushTtSyncServer: (serverDeviceId, mode, options) => invoke('tt_sync_push', { serverDeviceId, mode, options }),
        updateAutomationConfig: (config, syncSelection) => invoke('sync_automation_update_config', {
            config: serializeAutomationConfig(config, syncSelection),
        }).then(normalizeAutomationConfig),
        getAutomationStatus: () => invoke('sync_automation_get_status').then(normalizeAutomationStatus),
    };
}

async function changeSyncMode(client, status) {
    const effective = status?.syncMode ?? 'Incremental';
    const overridden = Boolean(status?.syncModeOverridden);

    if (effective === 'Mirror') {
        if (overridden) {
            await client.clearLanSyncModeOverride();
            return true;
        }

        const content = buildMirrorWarningContent(
            'Switch to incremental mode?',
            'Incremental mode will not delete files on the target device during sync.',
        );

        const result = await callGenericPopup(content, POPUP_TYPE.CONFIRM, '', {
            okButton: translate('Switch'),
            cancelButton: translate('Cancel'),
            allowVerticalScrolling: true,
            wide: false,
            large: false,
            defaultResult: POPUP_RESULT.NEGATIVE,
        });

        if (result !== POPUP_RESULT.AFFIRMATIVE) {
            return false;
        }

        await client.setLanSyncMode('Incremental', true);
        return true;
    }

    const content = buildMirrorWarningContent(
        'Mirror mode can delete files',
        'Mirror mode will delete files on the target device that do not exist on the source device. This is risky and may cause data loss.',
    );

    const result = await callGenericPopup(content, POPUP_TYPE.CONFIRM, '', {
        okButton: translate('Switch'),
        cancelButton: translate('Cancel'),
        customButtons: [
            {
                text: translate('Always Mirror'),
                result: POPUP_RESULT.CUSTOM1,
                classes: ['red_button'],
            },
        ],
        allowVerticalScrolling: true,
        wide: false,
        large: false,
        defaultResult: POPUP_RESULT.NEGATIVE,
    });

    if (result === POPUP_RESULT.AFFIRMATIVE) {
        await client.setLanSyncMode('Mirror', false);
        return true;
    }

    if (result !== POPUP_RESULT.CUSTOM1) {
        return false;
    }

    const confirmContent = buildMirrorWarningContent(
        'Always mirror mode?',
        'This will set LAN Sync to mirror mode by default. All future syncs may delete files on the target device.\n\nContinue?',
    );

    const confirmResult = await callGenericPopup(confirmContent, POPUP_TYPE.CONFIRM, '', {
        okButton: translate('Confirm'),
        cancelButton: translate('Cancel'),
        allowVerticalScrolling: true,
        wide: false,
        large: false,
        defaultResult: POPUP_RESULT.NEGATIVE,
    });

    if (confirmResult !== POPUP_RESULT.AFFIRMATIVE) {
        return false;
    }

    await client.setLanSyncMode('Mirror', true);
    return true;
}

async function confirmMirrorDownload(target, options) {
    const endpoint = target.type === 'lan'
        ? { type: 'lan_peer', device_id: target.id }
        : { type: 'remote_server', server_device_id: target.id };
    const preview = await invoke('sync_preview_mirror_download', { endpoint, options });
    const content = buildMirrorWarningContent(
        'Mirror download preview',
        'The plan is recalculated when the download starts. Changes on either device can affect the result.',
    );
    const source = document.createElement('b');
    source.textContent = target.alias || target.name;
    const transfer = document.createElement('div');
    transfer.textContent = t`Download ${preview.transferFiles} files (${formatBytes(preview.transferBytes)}).`;
    const removal = document.createElement('div');
    removal.textContent = t`Remove ${preview.deleteFiles} local files (${formatBytes(preview.deleteBytes)}).`;
    content.append(source, transfer, removal);

    if (preview.localOnlyChats.length) {
        const title = document.createElement('b');
        title.textContent = translate('Chats only on this device marked for removal');
        const list = document.createElement('ul');
        list.style.overflowWrap = 'anywhere';
        const displayedChats = preview.localOnlyChats.slice(0, 20);
        for (const name of displayedChats) {
            const item = document.createElement('li');
            item.textContent = name;
            list.appendChild(item);
        }
        const remaining = preview.localOnlyChats.length - displayedChats.length;
        if (remaining > 0) {
            const item = document.createElement('li');
            item.textContent = t`And ${remaining} more chats.`;
            list.appendChild(item);
        }
        content.append(title, list);
    }

    const result = await callGenericPopup(content, POPUP_TYPE.CONFIRM, '', {
        okButton: translate(preview.deleteFiles ? 'Download and remove local files' : 'Download'),
        cancelButton: translate('Cancel'),
        allowVerticalScrolling: true,
        defaultResult: POPUP_RESULT.NEGATIVE,
    });
    return result === POPUP_RESULT.AFFIRMATIVE;
}

async function editSyncScope(catalog, selection, { continuity = false, openBackups } = {}) {
    const content = document.createElement('div');
    const bundle = await importSyncBundle();
    let jumpToBackups = false;
    const popup = createTauriTavernPanelPopup(content, POPUP_TYPE.CONFIRM, '', {
        label: translate('Choose sync content'),
        okButton: translate('Save'),
        cancelButton: translate('Cancel'),
        allowVerticalScrolling: true,
        wide: true,
        large: true,
        defaultResult: POPUP_RESULT.NEGATIVE,
    });
    const appHandle = bundle.mountTauriTavernSyncScopeApp(content, {
        catalog,
        selection,
        continuity,
        openBackups: openBackups && (() => {
            jumpToBackups = true;
            void popup.complete(POPUP_RESULT.NEGATIVE);
        }),
        tr: translate,
    });

    try {
        const result = await popup.show();
        if (jumpToBackups) openBackups();
        if (result !== POPUP_RESULT.AFFIRMATIVE) {
            return null;
        }

        const next = appHandle.getSelection();
        return continuity ? next : setSyncDatasetSelection(next, catalog);
    } finally {
        appHandle.unmount();
    }
}

function createSyncActions(client) {
    return {
        connectLanAddress: () => connectLanAddress(client),
        renameLocalDevice: (name) => renameLocalDevice(client, name),
        addRemoteServer: () => addRemoteServer(client),
        reportError: (error) => isCommandCancelled(error) ? undefined : showErrorPopup(error),
        changeSyncMode: (status) => changeSyncMode(client, status),
        confirmMirrorDownload,
        editSyncScope: ({ catalog, selection }) => editSyncScope(catalog, selection),
        editContinuityScope: ({ catalog, selection, openBackups }) => editSyncScope(catalog, selection, { continuity: true, openBackups }),
        showOverwritePolicyHelp: () => runTaskOrPopup(showOverwritePolicyHelp),
        renameTarget: async ({ type, id, fallbackName }) => {
            const existing = getSyncTargetAlias(type, id);
            const result = await callGenericPopup(
                translate('Rename paired device (local only). Leave empty to reset.'),
                POPUP_TYPE.INPUT,
                existing || fallbackName,
                {
                    okButton: translate('Save'),
                    cancelButton: translate('Cancel'),
                    rows: 1,
                    allowVerticalScrolling: true,
                    wide: false,
                    large: false,
                },
            );

            if (typeof result !== 'string') {
                return false;
            }

            const trimmed = result.trim();
            if (!trimmed) {
                clearSyncTargetAlias(type, id);
            } else {
                setSyncTargetAlias(type, id, trimmed);
            }
            return true;
        },
        notifyLanPushRequested: () => {
            toastr.success(translate('Upload request sent.'));
        },
        showSyncReportResult,
    };
}

export async function openSyncPopup({ openBackupArchive = false } = {}) {
    ensureSyncStyle();

    const bundle = await importSyncBundle();
    const client = createSyncClient();
    const mount = document.createElement('div');
    const appHandle = bundle.mountTauriTavernSyncApp(mount, {
        client,
        continuity,
        actions: createSyncActions(client),
        tr: translate,
        openBackupArchive,
    });

    const refresh = () => {
        void appHandle.refresh();
    };
    const refreshAutomationStatus = () => {
        void appHandle.refreshAutomationStatus();
    };

    window.addEventListener(LAN_SYNC_DEVICES_CHANGED_EVENT, refresh);
    window.addEventListener(TT_SYNC_SERVERS_CHANGED_EVENT, refresh);
    window.addEventListener(SYNC_AUTOMATION_CHANGED_EVENT, refresh);
    window.addEventListener(SYNC_AUTOMATION_STATUS_CHANGED_EVENT, refreshAutomationStatus);

    try {
        await callTauriTavernPanelPopup(mount, POPUP_TYPE.TEXT, '', {
            label: translate('Cross-device continuity'),
            okButton: translate('Close'),
            allowVerticalScrolling: true,
            wide: false,
            large: false,
        });
    } finally {
        window.removeEventListener(LAN_SYNC_DEVICES_CHANGED_EVENT, refresh);
        window.removeEventListener(TT_SYNC_SERVERS_CHANGED_EVENT, refresh);
        window.removeEventListener(SYNC_AUTOMATION_CHANGED_EVENT, refresh);
        window.removeEventListener(SYNC_AUTOMATION_STATUS_CHANGED_EVENT, refreshAutomationStatus);
        appHandle.unmount();
    }
}
