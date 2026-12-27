const presetList = '[data-container-type="preset"]';
const scriptRow = '[data-script-id], [data-folder-id]';

// Tavern Helper 4.13 delays its preset file save by a second. Keep one write
// intent for the selected preset, tied to an actual action in its script panel.
export function trackPresetScriptEdits(document) {
    let intent;
    let editor;
    let drag;
    const selected = () => document.querySelector('#settings_preset_openai')?.selectedOptions[0]?.textContent;
    const allow = name => { intent = { name, expires: Date.now() + 3000 }; };

    document.addEventListener('click', event => {
        const target = event.target;
        if (!event.isTrusted || !target?.closest) return;
        const preset = selected();
        if (!preset) return;
        const row = target.closest(scriptRow);
        if (row?.closest(presetList)) {
            const toggle = target.closest('.cursor-pointer');
            if (toggle?.querySelector(':scope > .fa-toggle-on, :scope > .fa-toggle-off')) allow(preset);
            if (target.closest('.menu_button, .cursor-pointer')?.querySelector(':scope > .fa-pencil')) editor = preset;
        }
        const button = target.closest('.menu_button');
        if (button?.closest('.TH-custom-tailwind')?.querySelector(presetList)
            && button.querySelector(':scope > .fa-scroll, :scope > .fa-folder-plus')) editor = preset;
        const popup = button?.closest('.TH-popup');
        if (popup && button.matches('.popup-button-ok')
            && (popup.querySelector('.TH-script-editor-container') || editor === preset)) {
            allow(preset);
            editor = null;
        }
    }, true);
    document.addEventListener('pointerdown', event => {
        if (event.isTrusted && event.target?.closest?.('.TH-handle')?.closest(presetList)) {
            drag = { name: selected(), pointer: event.pointerId };
        }
    }, true);
    document.addEventListener('pointerup', event => {
        if (event.isTrusted && drag?.pointer === event.pointerId) {
            if (drag.name === selected()) allow(drag.name);
            drag = null;
        }
    }, true);
    document.addEventListener('pointercancel', () => { drag = null; }, true);

    return name => {
        if (!intent || intent.name !== name || name !== selected() || intent.expires < Date.now()) return false;
        intent = null;
        return true;
    };
}

export function describePresetScripts(trees = []) {
    const sources = new Map();
    function describe(item) {
        const { type, id, name, enabled, button } = item;
        sources.set(id, type === 'script' ? item.content : null);
        const fields = { type, id, name, enabled };
        if (type === 'folder') {
            fields.scripts = item.scripts.map(describe);
        } else if (button) {
            fields.button = { enabled: button.enabled, buttons: button.buttons.map(({ name, visible }) => ({ name, visible })) };
        }
        return fields;
    }
    return { layout: trees.map(describe), sources };
}

export function sameScriptSources(before, after) {
    return before.size === after.size && [...before].every(([id, source]) => after.has(id) && after.get(id) === source);
}
