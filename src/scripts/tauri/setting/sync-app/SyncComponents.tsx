import { useLayoutEffect, useRef, useState } from 'react';
import { formatTimestampValue } from './format';
import type { SyncDeviceCard } from './SyncDevices';
import { targetDisplayName } from './SyncText';
import type {
    SyncNearbyDevice,
    SyncStatus,
    SyncTarget,
    SyncTranslate,
} from './SyncContract';

const PLATFORM_ICONS: Record<string, { icon: string; label: string }> = {
    windows: { icon: 'fa-brands fa-windows', label: 'Windows' },
    macos: { icon: 'fa-brands fa-apple', label: 'macOS' },
    ios: { icon: 'fa-brands fa-app-store-ios', label: 'iOS' },
    android: { icon: 'fa-brands fa-android', label: 'Android' },
    linux: { icon: 'fa-brands fa-linux', label: 'Linux' },
};

function SyncPlatformIcon({ platform = '', server = false, tr }: { platform?: string; server?: boolean; tr: SyncTranslate }) {
    const { icon, label } = PLATFORM_ICONS[platform] || {
        icon: `fa-solid ${server ? 'fa-server' : 'fa-display'}`,
        label: tr(server ? 'Server' : 'Device'),
    };
    return <i className={`${icon} tt-sync-platform-icon`} role="img" aria-label={label} title={label}></i>;
}

const SYNC_TABS = [
    { key: 'continuity', label: 'Continuity' },
    { key: 'manual', label: 'Manual sync' },
    { key: 'remote', label: 'Remote backup' },
] as const;
export type SyncTab = typeof SYNC_TABS[number]['key'];

export function SyncTabs({ active, select, tr }: {
    active: SyncTab;
    select: (key: SyncTab) => void;
    tr: SyncTranslate;
}) {
    return (
        <div className="tt-sync-tabs" role="tablist" aria-label={tr('Cross-device continuity')}>
            {SYNC_TABS.map(({ key, label }, index) => (
                <button
                    key={key}
                    type="button"
                    role="tab"
                    id={`tt-sync-tab-${key}`}
                    aria-selected={active === key}
                    aria-controls="tt-sync-panel"
                    tabIndex={active === key ? 0 : -1}
                    data-tab={key}
                    onClick={() => select(key)}
                    onKeyDown={event => {
                        const count = SYNC_TABS.length;
                        const positions: Record<string, number> = {
                            ArrowRight: (index + 1) % count,
                            ArrowLeft: (index + count - 1) % count,
                            Home: 0,
                            End: count - 1,
                        };
                        const destination = positions[event.key];
                        if (destination === undefined) return;
                        const next = SYNC_TABS[destination];
                        if (!next) return;
                        event.preventDefault();
                        select(next.key);
                        event.currentTarget.parentElement?.querySelector<HTMLButtonElement>(`[data-tab="${next.key}"]`)?.focus();
                    }}
                >
                    {tr(label)}
                </button>
            ))}
        </div>
    );
}

export function SyncOverview({ status, disabled, tr, onStart, onStop }: {
    status: SyncStatus | null;
    disabled: boolean;
    tr: SyncTranslate;
    onStart: () => void;
    onStop: () => void;
}) {
    const running = Boolean(status?.running);
    return (
        <section className="tt-sync-overview">
            <div className="tt-sync-status-line">
                <span>{tr('LAN sync')}</span>
                <b className={`tt-sync-status-pill ${running ? 'running' : 'stopped'}`}>
                    {tr(running ? 'Running' : 'Stopped')}
                </b>
                {running && status?.address && (
                    <span className="tt-sync-muted tt-sync-status-address" title={status.address}>
                        {status.address}
                    </span>
                )}
                <SyncButton label={tr(running ? 'Stop' : 'Start')} icon={running ? 'fa-stop' : 'fa-play'}
                    disabled={disabled} onClick={running ? onStop : onStart} />
            </div>
            <details className="tt-sync-connection-details">
                <summary>{tr('Connection details')}</summary>
                <div className="tt-sync-connection-addresses">
                    {status?.availableAddresses.length ? status.availableAddresses.join(' · ') : tr('N/A')}
                </div>
            </details>
        </section>
    );
}

type SyncButtonProps = {
    label: string;
    icon?: string;
    title?: string;
    disabled?: boolean;
    danger?: boolean;
    iconOnly?: boolean;
    onClick: () => void;
};

