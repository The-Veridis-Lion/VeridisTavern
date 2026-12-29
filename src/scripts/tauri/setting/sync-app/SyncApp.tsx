import { StrictMode, useEffect, useState, useSyncExternalStore } from 'react';
import { createRoot } from 'react-dom/client';

import {
    automationTargetValue,
    validateSyncMainBoundary,
    type ContinuityClient,
    type SyncActions,
    type WebDevice,
    type SyncMainHandle,
    type SyncTranslate,
} from './SyncContract';
import { SyncButton, SyncDeviceCard, SyncOverview, SyncSwitch, SyncTabs, type SyncTab } from './SyncComponents';
import { CONTINUITY_STATUS_TEXT, ContinuityCard, useContinuity } from './Continuity';
import { continuityScopeCatalog, continuityScopeIds, continuityScopePatch } from './ContinuityScope';
import { BackupArchive } from './BackupArchive';
import { createSyncController, type SyncController } from './SyncController';
import { deviceCardList } from './SyncDevices';
import { syncDatasetLabel } from './SyncScopeApp';
import {
    automationStatusText,
    automationTargetOptions,
    formatAutomationInterval,
    scopeSummaryText,
} from './SyncText';

const AUTO_SYNC_INTERVAL_OPTIONS = [5, 15, 30, 60, 180, 360, 720, 1440];

type SyncMainViewProps = {
    controller: SyncController;
    continuity: ContinuityClient;
    actions: SyncActions;
    tr: SyncTranslate;
    openBackupArchive: boolean;
};

