'use strict';

const el = id => document.getElementById(id);
const copy = {
    checking: ['正在连接电脑', 'Connecting to your computer'],
    idle: ['在手机上继续聊天', 'Continue chatting on your phone'],
    idleHint: ['点下方按钮，电脑会自动识别手机的 IP 地址。核对两边的数字后，在电脑上允许连接。', 'Tap below and your computer will detect your phone’s IP address. Check the codes on both screens, then approve the connection on your computer.'],
    request: ['请求连接', 'Request access'],
    approved: ['正在打开酒馆', 'Opening your tavern'],
    pending: ['请在电脑上确认', 'Check the code on your computer'],
    pendingHint: ['核对两边的数字。只有完全相同时，才在电脑上点「允许」。', 'Select Allow on your computer only if both codes match.'],
    busy: ['已有页面在使用', 'Another page is connected'],
    busyHint: ['在原页面结束使用，或在电脑上收回控制后再连接。', 'End the other session or take back control on your computer.'],
    denied: ['请求被拒绝或已过期', 'Access was denied or expired'],
    deniedHint: ['请在电脑上确认网页访问已开启，再重新申请。', 'Check that web access is enabled on your computer, then request access again.'],
    ended: ['已交还给电脑', 'Control returned to the computer'],
    endedHint: ['此浏览器仍已配对，需要时可再次连接。', 'This browser is still paired. Reconnect when you need it.'],
    waiting: ['正在接续', 'Resuming'],
    waitingHint: ['正在等待电脑保存并交接。若持续等待，请先完成电脑上的编辑或生成。', 'Waiting for the computer to save. Finish any active editing or generation on the computer.'],
    offline: ['暂时无法连接', 'Connection interrupted'],
    offlineHint: ['将自动重试。请检查同一 Wi-Fi、电脑显示的地址和端口、防火墙及手机的本地网络权限。', 'Retrying automatically. Check Wi-Fi, address, port, firewall and local network permission.'],
    privacy: ['只在可信网络上配对。可在电脑「跨设备接续」中撤销授权。', 'Pair only on trusted networks. Revoke access under Continuity on your computer.'],
    cleartext: ['HTTP 不加密，仅在可信家庭网络中使用。', 'HTTP is unencrypted. Use only on a trusted home network.'],
};
let language = 0;
let state = 'checking';
let pending = false;
let timer;
let csrf;
let code;
let remembered;
let pause = location.hash === '#ended' || location.hash === '#paused';
if (pause) history.replaceState(null, '', '/');
const t = key => copy[key]?.[language] ?? '';
const tab = sessionStorage.getItem('vt-browser-tab') || randomId();
sessionStorage.setItem('vt-browser-tab', tab);

function randomId() {
    // getRandomValues also works on a LAN HTTP origin.
    const bytes = crypto.getRandomValues(new Uint8Array(16));
    bytes[6] = (bytes[6] & 15) | 64;
    bytes[8] = (bytes[8] & 63) | 128;
    return [...bytes].map((b, i) => ([4, 6, 8, 10].includes(i) ? '-' : '') + b.toString(16).padStart(2, '0')).join('');
}

function render() {
    document.documentElement.lang = language ? 'en' : 'zh-CN';
    el('language').lang = language ? 'zh-CN' : 'en';
    el('language').textContent = language ? '中文' : 'English';
    el('heading').textContent = t(state);
    el('intro').textContent = t(state + 'Hint');
    el('code').hidden = state !== 'pending' || !code;
    el('code').textContent = state === 'pending' ? code : '';
    el('connect').hidden = !['idle', 'denied', 'ended', 'offline'].includes(state);
    el('connect').disabled = pending;
    el('connect').textContent = t('request');
    el('privacy').textContent = t(location.protocol === 'http:' ? 'cleartext' : 'privacy');
}

async function request(path, body) {
    const controller = new AbortController();
    const timeout = setTimeout(() => controller.abort(), 10000);
    try {
        const response = await fetch(path, {
            method: body ? 'POST' : 'GET', credentials: 'same-origin', mode: 'same-origin',
            cache: 'no-store', redirect: 'error', referrerPolicy: 'same-origin', signal: controller.signal,
            headers: { 'X-VT-Tab': tab, ...(body && { 'Content-Type': 'application/json', 'X-VT-CSRF': csrf }) },
            body: body && JSON.stringify(body),
        });
        if (!response.ok) throw Error('Connection ' + response.status);
        return await response.json();
    } finally {
        clearTimeout(timeout);
    }
}

async function check(connect = false) {
    if (pending) return;
    clearTimeout(timer);
    pending = true;
    render();
    try {
        const status = await request('/status');
        ({ csrf, code, remembered, state } = status);
        pause ||= status.paused;
        if (state === 'approved') {
            location.replace('/full');
            return;
        }
        if (pause && remembered && (state === 'idle' || state === 'busy')) state = 'ended';
        if ((state === 'idle' && remembered && !pause) || (connect && ['idle', 'denied', 'ended'].includes(state))) {
            pause = false;
            await request('/request/full', {});
            state = 'pending';
        }
        if (remembered && state === 'pending') state = 'waiting';
    } catch {
        state = 'offline';
    } finally {
        pending = false;
        render();
        const delay = { pending: 450, waiting: 450, busy: 1500, offline: 2600 }[state];
        if (delay) timer = setTimeout(check, delay);
    }
}

el('language').onclick = () => { language = 1 - language; render(); };
el('connect').onclick = () => check(true);
window.addEventListener('online', () => check());
window.addEventListener('pageshow', event => { if (event.persisted) void check(); });
document.addEventListener('visibilitychange', () => { if (!document.hidden) void check(); });
void check();