export function SyncButton({
    label,
    icon = '',
    title = '',
    disabled = false,
    danger = false,
    iconOnly = false,
    onClick,
}: SyncButtonProps) {
    const text = title || label;
    return (
        <button
            type="button"
            className={`menu_button margin0 tt-sync-button${icon ? ' menu_button_icon' : ''}${danger ? ' red_button' : ''}`}
            title={text}
            aria-label={text}
            disabled={disabled}
            onClick={onClick}
        >
            {icon && <i className={`fa-solid ${icon}`} aria-hidden="true"></i>}
            {!iconOnly && <span>{label}</span>}
        </button>
    );
}

type SyncSwitchProps = {
    checked: boolean;
    disabled?: boolean;
    title: string;
    onChange: (checked: boolean) => void;
};

export function SyncSwitch({
    checked,
    disabled = false,
    title,
    onChange,
}: SyncSwitchProps) {
    return (
        <label className={`tt-sync-switch${disabled ? ' is-disabled' : ''}`} title={title}>
            <input
                type="checkbox"
                checked={checked}
                disabled={disabled}
                aria-label={title}
                onChange={event => onChange(event.target.checked)}
            />
            <span className="tt-sync-switch-track" aria-hidden="true"></span>
        </label>
    );
}

type SyncDeviceCardProps = {
    card: SyncDeviceCard;
    pairingView: boolean;
    running: boolean;
    continuity: {
        selected: boolean;
        disabled: boolean;
        onSelect: (selected: boolean) => void;
    } | null;
    tr: SyncTranslate;
    disabled?: boolean;
    onPair: (device: SyncNearbyDevice, code: string) => Promise<boolean>;
    onRename: (target: SyncTarget) => void;
    onPull: (target: SyncTarget) => void;
    onPush: (target: SyncTarget) => void;
    onRemove: (target: SyncTarget) => void;
};

function NearbyPairing({ device, disabled, onPair, tr }: {
    device: SyncNearbyDevice;
    disabled: boolean;
    onPair: SyncDeviceCardProps['onPair'];
    tr: SyncTranslate;
}) {
    const [code, setCode] = useState<string | null>(null);
    const [failed, setFailed] = useState(false);
    const [pending, setPending] = useState(false);
    const field = useRef<HTMLInputElement>(null);
    const editing = code !== null;
    useLayoutEffect(() => {
        if (!editing) return;
        field.current?.focus();
        field.current?.closest('.tt-sync-code-entry')?.scrollIntoView({ block: 'nearest' });
    }, [editing]);

    if (code === null) {
        return (
            <div className="tt-sync-device-actions">
                <SyncButton
                    label={tr('Pair with code')}
                    icon="fa-key"
                    title={`${tr('Pair with code')} ${device.name}`}
                    disabled={disabled}
                    onClick={() => {
                        setFailed(false);
                        setCode('');
                    }}
                />
            </div>
        );
    }

    const valid = /^[0-9]{6}$/.test(code);
    async function submit() {
        if (code === null || !valid || pending || disabled) return;
        setFailed(false);
        setPending(true);
        setCode('');
        const accepted = await onPair(device, code);
        setPending(false);
        if (accepted) setCode(null);
        else setFailed(true);
    }

    return (
        <div className="tt-sync-code-entry">
            <label>
                <span>{tr('Six-digit code from the other device')}</span>
                <input
                    className="text_pole"
                    type="text"
                    dir="ltr"
                    inputMode="numeric"
                    autoComplete="off"
                    ref={field}
                    maxLength={6}
                    value={code}
                    disabled={disabled || pending}
                    onChange={event => {
                        setCode(event.target.value);
                        setFailed(false);
                    }}
                    onKeyDown={event => {
                        if (event.key === 'Enter') {
                            event.preventDefault();
                            event.stopPropagation();
                            void submit();
                        }
                    }}
                />
            </label>
            {pending && <small role="status">{tr('Waiting for approval on both devices…')}</small>}
            {failed && <small role="alert">{tr('Pairing incomplete. Check the code and approve on both devices.')}</small>}
            <div className="tt-sync-device-actions">
                <SyncButton label={tr('Confirm pairing')} disabled={disabled || pending || !valid} onClick={() => void submit()} />
                <SyncButton label={tr('Cancel')} disabled={disabled || pending} onClick={() => setCode(null)} />
            </div>
        </div>
    );
}

