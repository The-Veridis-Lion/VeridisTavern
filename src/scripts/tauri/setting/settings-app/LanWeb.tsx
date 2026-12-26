import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { createRoot } from 'react-dom/client';
import type { SettingsTranslate } from './SettingsContract';

type LanStatus = {
    running: boolean;
    addresses: string[];
    url: string | null;
    qr: string | null;
    pending: Array<{ ip: string; code: string }>;
    owner: string | null;
    busy: boolean;
    error: string | null;
};

const files = {
    certificate: 'Server certificate chain',
    privateKey: 'Server private key',
    trustedCa: 'Trusted root certificate',
};
const noPaths = { certificate: '', privateKey: '', trustedCa: '' };
type FileKind = keyof typeof files;
type Credentials = Record<FileKind, string>;
type Config = Credentials & { address: string; port: number };
type Props = {
    initial: LanStatus;
    getTopmostModalLayer: () => HTMLElement;
    actions: {
        read: () => Promise<LanStatus>;
        pick: (kind: FileKind) => Promise<string | null>;
        prepare: (address: string) => Promise<Credentials & { fingerprint: string }>;
        exportRoot: (address: string) => Promise<boolean>;
        start: (config: Config) => Promise<LanStatus>;
        approve: (ip: string, code: string) => Promise<LanStatus>;
        reject: (ip: string, code: string) => Promise<LanStatus>;
        revoke: () => Promise<LanStatus>;
        stop: () => Promise<LanStatus>;
        errorText: (error: unknown) => string;
    };
    tr: SettingsTranslate;
};

function RequestDetails({ ip, code, tr }: LanStatus['pending'][number] & { tr: SettingsTranslate }) {
    return <span className="tt-lan-request">
        <span>{tr('Phone IP')} <b dir="ltr">{ip}</b></span>
        <span>{tr('Verification code')} <b dir="ltr" className="tt-lan-code">{code}</b></span>
    </span>;
}

