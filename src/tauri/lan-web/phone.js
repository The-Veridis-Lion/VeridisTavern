'use strict';

const el = id => document.getElementById(id);
const copy = {
    checking: ['正在连接电脑', 'Connecting to your computer'],
    idle: ['在手机上继续聊天', 'Continue chatting on your phone'],
    idleHint: ['点下方按钮，电脑会自动识别手机的 IP 地址。核对两边的数字后，在电脑上允许连接。', 'Tap below and your computer will detect your phone’s IP address. Check the codes on both screens, then approve the connection on your computer.'],
    request: ['请求连接', 'Request access'],
    pending: ['请在电脑上确认', 'Check the code on your computer'],
    pendingHint: ['核对两边的数字。只有完全相同时，才在电脑上点「允许」。', 'Select Allow on your computer only if both codes match.'],
    busy: ['已有页面在使用', 'Another page is connected'],
    busyHint: ['在原页面结束使用，或在电脑上收回控制后再连接。', 'End the other session or take back control on your computer.'],
    denied: ['请求被拒绝或已过期', 'Access was denied or expired'],
    deniedHint: ['请在电脑上确认网页访问已开启，再重新申请。', 'Check that web access is enabled on your computer, then request access again.'],
    blocked: ['访问已停止', 'Access stopped'],
    blockedHint: ['请确认电脑上的网页访问仍然开启。再次连接需要电脑重新允许。', 'Check that web access is still on. Your computer must approve a new connection.'],
    ended: ['已结束手机使用', 'Phone session ended'],
    endedHint: ['请在电脑上确认保存状态，再继续聊天。', 'Check the save status on your computer before continuing.'],
    secure: ['请使用安全连接', 'Use a secure connection'],
    secureHint: ['请用支持 HTTPS 的浏览器，打开电脑上显示的完整地址。不要跳过证书警告。', 'Open the full HTTPS address shown on your computer in a supported browser. Do not bypass certificate warnings.'],
    privacy: ['建议在自家 Wi-Fi 下使用，避免陌生设备访问你的聊天记录。', 'Use your home Wi-Fi to help keep unfamiliar devices from accessing your chats.'],
    connectAgain: ['重新连接', 'Reconnect'],
    reconnecting: ['连接中断，正在重连。保存状态待确认。', 'Connection lost. Reconnecting to check what was saved.'],
    retry: ['立即重试', 'Retry now'],
    dismiss: ['知道了', 'Dismiss'],
    conflict: ['操作未确认，请核对最新内容后再继续。', 'Action unconfirmed. Check the current chat before continuing.'],
    uncertain: ['上次操作未收到确认。请先核对电脑上的记录。', 'The last action was not confirmed. Check the chat before continuing.'],
    checked: ['已核对', 'Reviewed'],
    failed: ['未能完成操作', 'Action failed'],
    unavailable: ['电脑暂时无法响应，请检查桌面应用。', 'Your computer is unavailable. Check the desktop app.'],
    later: ['请求过于频繁，请稍后重试。', 'Too many requests. Please try again later.'],
    plainText: ['手机仅支持普通文字。请在电脑上使用命令、宏或 HTML。', 'Use plain text here. Commands, macros and HTML require the desktop app.'],
    editChanged: ['原消息已变化，请复制草稿后重新编辑。', 'The message changed. Copy your draft and reopen the editor.'],
    loading: ['正在读取聊天', 'Loading chats'],
    choose: ['切换角色与聊天', 'Switch character or chat'],
    characters: ['角色', 'Characters'],
    chats: ['聊天', 'Chats'],
    search: ['搜索名称', 'Search by name'],
    close: ['关闭', 'Close'],
    noChoice: ['没有找到匹配的内容', 'No matches found'],
    pickFirst: ['点左上角选择角色和聊天', 'Select a character and chat at the top left'],
    noChat: ['请先在电脑上创建一条聊天', 'Start a chat on your computer first'],
    empty: ['从一条消息开始吧', 'Send a message to begin'],
    latest: ['回到最新消息', 'Jump to latest'],
    leave: ['结束使用', 'End session'],
    confirm: ['交还给电脑？', 'Return control to your computer?'],
    warning: ['结束后电脑可以继续编辑。手机上没有发送的草稿会清除。', 'Your computer will regain control. Unsent drafts on this page will be cleared.'],
    stay: ['继续使用', 'Stay connected'],
    saved: ['已保存到电脑', 'Saved on computer'],
    unsaved: ['未保存到电脑', 'Not saved on computer'],
    verify: ['未确认保存，请在电脑收回控制并核对聊天', 'Save unconfirmed. Take back control on the computer and check the chat.'],
    draft: ['未发送的草稿仅保留在本页', 'Unsent draft on this page only'],
    active: ['本页独占', 'You have control'],
    working: ['正在提交，请稍候', 'Waiting for your computer'],
    generating: ['正在回复', 'Replying'],
    input: ['输入消息…', 'Message…'],
    send: ['发送', 'Send'],
    stop: ['停止生成', 'Stop reply'],
    edit: ['编辑消息', 'Edit message'],
    cancel: ['取消', 'Cancel'],
    save: ['保存', 'Save'],
    previous: ['上一个候选', 'Previous reply'],
    next: ['下一个候选', 'Next reply'],
    picture: ['消息图片', 'Message image'],
    imageError: ['图片加载失败', 'Could not load image'],
    me: ['我', 'You'],
};
let language = 0;
const t = key => copy[key][language];
function label(node, key) {
    node.setAttribute('aria-label', t(key));
    node.title = t(key);
}

