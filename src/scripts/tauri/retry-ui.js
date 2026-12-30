import { eventSource, event_types, saveSettingsDebounced } from '../../script.js';
import { getRetryLog, hasLegacyRetry, retryLimits, retryUpdates, retryValue } from '../../tauri/main/services/ai/connection-retry.js';
import { t } from '../i18n.js';
import { POPUP_TYPE, Popup } from '../popup.js';
import { power_user } from '../power-user.js';

/** @param {string} state */
function retryStateLabel(state) {
    switch (state) {
        case 'complete': return t`Reply completed`;
        case 'limit': return t`Generation limit reached`;
        case 'filtered': return t`Filtered by the provider`;
        case 'stopped': return t`Stopped by you`;
        case 'interrupted': return t`Reply interrupted`;
        case 'uncertain': return t`Could not confirm the reply was complete`;
        case 'unreachable': return t`Could not reach the provider`;
        case 'retrying': return t`Retrying the connection`;
        case 'retrying-short': return t`Retrying the short interrupted reply`;
        case 'retained': return t`Kept the original because the retry did not produce a complete reply`;
        case 'failed': return t`Request failed`;
        case 'save-unconfirmed': return t`Could not confirm the reply was saved`;
        case 'cancelled': return t`Request cancelled`;
        default: return t`Unknown`;
    }
}

async function showRetrySettings() {
    const content = document.createElement('div');
    content.className = 'vt-retry-layout';
    const title = document.createElement('h3');
    title.textContent = t`Auto retry settings`;
    const fields = document.createElement('div');
    fields.className = 'vt-retry-fields';
    const fieldOptions = /** @type {const} */ ([
        ['threshold', 'vt_retry_threshold', t`Short reply (characters)`],
        ['attempts', 'vt_retry_attempts', t`Extra attempts`],
        ['delay', 'vt_retry_delay', t`Retry delay (seconds)`],
    ]);
    const inputs = fieldOptions.map(([key, setting, caption]) => {
        const label = document.createElement('label');
        label.textContent = caption;
        const input = document.createElement('input');
        const { min, max, step } = retryLimits[key];
        input.dataset.vtRetry = key;
        input.className = 'text_pole wide100p';
        input.type = 'number';
        input.min = String(min);
        input.max = String(max);
        input.step = String(step);
        input.value = String(retryValue(key, power_user[setting]));
        input.addEventListener('change', () => {
            const value = retryValue(key, input.valueAsNumber);
            power_user[setting] = value;
            input.value = String(value);
            saveSettingsDebounced();
        });
        label.append(input);
        fields.append(label);
        return input;
    });
    const help = document.createElement('p');
    help.textContent = t`Short interrupted replies at or below the character limit can be retried. Set the limit to 0 to turn this off. Each retry sends another API request that may incur charges.`;

    const summary = document.createElement('h4');
    summary.textContent = t`Retry log`;
    const log = document.createElement('ul');
    log.dataset.vtRetry = 'log';
    log.setAttribute('aria-label', summary.textContent);
    log.tabIndex = 0;
    const clock = new Intl.DateTimeFormat(undefined, {
        hour: '2-digit', minute: '2-digit', second: '2-digit', hourCycle: 'h23',
    });

    const conflict = document.createElement('p');
    conflict.textContent = t`Auto retry is unavailable while another retry script is active.`;
    content.append(title, conflict, fields, help, summary, log);

    const update = () => {
        conflict.hidden = !hasLegacyRetry();
        for (const input of inputs) {
            input.disabled = !conflict.hidden;
        }
        const entries = getRetryLog().map(({ time, state }) => {
            const entry = document.createElement('li');
            entry.dataset.state = state;
            const timestamp = document.createElement('time');
            const date = new Date(time);
            timestamp.dateTime = date.toISOString();
            timestamp.textContent = clock.format(date);
            const message = document.createElement('span');
            message.textContent = retryStateLabel(state);
            entry.append(timestamp, message);
            return entry;
        });
        if (entries.length === 0) {
            const empty = document.createElement('li');
            empty.textContent = t`No retry events yet.`;
            entries.push(empty);
        }
        log.replaceChildren(...entries);
    };
    update();
    const popup = new Popup(content, POPUP_TYPE.TEXT, '', {
        label: title,
        allowVerticalScrolling: true,
        leftAlign: true,
    });
    popup.dlg.classList.add('vt-retry-popup');
    retryUpdates.addEventListener('change', update);
    try {
        await popup.show();
    } finally {
        retryUpdates.removeEventListener('change', update);
    }
}

/** @param {boolean} visible */
export function setRetryToolbarVisible(visible) {
    if (visible === (power_user.vt_retry_show_toolbar !== false)) return;
    power_user.vt_retry_show_toolbar = visible;
    power_user.vt_retry_connection = false;
    saveSettingsDebounced();
    retryUpdates.dispatchEvent(new Event('change'));
}

export function installRetryButtons() {
    if ('__VT_LAN_BROWSER__' in window) return;
    const sendForm = document.getElementById('send_form');
    if (!sendForm || document.getElementById('vt-retry-controls')) return;

    const controls = document.createElement('div');
    controls.id = 'vt-retry-controls';
    controls.className = 'flex-container flexNoWrap justifyCenter wide100p';
    const toggle = document.createElement('button');
    toggle.type = 'button';
    toggle.className = 'menu_button flexGap5';
    toggle.dataset.vtRetry = 'toggle';
    toggle.title = t`Auto retry`;
    toggle.setAttribute('role', 'switch');
    toggle.setAttribute('aria-label', toggle.title);
    const icon = document.createElement('i');
    icon.className = 'fa-solid';
    icon.setAttribute('aria-hidden', 'true');
    toggle.append(icon, t`Retry`);
    const refresh = () => {
        controls.classList.toggle('displayNone', power_user.vt_retry_show_toolbar === false);
        const blocked = hasLegacyRetry();
        const enabled = !blocked && power_user.vt_retry_connection === true;
        toggle.disabled = blocked;
        toggle.setAttribute('aria-checked', String(enabled));
        icon.classList.toggle('fa-toggle-on', enabled);
        icon.classList.toggle('fa-toggle-off', !enabled);
        icon.classList.toggle('toggleEnabled', enabled);
    };
    toggle.addEventListener('click', () => {
        if (hasLegacyRetry()) {
            refresh();
            return;
        }
        power_user.vt_retry_connection = power_user.vt_retry_connection !== true;
        saveSettingsDebounced();
        retryUpdates.dispatchEvent(new Event('change'));
    });

    const settings = document.createElement('button');
    settings.type = 'button';
    settings.className = 'menu_button fa-solid fa-gear fa-fw';
    settings.dataset.vtRetry = 'settings';
    settings.title = t`Auto retry settings`;
    settings.setAttribute('aria-label', settings.title);
    settings.addEventListener('click', () => {
        refresh();
        showRetrySettings();
    });
    controls.append(toggle, settings);
    sendForm.prepend(controls);
    eventSource.on(event_types.SETTINGS_UPDATED, refresh);
    retryUpdates.addEventListener('change', refresh);
    refresh();
}
