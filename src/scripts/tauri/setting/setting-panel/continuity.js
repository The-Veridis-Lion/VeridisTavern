import { hostPlatform } from '../../../util/host-identity.js';
import { getCurrentWindow, listen } from '../../../../tauri-bridge.js';
import { debounce_timeout } from '../../../constants.js';
import { getActiveIosPolicyCapabilities } from '../../../tauritavern/ios-policy.js';
import { getHostAbi } from '../../../tauritavern/layout-kit.js';
import { toUserFacingErrorText } from '../../../util/user-facing-error.js';
import { LAN_SYNC_DEVICES_CHANGED_EVENT } from './constants.js';

const off = Object.freeze({
    enabled: false, state: 'off', lastSyncMs: null,
    deviceIds: Object.freeze([]), chats: true, characters: true,
});
const updates = new EventTarget();
const paths = new Set();
let status;
let initialStatus;
let chat;
let foreground = !document.hidden;
let quietTimer;
let activity;
let requested = false;
let running;
let queued = false;
let revision = 0;
let request = 0;
let published = 0;

function available() {
    // Only the native main window owns the user's files. Embedded Web Host
    // sessions have their own store and do not expose a main window label.
    return getActiveIosPolicyCapabilities()?.sync?.lan !== false
        && typeof getHostAbi()?.invoke?.safeInvoke === 'function' && getCurrentWindow().label === 'main';
}

// Browser grants authorize a live view of this desktop. They are not native
// peers, never participate in sync selection and never receive a data archive.
export async function listWebDevices() {
    if (!available() || !['windows', 'macos'].includes(hostPlatform())) return [];
    return getHostAbi().invoke.safeInvoke('lan_web_devices');
}

export async function forgetWebDevice(id) {
    await getHostAbi().invoke.safeInvoke('lan_web_forget', { id });
}

export function subscribeContinuity(callback) {
    const notify = () => callback();
    updates.addEventListener('status', notify);
    return () => updates.removeEventListener('status', notify);
}

function publish(next, sequence = ++request) {
    if (sequence < published) return;
    published = sequence;
    const previous = status;
    status = next;
    if (!next.enabled) {
        clearTimeout(quietTimer);
        quietTimer = undefined;
        activity = undefined;
        requested = false;
        paths.clear();
        revision++;
    }
    if (!previous || ['enabled', 'state', 'lastSyncMs', 'detail', 'chats', 'characters'].some(key => next[key] !== previous[key])
        || previous.deviceIds.length !== next.deviceIds.length
        || next.deviceIds.some((id, index) => previous.deviceIds[index] !== id)) {
        updates.dispatchEvent(new Event('status'));
    }
}

function failed(error, sequence) {
    publish({ ...(status ?? off), state: 'error', detail: toUserFacingErrorText(error) }, sequence);
}

async function invoke(command, args) {
    const sequence = ++request;
    try {
        const result = await getHostAbi().invoke.safeInvoke(command, args);
        publish(result, sequence);
        return result;
    } catch (error) {
        failed(error, sequence);
        return null;
    }
}

export async function getContinuityStatus() {
    if (!available()) return off;
    if (!status) await (initialStatus ??= invoke('continuity_status'));
    return status;
}

export async function setContinuityEnabled(enabled) {
    if (!available()) return off;
    // A disabled service can still remember that the window used to be idle.
    // Enabling is itself a scheduling edge, so withdraw that permit first.
    if (enabled && !status?.enabled && (busy() || !foreground)) {
        if (!await invoke('continuity_activity', { busy: true, foreground })) return status;
    }
    if (await invoke('continuity_enable', { enabled }) && status.enabled) await drain();
    return status;
}

export async function setContinuitySelection({ deviceIds, chats, characters }) {
    if (!available()) return off;
    await getContinuityStatus();
    await invoke('continuity_select', { selection: { deviceIds, chats, characters } });
    return status;
}

function busy() {
    return !chat || quietTimer !== undefined || chat.isBusy();
}

// Send the leading edge immediately. Keystrokes during the same edit extend
// the quiet period without repeatedly crossing the WebView bridge.
function reportActivity() {
    if (!status?.enabled) return;
    const state = { busy: busy(), foreground };
    if (activity?.busy === state.busy && activity.foreground === foreground) return activity.sent;
    activity = state;
    state.sent = invoke('continuity_activity', { busy: state.busy, foreground }).then(result => {
        if (!result && activity === state) activity = undefined;
        return result;
    });
    return state.sent;
}

function localChange(delay = debounce_timeout.standard) {
    if (!status?.enabled) return;
    revision++;
    clearTimeout(quietTimer);
    quietTimer = setTimeout(() => {
        quietTimer = undefined;
        void drain();
    }, delay);
    void reportActivity();
}

async function processPending() {
    const previous = activity;
    const sent = reportActivity();
    const reported = activity;
    const result = await sent;
    if (!result || activity !== reported || !status.enabled) return;
    // Startup and return to foreground already include discovery. Ordinary
    // writes only reuse known endpoints. If the network returns mid-edit,
    // the host records the request and defers discovery until the idle edge.
    if (!previous?.foreground && foreground && result.state === 'syncing') requested = false;
    if (requested) {
        await invoke('continuity_sync');
        requested = false;
    }
    if (!foreground || busy() || !status.enabled) return;
    if (paths.size) {
        const batch = new Set(paths);
        paths.clear();
        const start = revision;
        const stillIdle = () => start === revision && foreground && !busy() && status.enabled;
        let applied = false;
        try {
            applied = await chat.refresh(batch, stillIdle);
        } finally {
            // A read error can be transient even after a successful host write.
            // Keep the paths for the next real event, never a retry timer.
            if (!applied && status.enabled) for (const path of batch) paths.add(path);
        }
        if (!applied) return;
    }
}

function drain() {
    if (!status?.enabled) return;
    if (running) {
        queued = true;
        return running;
    }
    running = processPending().catch(error => failed(error)).finally(() => {
        running = undefined;
        // Revisit only work requested by another event during this operation.
        if (queued) {
            queued = false;
            void drain();
        }
    });
    return running;
}

function requestSync() {
    if (!status?.enabled) return;
    requested = true;
    void drain();
}

export async function syncContinuityNow() {
    if (!(await getContinuityStatus()).enabled) return status ?? off;
    if (busy() || !foreground) {
        void reportActivity();
        return { ...status, state: 'waiting' };
    }
    requested = true;
    await drain();
    return status;
}

function visibility(visible) {
    foreground = visible;
    if (visible) void drain();
    else {
        revision++;
        void reportActivity();
    }
}

export async function installContinuity(appReady) {
    // bootstrap metadata installs the iOS policy before APP_READY. The host
    // starts blocked until this window explicitly reports that it is idle.
    await appReady;
    if (!available()) return;
    await Promise.all([
        listen('continuity:status', ({ payload }) => publish(payload)),
        listen('continuity:changed', ({ payload }) => {
            if (status?.enabled === false) return;
            for (const path of payload.paths) paths.add(path);
            void drain();
        }),
    ]);
    window.addEventListener(LAN_SYNC_DEVICES_CHANGED_EVENT, async () => {
        await invoke('continuity_status');
    });
    await getContinuityStatus();
    chat = await import('./continuity-chat.js');
    chat.watch(localChange);
    const resume = () => visibility(!document.hidden);
    document.addEventListener('visibilitychange', resume);
    window.addEventListener('resume', resume, true);
    window.addEventListener('pagereveal', resume);
    window.addEventListener('pageshow', resume);
    window.addEventListener('pagehide', () => visibility(false));
    window.addEventListener('online', requestSync);
    resume();
}
