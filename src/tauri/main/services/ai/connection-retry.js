// @ts-check
import { findUpstreamFailureDetails } from '../../kernel/upstream-failure.js';

export const retryUpdates = new EventTarget();
/** @type {Array<{time:number,state:string}>} */
const log = [];
export const getRetryLog = () => log.slice();

/** @param {string} state */
function record(state) {
    log.unshift({ time: Date.now(), state });
    if (log.length > 20) log.pop();
    retryUpdates.dispatchEvent(new Event('change'));
}

export function hasLegacyRetry() {
    const context = window.SillyTavern?.getContext?.();
    /** @type {{tavern_helper?:{script?:{enabled?:{global?:boolean},scripts?:Array<{enabled:boolean,name:string}>}}}} */
    const settings = /** @type {object} */ (context?.extensionSettings);
    const helper = settings?.tavern_helper?.script;
    return !!helper?.enabled?.global && Array.isArray(helper.scripts)
        && helper.scripts.some(item => item?.enabled && /^请求失败重试(?:\s|$)/.test(item.name));
}

function currentChat() {
    const context = window.SillyTavern?.getContext?.();
    if (context?.powerUserSettings?.vt_retry_connection === true
        && context.powerUserSettings.vt_retry_show_toolbar !== false && !document.hidden
        && !('__VT_LAN_BROWSER__' in window) && !hasLegacyRetry()) return context;
}

export const retryLimits = {
    threshold: { min: 0, max: 100000, step: 1, default: 0 },
    attempts: { min: 0, max: 100, step: 1, default: 1 },
    delay: { min: 0, max: 3600, step: 0.01, default: 1 },
};

/** @param {keyof typeof retryLimits} key @param {number} value */
export function retryValue(key, value) {
    const limits = retryLimits[key];
    if (!Number.isFinite(value)) return limits.default;
    return Math.max(limits.min, Math.min(limits.max, key === 'delay' ? Math.round(value * 100) / 100 : Math.trunc(value)));
}

// Called only after an abnormal terminal event, on decoded assistant text, never on the prompt.
/** @param {string} text */
export function bodyLength(text) {
    if (/[<&]/.test(text)) {
        const fragment = document.createElement('template');
        fragment.innerHTML = text;
        fragment.content.querySelectorAll('think,thinking,reasoning,analysis,script,style,template,[hidden]').forEach(node => node.remove());
        text = fragment.content.textContent || '';
    }
    return Array.from(text.trim()).length;
}

/** @param {AbortSignal | null | undefined} signal */
function retryBudget(signal) {
    const initial = currentChat();
    if (!initial?.chatId || !signal) return;
    const index = initial.chat.length - 1;
    const user = initial.chat[index];
    if (!user?.is_user) return;
    const settings = initial.powerUserSettings;
    const maximum = retryValue('attempts', settings.vt_retry_attempts);
    const threshold = retryValue('threshold', settings.vt_retry_threshold);
    if (!maximum) return;
    const delay = retryValue('delay', settings.vt_retry_delay) * 1000;
    const id = ++serial;
    let attempts = 0;
    const current = () => {
        const ctx = currentChat();
        const pending = ctx?.chat[index + 1];
        return id === serial && !signal.aborted && !!ctx && initial.chatId === ctx.chatId
            && initial.characterId === ctx.characterId && initial.groupId === ctx.groupId
            && user === ctx.chat[index] && (ctx.chat.length === index + 1 || (ctx.chat.length === index + 2
                && !pending?.is_user && !!pending?.extra?.veridis_incomplete));
    };
    /** @param {() => void} cancel */
    function watch(cancel) {
        const check = () => { if (!current()) cancel(); };
        document.addEventListener('visibilitychange', check);
        retryUpdates.addEventListener('change', check);
        initial?.eventSource.on(initial.eventTypes.CHAT_CHANGED, cancel);
        initial?.eventSource.on(initial.eventTypes.SETTINGS_UPDATED, check);
        return () => {
            document.removeEventListener('visibilitychange', check);
            retryUpdates.removeEventListener('change', check);
            initial?.eventSource.removeListener(initial.eventTypes.CHAT_CHANGED, cancel);
            initial?.eventSource.removeListener(initial.eventTypes.SETTINGS_UPDATED, check);
        };
    }
    return {
        current, watch, singleChat: !initial.groupId,
        /** @param {string | undefined} [body] */
        async wait(body) {
            const short = body !== undefined;
            if (attempts >= maximum || !current()) return false;
            if (short && (!threshold || bodyLength(body) > threshold)) return false;
            const start = performance.now();
            const ok = await new Promise(resolve => {
                const cancel = () => end(false);
                const release = watch(cancel);
                const timer = setTimeout(() => end(true), delay);
                const end = (/** @type {boolean} */ ready) => {
                    clearTimeout(timer);
                    signal.removeEventListener('abort', cancel);
                    release();
                    resolve(ready);
                };
                signal.addEventListener('abort', cancel);
            });
            if (!ok || !current() || performance.now() - start > delay + 1500) return false;
            attempts++;
            record(short ? 'retrying-short' : 'retrying');
            return true;
        },
    };
}