const input = el('input');
const timeline = el('timeline');
const picker = el('picker');
const historyList = el('history');
const drafts = new Map();
const rows = new Map();
let tab;
let csrf;
let state = 'checking';
let code = '';
let snapshot;
let editing;
let selection = 'characters';
let notice;
let follow = true;

// Each tab owns one in-memory session. Never persist an access token or a chat.
let pending;
let uncertain;
let reviewed;
let offline = false;
let needStatus = true;
let running = false;
let timer;
let nextPoll = 0;
const visible = new Set();

function refreshLanguage() {
    document.documentElement.lang = language ? 'en' : 'zh-CN';
    el('language').lang = language ? 'zh-CN' : 'en';
    el('language').textContent = language ? '中文' : 'English';
    for (const key of ['privacy', 'characters', 'chats', 'save']) el(key).textContent = t(key);
    for (const key of ['choose', 'leave', 'latest', 'stop', 'send', 'input', 'search']) label(el(key), key);
    el('editTitle').textContent = t('edit');
    el('end').textContent = t('leave');
    el('confirmTitle').textContent = t('confirm');
    el('pickTitle').textContent = t('choose');
    el('warning').textContent = t('warning');
    el('cancelEdit').textContent = t('cancel');
    el('cancelEnd').textContent = t('stay');
    label(el('closePicker'), 'close');
    input.placeholder = t('input');
    el('search').placeholder = t('search');
    if (snapshot) renderMessages();
    refresh();
}

