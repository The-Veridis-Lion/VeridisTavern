/**
 * Boundary contract for the sync-app feature.
 *
 * This module is the single home for the narrow types shared by the Sync
 * mounts, the runtime validation of the JavaScript host boundary, and the
 * small pure encodings both the view and the controller rely on. It contains
 * no state, no React and no host access.
 */

export type SyncTranslate = (key: string) => string;

// ── Dataset scope (shared with SyncScopeApp) ───────────────────────────────

export type SyncDatasetSelection = {
    policy_version: number;
    dataset_ids: string[];
};

export type SyncScopeDatasetCatalog = {
    policyVersion: number;
    supportedDatasetIds: string[];
    defaultDatasetIds: string[];
    nativeDatasetIds?: string[];
};

// ── Host-normalized DTOs (see setting-panel/sync-popup.js) ─────────────────

export type SyncOverwritePolicy = 'exact' | 'prefer-newer';

export type SyncStatus = {
    deviceName: string;
    running: boolean;
    address: string;
    availableAddresses: string[];
    syncMode: string;
    syncModeOverridden: boolean;
    overwritePolicy: SyncOverwritePolicy;
};

export type SyncLanDevice = {
    type: 'lan';
    id: string;
    name: string;
    alias: string;
    platform: string;
    lastKnownAddress: string;
    lastSyncMs: number | null;
};

export type SyncNearbyDevice = {
    id: string;
    name: string;
    platform: string;
    baseUrls: string[];
};

export type SyncTtSyncServer = {
    type: 'tt';
    id: string;
    name: string;
    alias: string;
    baseUrl: string;
    permissions: {
        write?: boolean;
        mirror_delete?: boolean;
    };
    lastSyncMs: number | null;
};

export type SyncTarget = SyncLanDevice | SyncTtSyncServer;

export type SyncPairingCode = {
    code: string;
    expiresAtMs: number;
};

export type SyncAutomationTarget = {
    type: 'tt';
    id: string;
};

export type SyncAutomationConfig = {
    lanServerAutoStart: boolean;
    autoSyncEnabled: boolean;
    intervalMinutes: number;
    target: SyncAutomationTarget | null;
    syncMode: string;
};

export type SyncAutomationStatus = {
    running: boolean;
    nextRunAtMs: number | null;
    lastAttemptAtMs: number | null;
    lastSuccessAtMs: number | null;
    lastRequestAcceptedAtMs: number | null;
    lastErrorAtMs: number | null;
    lastError: string;
};

export type SyncLoadedState = {
    status: SyncStatus;
    datasetCatalog: SyncScopeDatasetCatalog;
    syncSelection: SyncDatasetSelection;
    automationConfig: SyncAutomationConfig;
    automationStatus: SyncAutomationStatus;
    devices: SyncLanDevice[];
    servers: SyncTtSyncServer[];
};

export type SyncOperationOptions = {
    selection: SyncDatasetSelection;
    overwrite_policy: string;
    require_bundle_zstd: true;
};

/** The panel only inspects the result status; the full shape is the listener's. */
export type SyncJobReport = {
    result?: {
        status?: string | null;
    } | null;
} | null;

// ── Host ports ─────────────────────────────────────────────────────────────

export type ContinuitySelection = {
    deviceIds: string[];
    chats: boolean;
    characters: boolean;
    worlds: boolean;
    datasetIds: string[];
};

export type ContinuityStatus = ContinuitySelection & {
    enabled: boolean;
    state: 'off' | 'idle' | 'syncing' | 'waiting' | 'offline' | 'error' | 'partial' | 'synced';
    waitReason?: string;
    lastSyncMs: number | null;
    reopenRequired?: boolean;
};

export type WebDevice = { id: string; name: string; secure: boolean; connected: boolean };

export type ArchiveReport = {
    allowed: boolean;
    transferred: number;
    reused: number;
    retained: number;
    conflicts: number;
    freedBytes: number;
    issue: 'denied' | 'unsupported' | 'source' | 'interrupted' | null;
};

export type ContinuityClient = {
    archiveRole?: () => 'send' | 'receive' | null;
    backupArchive?: (deviceId: string, action: 'status' | 'allow' | 'revoke' | 'copy' | 'transfer') => Promise<ArchiveReport>;
    listWebDevices?: () => Promise<WebDevice[]>;
    forgetWebDevice?: (id: string) => Promise<void>;
    getContinuityStatus: () => Promise<ContinuityStatus>;
    setContinuityEnabled: (enabled: boolean) => Promise<ContinuityStatus>;
    setContinuitySelection: (selection: ContinuitySelection) => Promise<ContinuityStatus>;
    syncContinuityNow: (deviceId?: string) => Promise<ContinuityStatus>;
    subscribeContinuity: (notify: () => void) => () => void;
};