/** @typedef {{state:string, budget:ReturnType<typeof retryBudget>, replay:boolean, eligible:boolean}} Turn */
/** @type {WeakMap<AbortSignal, Turn>} */
const turns = new WeakMap();
let serial = 0;

/** @param {{state:string}} turn @param {string} state */
function settle(turn, state) {
    if (turn.state) return;
    turn.state = state;
    record(state);
}

/** @param {AbortSignal | undefined} signal */
export function markUserStop(signal) {
    const turn = signal && turns.get(signal);
    if (turn && turn.state !== 'stopped' && turn.state !== 'complete') {
        turn.state = 'stopped';
        record('stopped');
    }
}

export function recordSaveFailure() {
    record('save-unconfirmed');
}

/** @param {AbortSignal} signal */
export function canFollowReply(signal) {
    const turn = turns.get(signal);
    return !turn || turn.state === 'complete';
}

/** @param {any} frame */
export function providerOutcome(frame) {
    const reason = frame?.choices?.[0]?.finish_reason ?? frame?.candidates?.[0]?.finishReason
        ?? frame?.delta?.stop_reason ?? frame?.stop_reason;
    switch (reason) {
        case 'length': case 'max_tokens': case 'MAX_TOKENS': return 'limit';
        case 'content_filter': case 'SAFETY': case 'BLOCKLIST': case 'RECITATION': return 'filtered';
        case 'stop': case 'STOP': case 'function_call': case 'tool_calls': return 'complete';
        case 'error': return 'failed';
    }
    return frame?.type === 'message_stop' ? 'complete' : '';
}

/** @param {any} frame */
export function transientModelError(frame) {
    const error = frame?.error ?? frame?.choices?.[0]?.error;
    if (!error) return providerOutcome(frame) === 'failed';
    const code = error.code ?? error.type ?? error.status;
    return [500, 502, 503, 504, 'server_error', 'overloaded_error', 'internal_error', 'UNAVAILABLE'].includes(code);
}

/** @param {unknown} error */
function failureState(error) {
    const reason = findUpstreamFailureDetails(error);
    if (reason?.category !== 'network') return 'failed';
    if (['network.connect_failed', 'network.dns_failed'].includes(reason.code)) return 'unreachable';
    return reason.code === 'network.body_interrupted' ? 'interrupted' : 'uncertain';
}


/** A typed throttle can arrive as a command rejection before a HTTP response,
 * or as the first terminal Rust stream event. Never parse provider prose.
 * @param {unknown} error
 * @param {number} [depth]
 * @returns {boolean}
 */
export function rateLimitedBeforeReply(error, depth = 0) {
    if (!error || typeof error !== 'object' || depth > 3) return false;
    if (error instanceof Error) return rateLimitedBeforeReply(error.cause, depth + 1);
    const data = /** @type {Record<string, unknown>} */ (error);
    return (Object.keys(data).length === 1 && typeof data.TooManyRequests === 'string')
        || (data.type === 'error' && data.seq === 1 && data.rate_limited === true);
}