function refresh() {
    const inRoom = Boolean(snapshot);
    el('room').hidden = el('choose').hidden = el('leave').hidden = !inRoom;
    el('brand').hidden = el('welcome').hidden = inRoom;
    if (!inRoom) {
        const key = state === 'approved' ? 'loading' : state;
        el('heading').textContent = t(key);
        el('intro').textContent = copy[key + 'Hint'] ? t(key + 'Hint') : '';
        el('code').hidden = state !== 'pending';
        el('code').textContent = state === 'pending' ? code : '';
        el('connect').hidden = !['idle', 'denied', 'ended', 'blocked'].includes(state);
        el('connect').disabled = Boolean(pending) || offline;
        el('connect').textContent = t(state === 'blocked' ? 'connectAgain' : 'request');
    } else {
        const { generating, saved, chat, title, character, messages } = snapshot;
        el('title').textContent = title || t('choose');
        el('empty').hidden = messages.length > 0;
        el('empty').textContent = t(!character ? 'pickFirst' : chat ? 'empty' : 'noChat');
        const locked = Boolean(pending || offline || uncertain || needStatus);
        const changed = editing && editing.revision !== snapshot.revision;
        el('editTitle').textContent = t(changed ? 'editChanged' : 'edit');
        el('choose').disabled = locked || generating || !saved || Boolean(editing);
        el('leave').disabled = locked || generating;
        el('end').disabled = el('leave').disabled;
        input.disabled = !chat;
        input.readOnly = Boolean(pending);
        el('cancelEdit').disabled = Boolean(pending);
        el('editing').hidden = !editing;
        el('send').hidden = generating || Boolean(editing);
        el('save').hidden = generating || !editing;
        el('stop').hidden = !generating;
        el('stop').disabled = locked;
        el('send').disabled = el('save').disabled = locked || generating || !saved || changed || !chat || !input.value.trim();
        const busy = el('choose').disabled;
        if (historyList.dataset.locked !== String(busy)) {
            historyList.dataset.locked = String(busy);
            for (const row of rows.values()) row.actions.inert = busy;
        }
        const status = offline || uncertain ? 'unsaved' : pending || needStatus ? 'working' : generating ? 'generating'
            : !saved ? 'verify' : editing ? 'unsaved' : input.value ? 'draft' : 'saved';
        const text = (offline ? '' : t('active') + ' · ') + t(status);
        if (el('status').textContent !== text) el('status').textContent = text;
        el('status').classList.toggle('unsaved', status !== 'saved');
    }
    const issue = offline ? t('reconnecting') : uncertain ? t('uncertain') : notice;
    el('notice').hidden = !issue;
    el('noticeText').textContent = issue || '';
    el('retry').textContent = t(offline ? 'retry' : uncertain ? 'checked' : 'dismiss');
}

function thread(data) {
    return JSON.stringify([data.character, data.chat]);
}

function resizeInput() {
    input.rows = 1;
    input.rows = Math.min(7, Math.max(1, Math.ceil((input.scrollHeight - 20) / 24)));
    if (follow) scrollToEnd();
}

function scrollToEnd() {
    timeline.scrollTop = timeline.scrollHeight;
    follow = true;
    el('latest').hidden = true;
}

function setEditing(message) {
    editing = message ? { index: message.index, revision: snapshot.revision } : null;
    input.value = message ? message.text : drafts.get(thread(snapshot)) || '';
    refresh();
    resizeInput();
    if (editing) input.focus();
}

function setViewport() {
    const viewport = window.visualViewport;
    if (!viewport || viewport.scale !== 1) return;
    document.body.style.height = viewport.height + 'px';
    document.body.style.top = viewport.offsetTop + 'px';
    if (follow) scrollToEnd();
}

function node(tag, className, text) {
    const item = document.createElement(tag);
    item.className = className;
    if (text !== undefined) item.textContent = text;
    return item;
}

function tool(key, handler, text) {
    const button = node('button', text ? 'step' : 'edit', text);
    button.type = 'button';
    label(button, key);
    button.addEventListener('click', handler);
    return button;
}

const images = new IntersectionObserver(entries => {
    for (const { target, isIntersecting } of entries) {
        if (isIntersecting && target.isConnected && !target.src) visible.add(target);
        else visible.delete(target);
    }
    schedule();
}, { root: timeline, rootMargin: '180px' });

function discardImage(image) {
    if (!image) return;
    images.unobserve(image);
    visible.delete(image);
    if (image.src) URL.revokeObjectURL(image.src);
    image.remove();
}

function createRow(message) {
    const article = node('article', message.user ? 'user' : '');
    const who = node('div', 'who');
    const body = node('div', 'message');
    who.dir = body.dir = 'auto';
    const actions = node('div', 'actions');
    actions.inert = historyList.dataset.locked === 'true';
    article.append(who, body, actions);
    historyList.append(article);
    return { article, who, body, actions };
}

