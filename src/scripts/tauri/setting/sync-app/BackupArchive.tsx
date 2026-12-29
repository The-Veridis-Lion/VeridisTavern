import { useEffect, useRef, useState } from 'react';
import type { ArchiveReport, ContinuityClient, SyncLanDevice, SyncTranslate } from './SyncContract';
import { SyncButton, SyncSwitch } from './SyncComponents';

type Props = {
    client: ContinuityClient;
    devices: SyncLanDevice[];
    running: boolean;
    disabled: boolean;
    openRequest: number;
    tr: SyncTranslate;
};

const issues = {
    denied: 'Allow backups from this phone on the computer first.',
    unsupported: 'Update the computer app to receive backups.',
    source: 'Changed or unreadable backups stayed on this phone.',
    interrupted: 'Connection interrupted. Retry to continue.',
};

function summary(report: ArchiveReport, tr: SyncTranslate, copy: boolean) {
    const parts = [
        tr('Archived') + ' ' + report.transferred,
        tr('Already saved') + ' ' + report.reused,
        tr('Kept on phone') + ' ' + report.retained,
    ];
    if (!copy) parts.push(tr('Freed') + ' ' + (report.freedBytes / 1048576).toFixed(2) + ' MiB');
    if (report.conflicts) parts.push(tr('Name conflicts') + ' ' + report.conflicts);
    if (report.issue) parts.push(tr(issues[report.issue]));
    return parts.join(' · ');
}

export function BackupArchive({ client, devices, running, disabled, openRequest, tr }: Props) {
    const role = client.archiveRole?.();
    const invoke = client.backupArchive;
    const send = role === 'send';
    const peers = devices.filter(d => send ? ['windows', 'macos', 'linux'].includes(d.platform)
        : ['android', 'ios', 'ohos'].includes(d.platform));
    const [open, setOpen] = useState(Boolean(openRequest));
    const summaryRef = useRef<HTMLElement>(null);
    const [selected, select] = useState('');
    const [permission, setPermission] = useState<{ id: string; allowed: boolean }>();
    const [busy, setBusy] = useState(false);
    const [message, setMessage] = useState('');
    const id = peers.find(d => d.id === selected)?.id || (peers.length === 1 && peers[0]?.id) || '';

    useEffect(() => {
        if (!openRequest) return;
        setOpen(true);
        const frame = requestAnimationFrame(() => {
            summaryRef.current?.focus({ preventScroll: true });
            summaryRef.current?.scrollIntoView({ block: 'nearest' });
        });
        return () => cancelAnimationFrame(frame);
    }, [openRequest]);

    useEffect(() => {
        setPermission(undefined);
        if (!open || !id || send || !invoke) return;
        let cancelled = false;
        void invoke(id, 'status').then(
            report => { if (!cancelled) setPermission({ id, allowed: report.allowed }); },
            () => { if (!cancelled) setMessage(tr('Could not check backup permission.')); },
        );
        return () => { cancelled = true; };
    }, [id, open, send, invoke, tr]);

    if (!role || !invoke || (!openRequest && !peers.length)) return null;

    async function run(action: 'allow' | 'revoke' | 'copy' | 'transfer') {
        if (busy || !id || !invoke) return;
        setBusy(true);
        setMessage('');
        try {
            const report = await invoke(id, action);
            if (send) setMessage(summary(report, tr, action === 'copy'));
            else setPermission({ id, allowed: report.allowed });
        } catch {
            setMessage(tr('Could not complete the operation. Check LAN sync and retry.'));
        } finally {
            setBusy(false);
        }
    }

    const label = tr('Allow backups from this phone');
    return (
        <details className="tt-sync-section" open={open} onToggle={event => setOpen(event.currentTarget.open)}>
            <summary ref={summaryRef}><b>{tr('Archive phone backups')}</b></summary>
            <div className="tt-sync-muted">{send
                ? tr('Copy keeps phone backups. Transfer removes only unchanged backups verified on the computer. Automatic backups stay on.')
                : tr('Files stay in chat-backup-archive until you remove them manually. Sync never deletes them.')}</div>
            {!peers.length ? (
                <small>{tr(send ? 'Pair a computer to archive your backups.' : 'Pair a phone to allow backup transfers.')}</small>
            ) : (
                <>
                    <div className="tt-sync-header">
                        <select className="text_pole" aria-label={tr('Paired device')} value={id} disabled={busy}
                            onChange={event => { select(event.target.value); setMessage(''); }}>
                            {!id && <option value="">{tr('Choose a device')}</option>}
                            {peers.map(peer => <option key={peer.id} value={peer.id}>{peer.alias || peer.name}</option>)}
                        </select>
                    </div>
                    {send ? (
                        <div className="tt-sync-actions">
                            <SyncButton label={tr('Copy backups to computer')} icon="fa-copy" disabled={!id || disabled || busy}
                                onClick={() => void run('copy')} />
                            <SyncButton label={tr('Transfer and free space')} disabled={!id || disabled || busy}
                                onClick={() => void run('transfer')} />
                        </div>
                    ) : (
                        <div className="tt-sync-header">{label}
                            <SyncSwitch title={label} disabled={disabled || busy || permission?.id !== id}
                                checked={permission?.id === id && permission.allowed}
                                onChange={enabled => void run(enabled ? 'allow' : 'revoke')} />
                        </div>
                    )}
                    {!send && !running && <small>{tr('Start LAN sync to receive backups.')}</small>}
                    <div role="status">{busy ? tr('Working…') : message}</div>
                </>
            )}
        </details>
    );
}