function LanWeb({ initial, actions, tr, getTopmostModalLayer, open, setOpen }: Props & { open: boolean; setOpen: (open: boolean) => void }) {
    const [status, setStatus] = useState(initial);
    const [operation, setOperation] = useState<'' | 'approve' | 'change'>('');
    const [error, setError] = useState('');
    const [readError, setReadError] = useState('');
    const [address, setAddress] = useState(initial.addresses.length === 1 ? initial.addresses[0]! : '');
    const [port, setPort] = useState('8443');
    const [manual, setManual] = useState(false);
    const [paths, setPaths] = useState<Credentials>(noPaths);
    const [fingerprint, setFingerprint] = useState('');
    const [exported, setExported] = useState(false);
    const [noticeHost] = useState(() => document.createElement('div'));
    const dialog = useRef<HTMLDialogElement>(null);
    const heading = useRef<HTMLHeadingElement>(null);
    const { running, owner, busy, addresses, pending, url, qr } = status;
    const locked = Boolean(owner || busy || operation === 'approve');
    const visible = open || locked;
    const working = operation !== '';
    const request = pending[0];
    const selected = addresses.includes(address) ? address : '';
    const validPort = Number.isInteger(Number(port)) && Number(port) >= 1024 && Number(port) <= 65535;
    const message = error || readError || status.error;

    // A stopped listener or another adapter requires a new, explicit trust decision.
    const selectNetwork = useCallback((next: string) => {
        setAddress(next);
        setPaths(noPaths);
        setFingerprint('');
        setExported(false);
        setError('');
    }, []);

    const applyStatus = useCallback((next: LanStatus) => {
        if ((running && !next.running) || (address && !next.addresses.includes(address))) {
            selectNetwork('');
        } else if (!running && next.running) {
            // While running we only need the public fingerprint and the bound address.
            setPaths(noPaths);
        }
        setStatus(next);
        setReadError('');
    }, [address, running, selectNetwork]);

    useLayoutEffect(() => {
        const panel = dialog.current!;
        if (!visible) {
            panel.close();
            return;
        }
        // A native modal makes even the settings popup beneath it inert during handoff.
        if (!panel.open) panel.showModal();
        heading.current?.focus();
    }, [visible, locked, running]);

    // Keep the review button reachable if the main settings dialog is still open.
    useLayoutEffect(() => {
        if (visible || (!running && !message)) {
            noticeHost.remove();
            return;
        }
        const layer = getTopmostModalLayer();
        if (noticeHost.parentElement !== layer) layer.append(noticeHost);
    });
    useEffect(() => () => noticeHost.remove(), [noticeHost]);

    useEffect(() => {
        if (working || (!visible && !running)) return;
        let active = true;
        let timer: number;
        async function refresh() {
            try {
                const next = await actions.read();
                if (active) applyStatus(next);
            } catch (reason) {
                if (active) setReadError(actions.errorText(reason));
            }
            if (active) timer = window.setTimeout(() => void refresh(), 2000);
        }
        timer = window.setTimeout(() => void refresh(), 2000);
        return () => {
            active = false;
            window.clearTimeout(timer);
        };
    }, [actions, applyStatus, running, visible, working]);

    async function run(change: () => Promise<LanStatus | void>, approve = false) {
        if (working) return;
        setOperation(approve ? 'approve' : 'change');
        setError('');
        try {
            const next = await change();
            if (next) applyStatus(next);
        } catch (reason) {
            setError(actions.errorText(reason));
        } finally {
            setOperation('');
        }
    }

    function dismiss() {
        if (locked || working) return;
        setOpen(false);
        if (!running) selectNetwork('');
        else setError('');
    }

    async function prepareCertificate() {
        const result = await actions.prepare(selected);
        if (!/^(?:[0-9a-f]{2}:){31}[0-9a-f]{2}$/i.test(result.fingerprint)
            || !result.certificate || !result.privateKey || !result.trustedCa) {
            throw new Error(tr('Could not verify the certificate details. Please prepare it again.'));
        }
        setPaths({ certificate: result.certificate, privateKey: result.privateKey, trustedCa: result.trustedCa });
        setFingerprint(result.fingerprint);
    }

    const stop = <button type="button" disabled={working} onClick={() => void run(actions.stop)}>{tr('Stop web access')}</button>;
    return <>
        {!visible && (running || message) && createPortal(
            <aside className="tt-lan-web-bar" aria-live={request ? 'assertive' : 'polite'}>
                <button type="button" className="tt-lan-main" onClick={() => setOpen(true)}>
                    <i className={request ? 'fa-solid fa-bell' : 'fa-solid fa-wifi'} aria-hidden="true" />
                    {request ? tr('Review connection requests') + ' (' + pending.length + ')'
                        : message ? tr('Check web access') : tr('Web access is on')}
                    {request && <RequestDetails {...request} tr={tr} />}
                </button>
                {running && stop}
            </aside>, noticeHost,
        )}
        <dialog ref={dialog} className="tt-lan-web" aria-labelledby="tt-lan-title"
            onCancel={event => { event.preventDefault(); dismiss(); }}
            onKeyDown={event => event.stopPropagation()} onKeyUp={event => event.stopPropagation()}>
            <header>
                <h2 id="tt-lan-title" ref={heading} tabIndex={-1}>{tr('LAN web access')}</h2>
                {!locked && <button type="button" disabled={working} onClick={dismiss}>{tr('Close')}</button>}
            </header>
            {message && <p role="alert">{message}</p>}
            {locked ? (
                <section role="status">
                    <strong>{owner ? tr('Your phone has control') : tr('Switching control…')} {owner}</strong>
                    <p>{tr('Editing on this computer is paused. Unsaved changes on the phone may be lost if you take back control.')}</p>
                    {owner && <p>{tr('Revoking access cannot erase content already viewed or downloaded.')}</p>}
                    <div className="tt-lan-row">
                        {owner && <button type="button" className="tt-lan-main" disabled={working}
                            onClick={() => void run(actions.revoke)}>{tr('Take back control')}</button>}
                        {running && stop}
                    </div>
                </section>
            ) : running ? (
                <>
                    {visible && <section aria-live="polite">
                        <strong>{request ? tr('Review connection requests') : tr('Waiting for a phone to request access')}</strong>
                        <p>{request
                            ? tr('Only allow a request you made. Check that all six digits match your phone.')
                            : tr('Requests appear here or in the top right of VeridisTavern. Chats stay private until you approve on this computer.')}</p>
                        {pending.map(({ ip, code }) => <div className="tt-lan-row" key={ip + ':' + code}>
                            <RequestDetails ip={ip} code={code} tr={tr} />
                            <button type="button" disabled={working} onClick={() => void run(() => actions.reject(ip, code))}>
                                {tr('Reject')}
                            </button>
                            <button type="button" disabled={working} className="tt-lan-main"
                                onClick={() => void run(() => actions.approve(ip, code), true)}>
                                {tr('Allow and hand over control')}
                            </button>
                        </div>)}
                    </section>}
                    <section className="tt-lan-address">
                        {qr && <img width="152" height="152" alt={tr('Scan to open the address on your phone')}
                            src={'data:image/svg+xml;charset=utf-8,' + encodeURIComponent(qr)} />}
                        <div>
                            <strong>{tr('Web access is on')}</strong>
                            <p>{tr('Scan the QR code or open this address on your phone, then tap “Request access”.')}</p>
                            <output>{url}</output>
                            {stop}
                        </div>
                    </section>
                    <p>{tr('Keep VeridisTavern running. Closing this window does not stop web access.')}</p>
                </>
            ) : (
                <section>
                    <strong>{tr('Web access is off')}</strong>
                    <p>{tr('Use the same trusted Wi-Fi on both devices. Select this computer’s address.')}</p>
                    <div className="tt-lan-row">
                        <label>{tr('Network address')}
                            <select disabled={working} value={selected} onChange={event => selectNetwork(event.target.value)}>
                                <option value="">{addresses.length ? tr('Select an address') : tr('No local IPv4 address available')}</option>
                                {addresses.map(ip => <option key={ip}>{ip}</option>)}
                            </select>
                        </label>
                        <label>{tr('Port')}
                            <input type="number" min="1024" max="65535" required disabled={working}
                                value={port} onChange={event => setPort(event.target.value)} />
                        </label>
                    </div>
                    {!validPort && <p role="alert">{tr('Choose a port from 1024 to 65535.')}</p>}
                    <div className="tt-lan-row">
                        <strong>{manual ? tr('HTTPS certificates (PEM)') : tr('Certificate for this network')}</strong>
                        <label className="tt-lan-manual">
                            <input type="checkbox" disabled={working} checked={manual} onChange={event => {
                                setManual(event.target.checked);
                                selectNetwork(selected);
                            }} />
                            {tr('Use my own certificates')}
                        </label>
                    </div>
                    {manual && <p>{tr('Your phone must trust the certificate for this address. Never bypass a browser warning.')}</p>}
                    {manual && (Object.keys(files) as FileKind[]).map(kind =>
                        <div className="tt-lan-path" key={kind}>
                            <label htmlFor={'tt-lan-' + kind}>{tr(files[kind])}</label>
                            <input id={'tt-lan-' + kind} readOnly value={paths[kind]} title={paths[kind]} dir="ltr" />
                            <button type="button" disabled={working || !selected} aria-label={tr('Choose file') + ' · ' + tr(files[kind])}
                                onClick={() => void run(async () => {
                                    const path = await actions.pick(kind);
                                    if (path) setPaths(previous => ({ ...previous, [kind]: path }));
                                })}>{tr('Choose file')}</button>
                        </div>)}
                    {!manual && !fingerprint && <>
                        <p>{tr('Prepare a certificate on this computer. This does not start web access or change any trust settings.')}</p>
                        <button type="button" disabled={working || !selected}
                            onClick={() => void run(prepareCertificate)}>{tr('Prepare certificate')}</button>
                    </>}
                </section>
            )}
            {!locked && fingerprint && (
                <section>
                    <strong>{tr('First connection on this phone')}</strong>
                    <p>{tr('Export the public root certificate and transfer it privately to your phone. Check the SHA-256 fingerprint below before manually trusting it on your phone.')}</p>
                    <code className="tt-lan-fingerprint" dir="ltr"><span>{fingerprint}</span></code>
                    <p>{tr('If the fingerprints differ or the browser warns you, stop and check the certificate.')}</p>
                    <button type="button" disabled={working || !selected}
                        onClick={() => void run(async () => setExported(await actions.exportRoot(selected)))}>
                        {tr('Export public certificate (.cer)')}
                    </button>
                    {exported && <p role="status">{tr('Public certificate saved. Your private key stays on this computer.')}</p>}
                </section>
            )}
            {!running && !locked && <button type="button" className="tt-lan-main"
                disabled={working || !selected || !validPort || !Object.values(paths).every(Boolean)}
                onClick={() => void run(() => actions.start({ ...paths, address: selected, port: Number(port) }))}>
                {tr('Start web access')}
            </button>}
        </dialog>
    </>;
}

export function mountLanWeb(mount: HTMLElement, props: Props) {
    const root = createRoot(mount);
    function setOpen(open: boolean) {
        root.render(<LanWeb {...props} open={open} setOpen={setOpen} />);
    }
    setOpen(false);
    return { open: () => setOpen(true), unmount: () => root.unmount() };
}