function renderMessages() {
    const seen = new Set();
    for (const message of snapshot.messages) {
        const { index, name, user, text, swipe, swipes, image } = message;
        seen.add(index);
        const row = rows.get(index) || createRow(message);
        rows.set(index, row);
        const prev = row.message;
        if (row.lang !== language || prev?.name !== name || prev.user !== user) {
            row.who.textContent = name || (user ? t('me') : snapshot.title);
            row.article.classList.toggle('user', user);
        }
        if (prev?.text !== text) row.body.textContent = text;
        if (prev?.image !== image) {
            discardImage(row.image);
            row.image = null;
            if (image) {
                row.image = node('img', '');
                row.image.alt = t('picture');
                row.image.dataset.id = image;
                row.image.onload = () => { if (follow) scrollToEnd(); };
                row.actions.before(row.image);
                images.observe(row.image);
            }
        }
        if (prev?.swipe !== swipe || prev?.swipes !== swipes || row.lang !== language) {
            const edit = tool('edit', () => setEditing(row.message));
            edit.append(el('pencil').content.cloneNode(true));
            row.actions.replaceChildren(edit);
            if (swipes > 1) {
                const change = delta => submit({ kind: 'swipe', index, delta, revision: snapshot.revision });
                const previous = tool('previous', () => change(-1), '‹');
                const next = tool('next', () => change(1), '›');
                previous.disabled = swipe <= 0;
                next.disabled = swipe >= swipes - 1;
                row.actions.append(previous, node('span', '', (swipe + 1) + ' / ' + swipes), next);
            }
        }
        row.message = message;
        row.lang = language;
    }
    for (const [index, row] of rows) {
        if (seen.has(index)) continue;
        discardImage(row.image);
        row.article.remove();
        rows.delete(index);
    }
    if (follow) scrollToEnd();
}

function clearThread() {
    for (const row of rows.values()) discardImage(row.image);
    historyList.replaceChildren();
    rows.clear();
    follow = true;
    editing = null;
    input.value = '';
}

function clearSession() {
    clearThread();
    snapshot = csrf = pending = uncertain = reviewed = null;
    drafts.clear();
    picker.close();
    el('confirm').close();
    el('choices').replaceChildren();
    el('search').value = el('title').textContent = code = '';
    notice = null;
}

function acceptSnapshot(data, action) {
    if (typeof data?.revision !== 'string' || !Array.isArray(data.messages)
        || !Array.isArray(data.characters) || !Array.isArray(data.chats)) {
        throw new Error('Invalid snapshot');
    }
    if (data.base !== undefined) {
        if (!snapshot || data.base !== snapshot.revision || thread(data) !== thread(snapshot)
            || !Number.isSafeInteger(data.prefix) || data.prefix < 0 || data.prefix > snapshot.messages.length) {
            throw new HttpError(409);
        }
        data.messages = snapshot.messages.slice(0, data.prefix).concat(data.messages);
    }
    const switched = !snapshot || thread(data) !== thread(snapshot);
    const updated = switched || snapshot.revision !== data.revision;
    if (switched) clearThread();
    snapshot = data;
    if (action?.kind === 'send') drafts.delete(thread(data));
    if (switched || action?.kind === 'send' || action?.kind === 'edit') setEditing(null);
    refresh();
    if (updated) renderMessages();
    if (picker.open && updated) renderChoices();
    else if (switched && !data.character && data.characters.length) openPicker('characters');
}

function renderChoices() {
    const query = el('search').value.trim().toLowerCase();
    const choices = el('choices');
    const items = snapshot[selection];
    const currentId = selection === 'characters' ? snapshot.character : snapshot.chat;
    choices.replaceChildren();
    for (const { id, name } of items) {
        if (query && !name.toLowerCase().includes(query)) continue;
        const option = node('button', '', name);
        option.dir = 'auto';
        option.setAttribute('aria-current', String(currentId === id));
        option.onclick = () => {
            if (selection === 'characters' && id === currentId) return openPicker('chats');
            picker.close();
            if (id === currentId) return;
            const open = selection === 'characters' ? { character: id, chat: '' }
                : { character: snapshot.character, chat: id };
            submit({ kind: 'open', ...open });
        };
        choices.append(option);
    }
    if (!choices.childElementCount) choices.append(node('p', '', t(!query && selection === 'chats' ? 'noChat' : 'noChoice')));
}