export function SyncDeviceCard({
    card,
    pairingView,
    running,
    continuity,
    tr,
    disabled = false,
    onPair,
    onRename,
    onPull,
    onPush,
    onRemove,
}: SyncDeviceCardProps) {
    if (card.kind === 'nearby') {
        return (
            <div className="tt-sync-device-card is-lan">
                <div className="tt-sync-device-info">
                    <div className="tt-sync-device-title">
                        <SyncPlatformIcon platform={card.device.platform} tr={tr} />
                        <b>{card.device.name}</b>
                        <span className="tt-sync-device-pill is-new">{tr('New device')}</span>
                    </div>
                    {card.address && <div className="tt-sync-device-meta">{card.address}</div>}
                </div>
                <NearbyPairing device={card.device} disabled={disabled} onPair={onPair} tr={tr} />
            </div>
        );
    }

    const target = card.target;
    const isLan = target.type === 'lan';
    const lastSyncText = target.lastSyncMs
        ? formatTimestampValue(target.lastSyncMs, tr)
        : tr('Never');
    const secondaryLine = isLan
        ? target.lastKnownAddress || tr('N/A')
        : target.baseUrl;
    const pushDisabled = disabled || (isLan && !running);
    const pullTitle = tr(isLan ? 'Download (pull from this device)' : 'Download (pull from this server)');
    const pushTitle = (() => {
        if (isLan && !running) {
            return tr('Start LAN Sync server first (peer needs to download from you).');
        }
        return tr(isLan ? 'Upload (request device to pull from you)' : 'Upload (push to this server)');
    })();

    return (
        <div className={`tt-sync-device-card ${isLan ? 'is-lan' : 'is-tt'}`}>
            {continuity && (
                <label className="tt-continuity-choice" title={tr('Use for continuity')}>
                    <input
                        type="checkbox"
                        checked={continuity.selected}
                        disabled={disabled || continuity.disabled}
                        aria-label={`${tr('Use for continuity')} ${targetDisplayName(target)}`}
                        onChange={event => continuity.onSelect(event.target.checked)}
                    />
                </label>
            )}
            <div className="tt-sync-device-info">
                <div className="tt-sync-device-title">
                    <SyncPlatformIcon platform={isLan ? target.platform : ''} server={!isLan} tr={tr} />
                    <button
                        type="button"
                        className="tt-sync-device-name"
                        title={tr('Click to rename')}
                        disabled={disabled}
                        onClick={() => onRename(target)}
                    >
                        <b>{targetDisplayName(target)}</b>
                        <i className="fa-solid fa-pen-to-square" aria-hidden="true"></i>
                    </button>
                    {isLan && pairingView && <span className="tt-sync-device-pill">{tr('Native app')}</span>}
                    {card.online && <span className="tt-sync-device-pill is-online">{tr('Online')}</span>}
                    {isLan && !card.online && <span className="tt-sync-device-pill">{tr('Paired')}</span>}
                </div>
                <div className="tt-sync-device-meta">
                    {!pairingView && <code>{isLan ? 'LAN' : 'TT-Sync'}</code>}
                    <span>{secondaryLine}</span>
                    {/* The peer grant records traditional transfers only. */}
                    {!pairingView && <span>{tr('Last sync')}: {lastSyncText}</span>}
                </div>
            </div>
            <div className="tt-sync-device-actions">
                {!pairingView && (
                    <>
                        <SyncButton
                            label={tr('Download')}
                            icon="fa-download"
                            title={pullTitle}
                            disabled={disabled}
                            onClick={() => onPull(target)}
                        />
                        <SyncButton
                            label={tr('Upload')}
                            icon="fa-upload"
                            title={pushTitle}
                            disabled={pushDisabled}
                            onClick={() => onPush(target)}
                        />
                    </>
                )}
                {(pairingView || !isLan) && (
                    <SyncButton
                        label={tr(isLan ? 'Unpair' : 'Remove')}
                        icon={isLan ? 'fa-link-slash' : 'fa-trash-can'}
                        iconOnly
                        title={tr(isLan ? 'Unpair' : 'Remove server')}
                        disabled={disabled}
                        onClick={() => onRemove(target)}
                    />
                )}
            </div>
        </div>
    );
}