export type SyncClient = {
    loadState: () => Promise<SyncLoadedState>;
    startLanServer: () => Promise<unknown>;
    stopLanServer: () => Promise<unknown>;
    createPairingCode: () => Promise<SyncPairingCode>;
    discoverLanDevices: () => Promise<SyncNearbyDevice[]>;
    subscribeLanDevices: (handler: (devices: SyncNearbyDevice[]) => void) => Promise<() => void>;
    pairLanDevice: (deviceId: string, verificationCode: string) => Promise<unknown>;
    removeLanDevice: (deviceId: string) => Promise<unknown>;
    pullLanDevice: (deviceId: string, options: SyncOperationOptions) => Promise<SyncJobReport>;
    pushLanDevice: (deviceId: string, options: SyncOperationOptions) => Promise<SyncJobReport>;
    setOverwritePolicy: (overwritePolicy: string) => Promise<unknown>;
    removeTtSyncServer: (serverDeviceId: string) => Promise<unknown>;
    pullTtSyncServer: (serverDeviceId: string, mode: string, options: SyncOperationOptions) => Promise<SyncJobReport>;
    pushTtSyncServer: (serverDeviceId: string, mode: string, options: SyncOperationOptions) => Promise<SyncJobReport>;
    updateAutomationConfig: (
        config: SyncAutomationConfig,
        selection: SyncDatasetSelection | null,
    ) => Promise<SyncAutomationConfig>;
    getAutomationStatus: () => Promise<SyncAutomationStatus>;
};

export type SyncActions = {
    connectLanAddress: () => Promise<boolean>;
    renameLocalDevice: (name: string) => Promise<boolean>;
    addRemoteServer: () => Promise<boolean>;
    changeSyncMode: (status: SyncStatus | null) => Promise<boolean>;
    confirmMirrorDownload: (target: SyncTarget, options: SyncOperationOptions) => Promise<boolean>;
    editSyncScope: (current: {
        catalog: SyncScopeDatasetCatalog | null;
        selection: SyncDatasetSelection | null;
    }) => Promise<SyncDatasetSelection | null>;
    editContinuityScope?: (current: {
        catalog: SyncScopeDatasetCatalog;
        selection: SyncDatasetSelection;
        openBackups?: (() => void) | undefined;
    }) => Promise<SyncDatasetSelection | null>;
    showOverwritePolicyHelp: () => Promise<unknown>;
    renameTarget: (target: { type: string; id: string; fallbackName: string }) => Promise<boolean>;
    notifyLanPushRequested: () => void;
    reportError: (error: unknown) => unknown;
    showSyncReportResult: (report: SyncJobReport) => Promise<void>;
};

export type SyncMainOptions = {
    client: SyncClient;
    continuity: ContinuityClient;
    actions: SyncActions;
    tr: SyncTranslate;
    openBackupArchive?: boolean;
};

export type SyncMainHandle = {
    refresh: () => Promise<void>;
    refreshAutomationStatus: () => Promise<void>;
    unmount: () => void;
};

// ── Boundary validation ────────────────────────────────────────────────────

const REQUIRED_CLIENT_METHODS = [
    'loadState',
    'startLanServer',
    'stopLanServer',
    'createPairingCode',
    'discoverLanDevices',
    'subscribeLanDevices',
    'pairLanDevice',
    'removeLanDevice',
    'pullLanDevice',
    'pushLanDevice',
    'setOverwritePolicy',
    'removeTtSyncServer',
    'pullTtSyncServer',
    'pushTtSyncServer',
    'updateAutomationConfig',
    'getAutomationStatus',
] as const;

const REQUIRED_ACTIONS = [
    'addRemoteServer',
    'changeSyncMode',
    'confirmMirrorDownload',
    'editSyncScope',
    'showOverwritePolicyHelp',
    'renameTarget',
    'connectLanAddress',
    'renameLocalDevice',
    'notifyLanPushRequested',
    'reportError',
    'showSyncReportResult',
] as const;

function requireMethods(source: unknown, names: readonly string[], label: string): void {
    const methods = plainObject(source) ? source : {};
    for (const name of names) {
        if (typeof methods[name] !== 'function') {
            throw new Error(`TauriTavern Sync ${label} is unavailable: ${name}`);
        }
    }
}

export function validateContinuityClient(client: unknown): asserts client is ContinuityClient {
    requireMethods(client, ['getContinuityStatus', 'setContinuityEnabled', 'setContinuitySelection', 'syncContinuityNow', 'subscribeContinuity'], 'continuity method');
}

/** Validates the parts of the JS host boundary that TypeScript cannot see. */
export function validateSyncMainBoundary(
    options: unknown,
): asserts options is SyncMainOptions {
    if (!plainObject(options) || typeof options.tr !== 'function') {
        throw new Error('TauriTavern Sync translator is required');
    }
    requireMethods(options.client, REQUIRED_CLIENT_METHODS, 'client method');
    requireMethods(options.actions, REQUIRED_ACTIONS, 'action');
    validateContinuityClient(options.continuity);
}

function plainObject(value: unknown): value is Record<string, unknown> {
    return Boolean(value) && typeof value === 'object' && !Array.isArray(value);
}

// ── Automation target encoding ("<type>:<id>" in the target select) ────────

export function automationTargetValue(target: SyncAutomationTarget | null | undefined): string {
    if (!target?.type || !target?.id) {
        return '';
    }
    return `${target.type}:${target.id}`;
}

export function parseAutomationTargetValue(value: string): SyncAutomationTarget | null {
    const raw = String(value || '').trim();
    if (!raw) {
        return null;
    }

    if (!raw.startsWith('tt:') || raw.length === 3) {
        throw new Error(`Invalid auto sync target: ${raw}`);
    }

    return { type: 'tt', id: raw.slice(3) };
}