function SyncMainView({ controller, continuity, actions, tr, openBackupArchive }: SyncMainViewProps) {
    const state = useSyncExternalStore(controller.subscribe, controller.getSnapshot);
    const continuityModel = useContinuity(continuity);
    const { status } = state;
    const config = { ...state.automationConfig, ...state.automationDraft };

    const running = Boolean(status?.running);
    const isBusy = state.loading || state.busy !== '' || continuityModel.busy;

    const [tab, setTab] = useState<SyncTab>('continuity');
    const [archiveRequest, setArchiveRequest] = useState(openBackupArchive ? 1 : 0);
    const [browsers, setBrowsers] = useState<WebDevice[]>([]);
    const [browserError, setBrowserError] = useState(false);
    useEffect(() => {
        if (tab !== 'continuity' || !continuity.listWebDevices) return;
        let live = true;
        void continuity.listWebDevices().then(devices => {
            if (live) { setBrowsers(devices); setBrowserError(false); }
        }, () => { if (live) setBrowserError(true); });
        return () => { live = false; };
    }, [continuity, tab, state.devices, state.discovering]);
    async function forgetBrowser(device: WebDevice) {
        if (!continuity.forgetWebDevice) return;
        try {
            await continuity.forgetWebDevice(device.id);
            setBrowsers(items => items.filter(item => item.id !== device.id));
            setBrowserError(false);
        } catch { setBrowserError(true); }
    }
    const cards = deviceCardList(state).filter(card => {
        if (card.kind === 'nearby') return tab === 'continuity';
        return tab === 'remote' ? card.target.type === 'tt' : card.target.type === 'lan';
    });
    const selection = continuityModel.status;
    const selectedPeers = state.devices.filter(device => selection?.deviceIds.includes(device.id)).map(device => device.id);
    const nativeCatalog = state.datasetCatalog && continuityScopeCatalog(state.datasetCatalog);
    const nativeIds = selection ? continuityScopeIds(selection) : [];
    const nativeLabels = nativeIds.map(id => tr(syncDatasetLabel(id, true)));
    const scopeSummary = nativeLabels.slice(0, 4).join(' · ') + (nativeLabels.length > 4 ? ` +${nativeLabels.length - 4}` : '');

    async function editNativeScope() {
        if (!selection || !nativeCatalog || !actions.editContinuityScope) return;
        const next = await actions.editContinuityScope({
            catalog: nativeCatalog,
            selection: { policy_version: nativeCatalog.policyVersion, dataset_ids: nativeIds },
            openBackups: continuity.archiveRole?.() && continuity.backupArchive ? () => {
                setTab('continuity');
                setArchiveRequest(value => value + 1);
            } : undefined,
        });
        if (next) await continuityModel.select(continuityScopePatch(next.dataset_ids));
    }

    const effectiveMode = status?.syncMode ?? 'Incremental';
    const modeLabel = effectiveMode === 'Mirror'
        ? tr(status?.syncModeOverridden ? 'Mirror Mode (session)' : 'Mirror Mode')
        : tr('Incremental Mode');
    const scopeText = scopeSummaryText(state.syncSelection, state.datasetCatalog, tr);
    const statusText = automationStatusText(state.automationStatus, tr);
    const targetOptions = automationTargetOptions(state.servers, config);
    const targetValue = automationTargetValue(config.target);
    const target = targetOptions.find(option => option.value === targetValue);
    const targetLabel = target?.label || tr('Choose target');
    const automationSummary = config.autoSyncEnabled
        ? [
            tr('On'),
            formatAutomationInterval(config.intervalMinutes, tr),
            tr(config.syncMode === 'Mirror' ? 'Mirror Mode' : 'Incremental Mode'),
            targetLabel,
        ].join(' · ')
        : `${tr('Off')} · ${statusText}`;
    const automationSaveDisabled = isBusy
        || !state.automationDraft
        || !state.syncSelection
        || (config.autoSyncEnabled && (!target || target.disabled));
    const { pairingCode } = state;

    return (
        <div className="tt-sync-root">
            <SyncTabs
                active={tab}
                select={setTab}
                tr={tr}
            />
            <div
                key={tab}
                id="tt-sync-panel"
                data-view={tab}
                role="tabpanel"
                aria-labelledby={`tt-sync-tab-${tab}`}
            >
                {tab === 'continuity' && (
                    <ContinuityCard
                        model={continuityModel}
                        disabled={isBusy}
                        tr={tr}
                        paired={status ? state.devices.length > 0 : null}
                        selected={selectedPeers.length > 0}
                        refreshDevices={async () => {
                            await controller.refresh();
                            await controller.refreshNearbyDevices();
                        }}
                    />
                )}

                {tab === 'manual' && (
                    <section className="tt-sync-section">
                        <SyncOverview
                            status={status}
                            disabled={isBusy || continuityModel.failed || !selection || (selection.enabled && running)}
                            tr={tr}
                            onStart={() => void controller.startServer()}
                            onStop={() => void controller.stopServer()}
                        />
                        {running && selection?.enabled && (
                            <small className="tt-sync-muted">{tr('Turn off continuity before stopping LAN sync.')}</small>
                        )}
                        {selection && selection.state !== 'off' && (
                            <div role="status">{tr(selection.waitReason ?? CONTINUITY_STATUS_TEXT[selection.state])}</div>
                        )}
                    </section>
                )}

                {tab !== 'remote' && (
                    <section className="tt-sync-section tt-sync-preferences-card" aria-label={tr('Continuity content')}>
                        <div className="tt-sync-preference-row">
                            <div className="tt-sync-preference-copy">
                                <b>{tr('Sync content')}</b>
                                <span className="tt-sync-muted" title={nativeLabels.join(' · ')}>{scopeSummary || tr('Loading...')}</span>
                            </div>
                            {actions.editContinuityScope && (
                                <SyncButton label={tr('Choose sync content')} icon="fa-list-check"
                                    disabled={isBusy || !selection || continuityModel.failed || !nativeCatalog?.supportedDatasetIds.length}
                                    onClick={() => void editNativeScope().catch(actions.reportError)} />
                            )}
                        </div>
                        {tab === 'manual' && <small className="tt-sync-muted">{tr('Select each other on both devices. LAN sync must be running on the receiving device.')}</small>}
                        {selection?.reopenRequired && <small role="status">{tr('Reopen VeridisTavern to apply the synced settings, presets or extension data.')}</small>}
                    </section>
                )}

                <section className="tt-sync-section">
                    {tab === 'remote' && (
                        <div className="tt-sync-actions">
                            <SyncButton
                                label={tr('Add remote server')}
                                icon="fa-server"
                                disabled={isBusy}
                                onClick={() => void controller.addRemoteServer()}
                            />
                        </div>
                    )}
                    {tab === 'continuity' && (
                        <>
                            {status && (
                                <div className="tt-sync-local">
                                    <span>{tr('This device')}</span>
                                    <b>{status.deviceName}</b>
                                    {running && status.address && <span dir="ltr">{status.address}</span>}
                                </div>
                            )}
                            <div className="tt-sync-section-header">
                                <b>{tr('Devices')} <span className="tt-sync-muted">({cards.length + browsers.length})</span></b>
                                <div className="tt-sync-pair-actions">
                                    <SyncButton
                                        label={tr(pairingCode ? 'Generate a new code' : 'Show code')}
                                        title={tr(pairingCode ? 'Generate a new code' : 'Show my verification code')}
                                        icon="fa-key"
                                        disabled={isBusy || !status}
                                        onClick={() => void controller.showPairingCode()}
                                    />
                                    <SyncButton
                                        label={tr('Manual IP')}
                                        title={tr('Enter IP manually')}
                                        icon="fa-network-wired"
                                        disabled={isBusy}
                                        onClick={() => void controller.connectLanAddress()}
                                    />
                                    <SyncButton
                                        label={tr('Refresh')}
                                        icon="fa-arrows-rotate"
                                        iconOnly
                                        title={tr('Refresh devices')}
                                        disabled={isBusy || state.discovering}
                                        onClick={() => void controller.refreshNearbyDevices()}
                                    />
                                </div>
                            </div>
                            {pairingCode && (
                                <div className="tt-sync-local-code" role="status">
                                    <b dir="ltr">{pairingCode.code}</b>
                                    <small>
                                        {tr('Enter this code on your other device. Valid until')}
                                        {' '}<time dateTime={new Date(pairingCode.expiresAtMs).toISOString()}>
                                            {new Date(pairingCode.expiresAtMs).toLocaleTimeString()}
                                        </time>
                                    </small>
                                </div>
                            )}
                            {state.discoveryError && (
                                <div className="tt-sync-auto-warning" role="status">
                                    <i className="fa-solid fa-triangle-exclamation" aria-hidden="true"></i>
                                    <div>
                                        <div>{tr('Device discovery failed. Refresh to try again.')}</div>
                                        <small>{tr(state.discoveryError)}</small>
                                    </div>
                                </div>
                            )}
                        </>
                    )}
                    {tab === 'continuity' && browserError && <div role="alert">{tr('Could not manage paired browsers.')}</div>}
                    {tab === 'continuity' && browsers.map(device => (
                        <div className="tt-sync-device-card is-lan" key={device.id}>
                            <div className="tt-sync-device-info">
                                <div className="tt-sync-device-title">
                                    <i aria-hidden="true" className="fa-solid fa-globe tt-sync-platform-icon" />
                                    <b>{device.name}</b>
                                    <span className="tt-sync-device-pill">{tr('Browser')}</span>
                                    <span className={'tt-sync-device-pill' + (device.connected ? ' is-online' : '')}>
                                        {tr(device.connected ? 'Online' : 'Offline')}
                                    </span>
                                </div>
                                <div className="tt-sync-device-meta">{device.secure ? 'HTTPS' : 'HTTP'}</div>
                            </div>
                            <div className="tt-sync-device-actions">
                                <SyncButton label={tr('Revoke access')} icon="fa-link-slash"
                                    disabled={isBusy} onClick={() => void forgetBrowser(device)} />
                            </div>
                        </div>
                    ))}
                    {tab === 'continuity' && cards.length === 0 && browsers.length === 0 && !state.discoveryError && (
                        <div className="tt-sync-empty" role="status">
                            {state.discovering ? tr('Searching for devices...') : (
                                <>
                                    <span>{tr('No devices yet')}</span>
                                    <span className="tt-sync-empty-hint">
                                        {tr('Check that both devices are on the same network, then refresh.')}
                                    </span>
                                </>
                            )}
                        </div>
                    )}
                    {cards.map(card => (
                        <SyncDeviceCard
                            key={`${card.kind === 'paired' ? card.target.type : card.kind}:${card.id}`}
                            card={card}
                            pairingView={tab === 'continuity'}
                            continuity={tab !== 'remote' && selection && card.kind === 'paired' && card.target.type === 'lan' ? {
                                selected: selectedPeers.includes(card.id),
                                disabled: continuityModel.failed,
                                onSelect: checked => void continuityModel.select({
                                    deviceIds: checked ? [...selectedPeers, card.id] : selectedPeers.filter(id => id !== card.id),
                                }),
                            } : null}
                            merge={tab === 'manual' && card.kind === 'paired' && card.target.type === 'lan' ? {
                                disabled: !selectedPeers.includes(card.id) || continuityModel.failed || selection?.state === 'syncing',
                                onClick: () => void continuityModel.syncNow(card.id),
                            } : undefined}
                            tr={tr}
                            disabled={isBusy}
                            onPair={controller.pairNearbyDevice}
                            onRename={target => void controller.renameTarget(target)}
                            onPull={target => void controller.pullTarget(target)}
                            onPush={target => void controller.pushTarget(target)}
                            onRemove={target => void controller.removeTarget(target)}
                        />
                    ))}
                </section>

                {tab === 'continuity' && (
                    <BackupArchive client={continuity} devices={state.devices} running={running} disabled={isBusy}
                        openRequest={archiveRequest} tr={tr} />
                )}

                {tab === 'manual' && (
                    <details className="tt-sync-section tt-sync-fold">
                        <summary>
                            <b className="tt-sync-fold-title">{tr('Device connection')}</b>
                            <i className="fa-solid fa-chevron-down tt-sync-fold-chevron" aria-hidden="true"></i>
                        </summary>
                        <div className="tt-sync-fold-body">
                            <div className="tt-sync-preference-row">
                                <b>{tr('Device name')}</b>
                                <SyncButton label={tr('Rename')} title={tr('Rename this device')} disabled={isBusy || !status}
                                    onClick={() => void controller.renameLocalDevice()} />
                            </div>
                            <div className="tt-sync-preference-row">
                                <b>{tr('Start LAN sync at startup')}</b>
                                <SyncSwitch checked={config.lanServerAutoStart} title={tr('Start LAN sync at startup')} disabled={isBusy}
                                    onChange={enabled => void controller.setLanServerAutoStart(enabled)} />
                            </div>
                        </div>
                    </details>
                )}

                {tab === 'remote' && (
                    <section className="tt-sync-section tt-sync-preferences-card">
                        <div className="tt-sync-preference-row">
                            <b>{tr('Server transfer mode')}</b>
                            <SyncButton label={modeLabel} icon="fa-code-branch" danger={effectiveMode === 'Mirror'}
                                disabled={isBusy} onClick={() => void controller.changeSyncMode()} />
                        </div>
                        <div className="tt-sync-preference-row">
                            <div className="tt-sync-preference-copy">
                                <b>{tr('Sync content')}</b>
                                <span className="tt-sync-muted">{scopeText}</span>
                            </div>
                            <SyncButton label={tr('Choose')} icon="fa-list-check" disabled={isBusy || !state.datasetCatalog}
                                onClick={() => void controller.editSyncScope()} />
                        </div>
                    </section>
                )}
                {tab === 'remote' && (
                    <details open className="tt-sync-section tt-sync-fold tt-sync-remote-fold">
                        <summary>
                            <b className="tt-sync-fold-title">{tr('Scheduled server uploads')}</b>
                            <small className="tt-sync-fold-summary">{config.autoSyncEnabled ? targetLabel : tr('Off')}</small>
                            <i className="fa-solid fa-chevron-down tt-sync-fold-chevron" aria-hidden="true"></i>
                        </summary>
                        <div className="tt-sync-fold-body">
                            <div className="tt-sync-automation-block">
                                <div className="tt-sync-automation-head">
                                    <div className="tt-sync-preference-copy">
                                        <b>{tr('Upload to a TT-Sync server')}</b>
                                        <span className="tt-sync-muted">{automationSummary}</span>
                                    </div>
                                    <SyncSwitch
                                        checked={config.autoSyncEnabled}
                                        title={tr('Upload to a TT-Sync server')}
                                        disabled={isBusy || (!config.autoSyncEnabled && targetOptions.length === 0)}
                                        onChange={enabled => void controller.setAutoSyncEnabled(enabled)}
                                    />
                                </div>
                                <div className="tt-sync-automation-grid">
                                    <label className="tt-sync-field-row">
                                        <span>{tr('Interval')}</span>
                                        <select
                                            value={config.intervalMinutes}
                                            className="text_pole"
                                            disabled={isBusy || targetOptions.length === 0}
                                            onChange={event => controller.setAutomationInterval(event.target.value)}
                                        >
                                            {AUTO_SYNC_INTERVAL_OPTIONS.map(minutes => (
                                                <option key={minutes} value={minutes}>
                                                    {formatAutomationInterval(minutes, tr)}
                                                </option>
                                            ))}
                                        </select>
                                    </label>
                                    <label className="tt-sync-field-row">
                                        <span>{tr('Sync mode')}</span>
                                        <select
                                            value={config.syncMode}
                                            className="text_pole"
                                            disabled={isBusy || targetOptions.length === 0}
                                            onChange={event => controller.setAutomationMode(event.target.value)}
                                        >
                                            <option value="Incremental">{tr('Incremental Mode')}</option>
                                            <option value="Mirror">{tr('Mirror Mode')}</option>
                                        </select>
                                    </label>
                                    <label className="tt-sync-field-row tt-sync-field-row-wide">
                                        <span>{tr('Target')}</span>
                                        <select
                                            value={targetValue}
                                            className="text_pole"
                                            disabled={isBusy || targetOptions.length === 0}
                                            onChange={event => controller.setAutomationTarget(event.target.value)}
                                        >
                                            <option value="">{tr('Choose target')}</option>
                                            {targetOptions.map(option => (
                                                <option
                                                    key={option.value}
                                                    value={option.value}
                                                    disabled={option.disabled}
                                                >
                                                    {option.label}
                                                </option>
                                            ))}
                                        </select>
                                    </label>
                                </div>
                                <div className="tt-sync-auto-warning">
                                    <i className="fa-solid fa-triangle-exclamation" aria-hidden="true"></i>
                                    <span>
                                        {tr('Uploads run while the app is open. Avoid editing server files during upload. Mirror mode can delete files on the server.')}
                                    </span>
                                </div>
                                <div className="tt-sync-automation-foot">
                                    <span className="tt-sync-muted">{statusText}</span>
                                    <SyncButton
                                        label={tr('Save')}
                                        icon="fa-floppy-disk"
                                        disabled={automationSaveDisabled}
                                        onClick={() => void controller.saveAutomation()}
                                    />
                                </div>
                            </div>
                        </div>
                    </details>
                )}
            </div>
        </div>
    );
}

export function mountTauriTavernSyncApp(
    mount: unknown,
    options: unknown,
): SyncMainHandle {
    if (!(mount instanceof HTMLElement)) {
        throw new Error('TauriTavern Sync mount element is required');
    }
    validateSyncMainBoundary(options);
    const { client, continuity, actions, tr, openBackupArchive = false } = options;

    const controller = createSyncController({ client, actions, tr });
    const root = createRoot(mount);
    root.render(
        <StrictMode>
            <SyncMainView controller={controller} continuity={continuity} actions={actions} tr={tr} openBackupArchive={openBackupArchive} />
        </StrictMode>,
    );
    // The initial load is owned by the mount, not by a React effect, so
    // StrictMode's double render cannot start it twice.
    void controller.refresh();
    void controller.refreshNearbyDevices();

    return {
        refresh: () => controller.refresh(),
        refreshAutomationStatus: () => controller.refreshAutomationStatus(),
        unmount: () => {
            controller.dispose();
            root.unmount();
        },
    };
}