function openPicker(tabName) {
    selection = tabName;
    el('search').value = '';
    for (const key of ['characters', 'chats']) {
        el(key).setAttribute('aria-pressed', String(key === selection));
    }
    el('chats').disabled = !snapshot.character;
    renderChoices();
    if (!picker.open) picker.showModal();
}

class HttpError extends Error {
    constructor(status, message) {
        super(message || t('failed'));
        this.status = status;
    }
}

async function request(path, body, image = false) {
    const headers = { 'X-VT-Tab': tab };
    if (body) {
        headers['X-VT-CSRF'] = csrf;
        headers['Content-Type'] = 'application/json';
    }
    const controller = new AbortController();
    const timeout = setTimeout(() => controller.abort(), image ? 10000 : 20000);
    try {
        const response = await fetch(path, {
            method: body ? 'POST' : 'GET',
            headers, body: body && JSON.stringify(body), signal: controller.signal,
            credentials: 'same-origin', mode: 'same-origin', redirect: 'error', cache: 'no-store',
            // Keep WebKit's Origin on same-origin POSTs, without sending referrers off-site.
            referrerPolicy: 'same-origin',
        });
        if (!response.ok) {
            const info = await response.json().catch(() => null);
            throw new HttpError(response.status, typeof info?.error === 'string' ? info.error : '');
        }
        if (image) return await response.blob();
        if (path === '/status' || path === '/action') return await response.json();
    } finally {
        clearTimeout(timeout);
    }
}

async function status() {
    const data = await request('/status');
    if (!['idle', 'pending', 'approved', 'busy', 'denied'].includes(data?.state) || !data.csrf) {
        throw new Error('Invalid status');
    }
    if (data.state !== 'approved' && snapshot) clearSession();
    state = data.state;
    csrf = data.csrf;
    code = data.code;
    if (state === 'approved') await perform({ action: { kind: 'snapshot' }, id: crypto.randomUUID() });
    needStatus = false;
}

async function loadImage(image) {
    const id = image.dataset.id;
    const blob = await request('/media/' + encodeURIComponent(id), undefined, true);
    visible.delete(image);
    images.unobserve(image);
    if (!image.isConnected || image.dataset.id !== id) return;
    image.src = URL.createObjectURL(blob);
}

function submit(action) {
    if (pending || offline || uncertain || needStatus) return;
    // If a reply to a write was lost, an explicit retry of that same write keeps its id.
    const retry = reviewed && JSON.stringify(reviewed.action) === JSON.stringify(action);
    pending = { action, id: retry ? reviewed.id : crypto.randomUUID() };
    reviewed = null;
    notice = null;
    refresh();
    schedule();
}

async function perform(task) {
    const { action, id } = task;
    if (action.kind === 'request') {
        // A released or revoked page needs a fresh session before the user can apply again.
        if (!csrf) await status();
        if (state !== 'idle' && state !== 'denied') return;
        await request('/request', {});
        await status();
    } else if (action.kind === 'end') {
        await request('/end', {});
        clearSession();
        state = 'ended';
    } else {
        const data = await request('/action', { ...action, id });
        acceptSnapshot(data, action);
    }
}

function handleFailure(error, task, image) {
    if (error.status === 401 || error.status === 403) {
        clearSession();
        state = 'blocked';
        needStatus = false;
        offline = false;
        return;
    }
    if (image) {
        visible.delete(image);
        images.unobserve(image);
        if (error.status === 409 && !image.dataset.retried) {
            image.dataset.retried = 'true';
            setTimeout(() => { if (image.isConnected) images.observe(image); }, 850);
        } else {
            image.alt = t('imageError');
        }
        return;
    }
    // A write queued behind a failed refresh has not been sent. Leave its draft
    // available, but never dispatch it against an unconfirmed or different chat.
    if (!task) pending = null;
    if (error.status === 409) {
        notice = t('conflict');
        needStatus = true;
    } else if (error instanceof HttpError) {
        notice = error.status === 429 ? t('later') : error.status >= 500 ? t('unavailable') : error.message;
        if (!csrf) needStatus = true;
    } else {
        offline = needStatus = true;
        if (task && ['edit', 'send', 'swipe'].includes(task.action.kind)) uncertain = task;
    }
    if (state === 'approved' && !snapshot) needStatus = true;
    picker.close();
    el('confirm').close();
}

