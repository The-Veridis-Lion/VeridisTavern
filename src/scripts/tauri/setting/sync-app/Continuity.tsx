import { useCallback, useEffect, useRef, useState } from 'react';
import type { ContinuityClient, ContinuitySelection, ContinuityStatus, SyncTranslate } from './SyncContract';
import { SyncButton, SyncSwitch } from './SyncComponents';
import { formatTimestampValue } from './format';

const STATUS_TEXT: Record<ContinuityStatus['state'], string> = {
    off: 'Off',
    idle: 'Ready for continuity',
    syncing: 'Syncing selected content…',
    waiting: 'Waiting for both apps to be ready',
    offline: 'Could not reach the other device',
    error: 'Could not sync. Check both devices and try again.',
    synced: 'Sync complete',
};

// Both popups can be mounted at once. They project the same host status, never
// a draft stored with the other settings. An older read must not undo a change.
export function useContinuity(client: ContinuityClient | null) {
    const [status, setStatus] = useState<ContinuityStatus | null>(null);
    const [busy, setBusy] = useState(false);
    const [failed, setFailed] = useState(false);
    const sequence = useRef(0);

    const read = useCallback(() => {
        if (!client) return;
        const id = ++sequence.current;
        void client.getContinuityStatus().then(next => {
            if (id === sequence.current) {
                setStatus(next);
                setFailed(false);
            }
        }, () => {
            if (id === sequence.current) setFailed(true);
        });
    }, [client]);

    useEffect(() => {
        if (!client) return;
        const unsubscribe = client.subscribeContinuity(read);
        read();
        return unsubscribe;
    }, [client, read]);

    async function change(action: (host: ContinuityClient) => Promise<ContinuityStatus>) {
        if (!client || busy) return;
        const id = ++sequence.current;
        setBusy(true);
        try {
            const next = await action(client);
            if (id === sequence.current) {
                setStatus(next);
                setFailed(false);
            }
        } catch {
            setFailed(true);
        } finally {
            setBusy(false);
        }
    }

    function select(patch: Partial<ContinuitySelection>) {
        if (!status) return;
        const { deviceIds, chats, characters } = status;
        return change(host => host.setContinuitySelection({ deviceIds, chats, characters, ...patch }));
    }

    return {
        status, busy, failed, read, select,
        setEnabled: (enabled: boolean) => change(host => host.setContinuityEnabled(enabled)),
        syncNow: () => change(host => host.syncContinuityNow()),
    };
}

type ContinuityProps = {
    model: ReturnType<typeof useContinuity>;
    tr: SyncTranslate;
    disabled?: boolean;
} & (
    | { openDevices: () => Promise<unknown> }
    | { paired: boolean | null; selected: boolean; refreshDevices: () => Promise<void> }
);

export function ContinuityCard(props: ContinuityProps) {
    const { model, tr, disabled } = props;
    const { status, busy, failed } = model;
    const enabled = Boolean(status?.enabled);
    const error = failed || status?.state === 'error';
    if ('openDevices' in props) {
        return (
            <section className="tt-sync-continuity tt-continuity-entry" data-enabled={enabled} aria-label={tr('Cross-device continuity')}>
                <div className="tt-continuity-heading">
                    <b>{tr('Cross-device continuity')}</b>
                    <span className="tt-continuity-status" role="status">
                        {error ? tr('Error') : !status ? '…' : tr(enabled ? 'On' : 'Off')}
                    </span>
                    <SyncButton
                        label={tr('Pair & manage devices')}
                        icon="fa-chevron-right"
                        iconOnly
                        onClick={() => void props.openDevices()}
                    />
                </div>
            </section>
        );
    }

    const showSetup = enabled && props.paired === false && !error;
    const showSelection = enabled && props.paired;
    const selected = enabled && props.selected;
    const { refreshDevices } = props;

    async function toggle(checked: boolean) {
        await model.setEnabled(checked);
        await refreshDevices();
    }

    return (
        <section className="tt-sync-continuity" data-enabled={enabled} aria-label={tr('Cross-device continuity')}>
            <div className="tt-continuity-heading">
                <i className="fa-solid fa-right-left" aria-hidden="true"></i>
                <b>{tr('Cross-device continuity')}</b>
                {(selected || error || !status) && (
                    <div role="status" className="tt-continuity-status" aria-atomic="true">
                        <span>{failed ? tr('Could not confirm continuity status. Try again.') : tr(status ? STATUS_TEXT[status.state] : 'Loading...')}</span>
                        {selected && !failed && status?.state === 'synced' && status.lastSyncMs != null && (
                            <small>{formatTimestampValue(status.lastSyncMs, tr)}</small>
                        )}
                    </div>
                )}
                <SyncSwitch
                    checked={enabled}
                    disabled={disabled || busy || !status || failed}
                    title={tr('Cross-device continuity')}
                    onChange={checked => void toggle(checked)}
                />
            </div>
            {showSetup && (
                <div className="tt-continuity-copy tt-continuity-steps">{tr('Pair your first device')}</div>
            )}
            {showSelection && !selected && <div className="tt-continuity-copy">{tr('Turn on continuity and select each other on both devices.')}</div>}
            {showSelection && status && (
                <div className="tt-continuity-content" role="group" aria-label={tr('Continuity content')}>
                    <label className="tt-continuity-choice">
                        <input
                            type="checkbox"
                            checked={status.chats}
                            disabled={disabled || failed || !status.characters}
                            onChange={event => void model.select({ chats: event.target.checked })}
                        />
                        <span>{tr('One-on-one chats')}</span>
                    </label>
                    <label className="tt-continuity-choice">
                        <input
                            type="checkbox"
                            checked={status.characters}
                            disabled={disabled || failed || !status.chats}
                            onChange={event => void model.select({ characters: event.target.checked })}
                        />
                        <span>{tr('Character cards')}</span>
                    </label>
                </div>
            )}
            {(selected || failed) && (
                <div className="tt-continuity-actions">
                    {failed ? (
                        <SyncButton label={tr('Retry')} icon="fa-arrows-rotate" disabled={busy} onClick={model.read} />
                    ) : selected && (
                        <SyncButton
                            label={tr('Continue now')}
                            icon="fa-arrows-rotate"
                            disabled={disabled || busy || status?.state === 'syncing'}
                            onClick={() => void model.syncNow()}
                        />
                    )}
                </div>
            )}
        </section>
    );
}