/** Only ordinary direct chat prompts may be replayed for provider throttling.
 * Tool continuations, agent/tool calls, images outputs, web search and native
 * provider replay metadata are intentionally excluded, even before first text.
 * @param {Record<string, unknown>} payload
 */
export function rateLimitSafePayload(payload) {
    if (payload.type !== 'normal' || typeof payload.chat_completion_source !== 'string'
        || !Array.isArray(payload.messages) || !payload.messages.length || payload.enable_web_search === true
        || payload.request_images === true || Number(payload.n ?? 1) !== 1) return false;
    const hasTools = (/** @type {unknown} */ value) => value !== undefined && value !== null
        && value !== false && value !== '' && (!Array.isArray(value) || value.length > 0);
    if (['tools','functions','function_call','tool_calls','mcp_tools','server_tools','custom_include_body']
        .some(key => hasTools(payload[key]))
        || (hasTools(payload.tool_choice) && payload.tool_choice !== 'none' && payload.tool_choice !== 'auto')) return false;
    return payload.messages.every(row => row && ['user','assistant','system','developer'].includes(row.role)
        && !['tool_calls','function_call','tool_call_id','native','provider_replay'].some(key => hasTools(row[key]))
        && (typeof row.content === 'string' || (Array.isArray(row.content) && row.content.every(part =>
            part && ['text','image_url'].includes(part.type)))));
}

/** @param {AbortSignal | null | undefined} signal @param {boolean} [allowRateLimit] */
export function beginReply(signal, allowRateLimit = false) {
    const prior = signal && turns.get(signal);
    const budget = prior?.replay ? prior.budget : retryBudget(signal);
    const turn = { state: '', budget, replay: false, eligible: false };
    if (signal) turns.set(signal, turn);
    return {
        /** @param {string} state @param {boolean} [transient] */
        finish(state, transient = false) {
            turn.eligible = state === 'failed' && transient;
            settle(turn, state);
        },
        /** @param {unknown} error @param {boolean} [received] */
        fail(error, received = false) {
            const reason = findUpstreamFailureDetails(error);
            turn.eligible = received && reason?.code === 'network.body_interrupted';
            settle(turn, received ? 'interrupted' : failureState(error));
        },
        /** @param {unknown} error @param {boolean} [noOriginalReply] */
        async retry(error, noOriginalReply = true) {
            if (!budget || turn.state) return false;
            const earlyThrottle = allowRateLimit && noOriginalReply && !prior?.replay && budget.singleChat
                && rateLimitedBeforeReply(error);
            if (!earlyThrottle && failureState(error) !== 'unreachable') return false;
            return budget.wait();
        },
        /** @param {string} text */
        async short(text) {
            return !!budget && !turn.state && budget.wait(text);
        },
        current: () => !!budget?.current(),
    };
}

/** @param {AbortSignal} signal @param {string} body */
export async function retryShortReply(signal, body) {
    const turn = turns.get(signal);
    if (!turn?.eligible || turn.replay || !turn.budget || signal.aborted) return false;
    if (!await turn.budget.wait(body) || signal.aborted) return false;
    turn.replay = true;
    return true;
}

/** @param {AbortSignal} signal @param {string} text */
export function acceptReplacement(signal, text) {
    const turn = turns.get(signal);
    return turn?.state === 'complete' && turn.budget?.current() && bodyLength(text) > 0;
}

/** @param {AbortSignal} signal @param {() => void} stop */
export function watchReplacement(signal, stop) {
    return turns.get(signal)?.budget?.watch(stop);
}

/** @param {AbortSignal} signal */
export function keepOriginal(signal) {
    const turn = turns.get(signal);
    if (turn && !signal.aborted) {
        turn.state = 'retained';
        record('retained');
    }
}

/** @param {AbortSignal} signal */
export function abnormalReply(signal) {
    const state = turns.get(signal)?.state;
    return state === 'interrupted' || state === 'retained' || state === 'failed';
}