// The host permits one operation at a time. User actions outrank snapshots and images.
function schedule() {
    if (running) return;
    clearTimeout(timer);
    const immediate = pending || (!offline && !needStatus && visible.size);
    if (!immediate && !Number.isFinite(nextPoll)) return;
    timer = setTimeout(tick, immediate ? 0 : Math.max(0, nextPoll - Date.now()));
}

async function tick() {
    running = true;
    const task = pending;
    const image = !task && !needStatus && Date.now() < nextPoll && visible.values().next().value;
    try {
        if (task) await perform(task);
        else if (image) await loadImage(image);
        else if (needStatus || state !== 'approved') await status();
        else await perform({ action: { kind: 'snapshot', after: snapshot.revision }, id: crypto.randomUUID() });
        offline = false;
    } catch (error) {
        handleFailure(error, task, image);
    } finally {
        if (!image) {
            const delay = offline ? 3200 : needStatus ? 1200
                : state === 'approved' ? !snapshot ? 0 : snapshot.generating ? 500 : 4000
                    : state === 'pending' || state === 'busy' ? 1500 : Infinity;
            nextPoll = Date.now() + delay;
        }
        if (task) pending = null;
        running = false;
        refresh();
        schedule();
    }
}

function reconnect() {
    needStatus = true;
    nextPoll = 0;
    refresh();
    schedule();
}

el('language').onclick = () => { language = 1 - language; refreshLanguage(); };
el('connect').onclick = () => submit({ kind: 'request' });
el('retry').onclick = () => {
    if (offline) return reconnect();
    reviewed = uncertain;
    notice = uncertain = null;
    refresh();
};
el('leave').onclick = () => el('confirm').showModal();
el('cancelEnd').onclick = () => el('confirm').close();
el('end').onclick = () => {
    el('confirm').close();
    submit({ kind: 'end' });
};
el('choose').onclick = () => openPicker(snapshot.character ? 'chats' : 'characters');
el('closePicker').onclick = () => picker.close();
el('characters').onclick = () => openPicker('characters');
el('chats').onclick = () => openPicker('chats');
el('search').oninput = renderChoices;
el('latest').onclick = scrollToEnd;
timeline.onscroll = () => {
    follow = timeline.scrollHeight - timeline.scrollTop - timeline.clientHeight < 60;
    el('latest').hidden = follow;
};
input.oninput = () => {
    if (!editing) {
        const key = thread(snapshot);
        if (input.value) drafts.set(key, input.value);
        else drafts.delete(key);
    }
    resizeInput();
    refresh();
};
el('cancelEdit').onclick = () => setEditing(null);
el('stop').onclick = () => submit({ kind: 'stop' });
el('composer').onsubmit = event => {
    event.preventDefault();
    if (el('send').disabled || !snapshot) return;
    const text = input.value;
    if (text.trimStart().startsWith('/') || text.includes('{{') || /<[a-z!/?]/i.test(text)) {
        notice = t('plainText');
        refresh();
        return;
    }
    if (!editing) follow = true;
    submit(editing ? { kind: 'edit', ...editing, text }
        : { kind: 'send', text, revision: snapshot.revision });
};
window.visualViewport?.addEventListener('resize', setViewport);
window.visualViewport?.addEventListener('scroll', setViewport);
window.addEventListener('online', () => { if (offline) reconnect(); });
document.addEventListener('visibilitychange', () => {
    if (document.visibilityState === 'visible' && state === 'approved') reconnect();
});
window.addEventListener('pageshow', event => { if (event.persisted) reconnect(); });

refreshLanguage();
setViewport();
if (location.protocol === 'https:' && window.isSecureContext && crypto.randomUUID) {
    tab = crypto.randomUUID();
    schedule();
} else {
    state = 'secure';
    refresh();
}

