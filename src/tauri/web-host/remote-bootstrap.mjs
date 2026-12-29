import { installWebHost } from './install.js';
import { pairRemote } from './remote-backend.mjs';
import { installExtensionFrames } from './extension-frames.mjs';
import { installMvuNotifications } from './mvu-notifications.mjs';

// In a LAN HTTP context randomUUID may be absent, but getRandomValues works.
// Web Host and unmodified frontend plugins both consume the platform API.
if (!crypto.randomUUID) {
    Object.defineProperty(crypto, 'randomUUID', { value() {
        const bytes = crypto.getRandomValues(new Uint8Array(16));
        bytes[6] = (bytes[6] & 15) | 64;
        bytes[8] = (bytes[8] & 63) | 128;
        return [...bytes].map((b, i) => ([4, 6, 8, 10].includes(i) ? '-' : '') + b.toString(16).padStart(2, '0')).join('');
    } });
}

const chinese = navigator.language.toLowerCase().startsWith('zh');
const message = (zh, en) => chinese ? zh : en;
const notice = document.createElement('button');
notice.type = 'button';
notice.style.cssText = 'position:fixed;inset:auto 8px calc(60px + env(safe-area-inset-bottom));z-index:100000;padding:10px;background:#702338;color:white;border:0;border-radius:9px';
notice.hidden = true;
document.body.append(notice);
function offline(lost) {
    notice.textContent = message('连接中断，正在重试。请暂缓编辑。', 'Reconnecting. Pause editing until connected.');
    notice.hidden = !lost;
}

let pendingEdits = () => false;
function reconnect(status, saving = false) {
    const url = status?.paused ? '/#paused' : '/';
    // Do not replay unconfirmed writes or discard the current editor on wake.
    if (saving || pendingEdits() || [...document.querySelectorAll('#send_textarea, .edit_textarea')].some(el => el.value)) {
        notice.textContent = message('连接已结束。请先保留未确认的改动，再点此接续。', 'Session ended. Keep a copy of unconfirmed edits, then tap to reconnect.');
        notice.hidden = false;
        notice.onclick = () => location.replace(url);
    } else {
        location.replace(url);
    }
}

async function start() {
    const tab = sessionStorage.getItem('vt-browser-tab');
    if (!tab) return location.replace('/');
    const backend = await pairRemote({ tab, onExpired: reconnect, onOffline: offline });
    if (!backend) return reconnect();
    installExtensionFrames();
    installMvuNotifications(window.toastr);
    // Match the native mobile renderer. Keep pinch zoom and the user's font scale.
    document.documentElement.style.setProperty('-webkit-text-size-adjust', '100%');
    Object.defineProperty(window, '__VT_LAN_BROWSER__', { value: true });
    Object.defineProperty(window, '__VT_LAN_SELECT_GROUP_CHAT__', { value: backend.selectGroupChat });
    Object.defineProperty(window, '__VT_LAN_UPLOAD_PERSONA_AVATAR__', { value: backend.uploadPersonaAvatar });
    document.getElementById('persona_delete_button')?.classList.add('displayNone');
    Object.defineProperty(window, '__VT_LAN_BROWSER_SAVE_CHARACTER__', { value: backend.saveCharacter });
    Object.defineProperty(window, '__VT_LAN_READ_PRESET__', { value: backend.readCompletionPreset });
    Object.defineProperty(window, '__VT_LAN_SAVE_PRESET__', { value: backend.saveCompletionPreset });
    Object.defineProperty(window, '__VT_LAN_SAVE_PRESET_SCRIPTS__', { value: backend.saveCompletionPresetScripts });
    Object.defineProperty(window, '__VT_LAN_BROWSER_PREVIEW__', { value: html => backend.preview(html) });
    let state = null;
    installWebHost({
        identity: { platform: backend.platform, kind: 'mobile' }, backend,
        store: { load: () => state, save: value => { state = structuredClone(value); } },
    });
    await import('../../init.js');
    const main = await import('../../script.js');
    const worlds = await import('../../scripts/world-info-persistence.js');
    pendingEdits = () => main.hasPendingSessionEdits() || worlds.hasPendingWorldInfoSaves();
    main.eventSource.on(main.event_types.APP_READY, async () => {
        // Record mobile defaults locally before the first user edit.
        await main.saveSettings();
        backend.enableSettingsEdits();
        const model = await backend.approvedProvider();
        if (model) { main.setOnlineStatus(model); main.resultCheckStatus(); }
    });

    const end = document.createElement('a');
    end.id = 'vt-browser-end';
    end.tabIndex = 0;
    end.setAttribute('role', 'button');
    const icon = document.createElement('i');
    icon.className = 'fa-lg fa-solid fa-right-from-bracket';
    const label = document.createElement('span');
    label.textContent = message('交还给电脑', 'Return control to computer');
    end.append(icon, label);
    end.addEventListener('click', async () => {
        if (end.inert) return;
        if (document.querySelector('#send_textarea')?.value || document.querySelector('.edit_textarea')) {
            notice.textContent = message('请先完成编辑或保留草稿，再交还给电脑。', 'Finish editing or keep a copy of your draft before returning control.');
            notice.hidden = false;
            notice.onclick = () => { notice.hidden = true; };
            return;
        }
        end.inert = true;
        try {
            await main.waitForGenerationIdle();
            await worlds.flushWorldInfoSaves('return_to_computer');
            await main.saveChatBeforeHandoff();
            if (!await main.saveSettings()) throw new Error('Settings not saved');
            await backend.end();
            sessionStorage.removeItem('vt-browser-tab');
            location.replace('/#ended');
        } catch {
            end.inert = false;
            notice.textContent = message('保存未确认，请检查网络后再试。', 'Save unconfirmed. Check the connection and retry.');
            notice.hidden = false;
        }
    });
    document.querySelector('#options .options-content').prepend(end);
}

start().catch(() => {
    notice.textContent = message('加载中断，点此返回连接页。', 'Loading interrupted. Tap to reconnect.');
    notice.hidden = false;
    notice.onclick = () => location.replace('/');
    document.getElementById('preloader')?.remove();
});
