import { hostPlatform } from '../../../util/host-identity.js';
import { getCurrentWindow, listen } from '../../../../tauri-bridge.js';
import { debounce_timeout } from '../../../constants.js';
import { getActiveIosPolicyCapabilities } from '../../../tauritavern/ios-policy.js';
import { getHostAbi } from '../../../tauritavern/layout-kit.js';
import { toUserFacingErrorText } from '../../../util/user-facing-error.js';
import { LAN_SYNC_DEVICES_CHANGED_EVENT } from './constants.js';

const off = Object.freeze({
    enabled: false, state: 'off', lastSyncMs: null,
    deviceIds: Object.freeze([]), chats: true, characters: true, worlds: false,
    datasetIds: Object.freeze([]),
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
let reopenRequired = false;

const cachedCollections = /^(settings|OpenAI Settings|NovelAI Settings|KoboldAI Settings|textgen settings|instruct|context|sysprompt|reasoning|themes|movingUI|quickreplies|extension-store)\//i;

function participates(selection = status) {
    return Boolean(selection?.enabled || selection?.deviceIds.length);
}

export function syncsGroupMetadata() {
    return participates() && status?.datasetIds?.includes('chat.group.metadata');
}

function available() {
    // Only the native main window owns the user's files. Embedded Web Host
    // sessions have their own store and do not expose a main window label.
    return getActiveIosPolicyCapabilities()?.sync?.lan !== false
        && typeof getHostAbi()?.invoke?.safeInvoke === 'function' && getCurrentWindow().label === 'main';
}

// Browser grants authorize a live view of this desktop. They are not native
// peers, never participate in sync selection and never receive a data archive.
export function archiveRole() {
    if (!available()) return null;
    return ['ios', 'android', 'ohos'].includes(hostPlatform()) ? 'send' : 'receive';
}

export async function backupArchive(deviceId, action) {
    if (!available()) throw new Error('Native LAN sync is unavailable');
    return getHostAbi().invoke.safeInvoke('lan_backup_archive', { deviceId, action });
}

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
    if (!next.enabled) requested = false;
    if (!participates(next)) {
        clearTimeout(quietTimer);
        quietTimer = undefined;
        activity = undefined;
        paths.clear();
        revision++;
    }
    if (!previous || ['enabled', 'state', 'lastSyncMs', 'detail', 'chats', 'characters', 'worlds'].some(key => next[key] !== previous[key])
        || previous.deviceIds.length !== next.deviceIds.length
        || next.deviceIds.some((id, index) => previous.deviceIds[index] !== id)
        || (next.datasetIds ?? []).join('\0') !== (previous.datasetIds ?? []).join('\0')) {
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
    const current = reopenRequired && status ? { ...status, reopenRequired } : status;
    if (status?.state === 'waiting' && foreground && chat) {
        const waitReason = chat.busyReason(status);
        // A plugin may have completed its pending work without a DOM event.
        // Reconcile the idle edge once when the panel next reads its status.
        if (!waitReason && activity?.busy && quietTimer === undefined) void drain();
        if (waitReason) return { ...current, waitReason };
    }
    return current;
}

export async function setContinuityEnabled(enabled) {
    if (!available()) return off;
    // A disabled service can still remember that the window used to be idle.
    // Enabling is itself a scheduling edge, so withdraw that permit first.
    if (enabled && !status?.enabled && (busy() || !foreground)) {
        if (!await invoke('continuity_activity', { busy: true, foreground })) return status;
    }
    if (await invoke('continuity_enable', { enabled })) await drain();
    return getContinuityStatus();
}

export async function setContinuitySelection({ deviceIds, chats, characters, worlds, datasetIds = [] }) {
    if (!available()) return off;
    await getContinuityStatus();
    const selection = { deviceIds, chats, characters, worlds, datasetIds };
    // Mark work already in progress before a new scope or device can read it.
    if ((status?.enabled || deviceIds.length) && (busy(selection) || !foreground)) {
        if (!await reportActivity(selection, true)) return status;
    }
    await invoke('continuity_select', { selection });
    await drain();
    return getContinuityStatus();
}

function busy(selection = status) {
    return !chat || quietTimer !== undefined || Boolean(chat.busyReason(selection));
}

// Send the leading edge immediately. Keystrokes during the same edit extend
// the quiet period without repeatedly crossing the WebView bridge.
function reportActivity(selection = status, force = false) {
    if (!force && !participates()) return;
    const state = { busy: busy(selection), foreground };
    if (activity?.busy === state.busy && activity.foreground === foreground) return activity.sent;
    activity = state;
    state.sent = invoke('continuity_activity', { busy: state.busy, foreground }).then(result => {
        if (!result && activity === state) activity = undefined;
        return result;
    });
    return state.sent;
}

function localChange(delay = debounce_timeout.standard) {
    if (!participates()) return;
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
    if (!result || activity !== reported || !participates()) return;
    // Startup and return to foreground already include discovery. Ordinary
    // writes only reuse known endpoints. If the network returns mid-edit,
    // the host records the request and defers discovery until the idle edge.
    if (!previous?.foreground && foreground && result.state === 'syncing') requested = false;
    if (requested && status.enabled) {
        await invoke('continuity_sync');
        requested = false;
    }
    if (!foreground || busy()) return;
    if (paths.size) {
        const batch = new Set(paths);
        paths.clear();
        const start = revision;
        const stillIdle = () => start === revision && foreground && !busy() && participates();
        let applied = false;
        try {
            applied = await chat.refresh(batch, stillIdle);
        } finally {
            // A read error can be transient even after a successful host write.
            // Keep the paths for the next real event, never a retry timer.
            if (!applied && participates()) for (const path of batch) paths.add(path);
        }
        if (!applied) return;
    }
}

function drain() {
    if (!participates()) return;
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

export async function syncContinuityNow(deviceId) {
    const current = await getContinuityStatus();
    if (deviceId ? !current?.deviceIds.includes(deviceId) : !current?.enabled) return current ?? off;
    if (busy() || !foreground) {
        void reportActivity();
        return { ...status, state: 'waiting', waitReason: chat?.busyReason(status) };
    }
    if (deviceId) {
        if (!await reportActivity() || busy() || !foreground) return { ...status, state: 'waiting', waitReason: chat?.busyReason(status) };
        await invoke('continuity_sync', { deviceId });
        return getContinuityStatus();
    }
    requested = true;
    await drain();
    return getContinuityStatus();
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
        listen('continuity:resume', () => {
            if (!document.hidden && participates()) {
                foreground = true;
                if (status.enabled) requestSync();
                else void drain();
            }
        }),
        listen('continuity:changed', ({ payload }) => {
            if (!participates()) return;
            for (const path of payload.paths) paths.add(path);
            if (!reopenRequired && payload.paths.some(path => cachedCollections.test(path))) {
                reopenRequired = true;
                updates.dispatchEvent(new Event('status'));
            }
            void drain();
        }),
    ]);
    window.addEventListener(LAN_SYNC_DEVICES_CHANGED_EVENT, async () => {
        await invoke('continuity_status');
        void drain();
    });
    await getContinuityStatus();
    chat = await import('./continuity-chat.js');
    chat.watch(localChange, () => status);
    const resume = () => visibility(!document.hidden);
    document.addEventListener('visibilitychange', resume);
    window.addEventListener('resume', resume, true);
    window.addEventListener('pagereveal', resume);
    window.addEventListener('pageshow', resume);
    window.addEventListener('pagehide', () => visibility(false));
    window.addEventListener('online', requestSync);
    resume();
}
