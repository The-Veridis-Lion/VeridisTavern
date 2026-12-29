import { moveRule, context, current, view, folders, entryGroups, syncActiveGroups, toggleGroup, isPaused, deleteGroup, order, forgetPausedEntry } from './store.js';

// Use real option nodes so the host retains its selection, values and Select2 data.
export function arrange(select, state = folders()) {
    const selected = select.value;
    const options = new Map(Array.from(select.options, option => [option.text, option]));
    const output = document.createDocumentFragment();
    function append(name, parent) {
        const option = options.get(name);
        if (!option) return;
        parent.append(option);
        options.delete(name);
    }
    for (const token of state.order) {
        const name = token.slice(2);
        if (token.startsWith('p:')) append(name, output);
        else {
            const group = document.createElement('optgroup');
            group.label = name;
            for (const member of state.groups[name] ?? []) append(member, group);
            if (group.children.length) output.append(group);
        }
    }
    output.append(...options.values());
    select.replaceChildren(output);
    select.value = selected;
}

let picker;
function refreshFolders() {
    picker.disconnect();
    const select = document.getElementById('settings_preset_openai');
    const state = folders();
    if (state.order.length || select.querySelector('optgroup')) arrange(select, state);
    picker.observe(select, { childList: true, subtree: true });
}

const folded = new Set();
function decorate() {
    const list = document.getElementById('completion_prompt_manager_list');
    if (!list || list.querySelector('.ui-sortable-placeholder')) return;
    const name = current();
    const preset = name && view(name);
    const rows = new Map(Array.from(list.querySelectorAll('li[data-pm-identifier]'), row => [row.dataset.pmIdentifier, row]));
    const enabled = new Set(preset ? order(preset).filter(o => o.enabled).map(o => o.identifier) : []);
    const old = new Map(Array.from(list.querySelectorAll('.vp-fold'), button => [button.dataset.key, button]));
    const hidden = new Set();
    for (const group of preset ? entryGroups(preset) : []) {
        if (!Array.isArray(group.memberIdentifiers)) continue;
        const members = group.memberIdentifiers.map(id => rows.get(id)).filter(Boolean);
        if (!members.length) continue;
        const key = JSON.stringify([name, group.id]);
        const closed = folded.has(key);
        const button = old.get(key) ?? document.createElement('div');
        old.delete(key);
        button.className = 'vp-fold';
        button.dataset.key = key;
        button.dataset.group = group.id;
        const paused = isPaused(group);
        const count = group.memberIdentifiers.filter(id => enabled.has(id)).length;
        button.innerHTML = '<button type="button" class="vp-name"></button><button type="button" class="vp-state" role="switch"></button><button type="button" class="vp-send-group" title="复制整组到其他预设" aria-label="复制整组到其他预设"><i class="fa-solid fa-arrow-right-to-bracket"></i></button><button type="button" class="vp-delete" title="移除分类，保留条目" aria-label="移除分类，保留条目"><i class="fa-solid fa-trash-can"></i></button>';
        const [title, state, copy, remove] = button.children;
        title.setAttribute('aria-expanded', String(!closed));
        title.textContent = (closed ? '▸ ' : '▾ ') + group.name + ' · ' + count + '/' + members.length;
        title.onclick = () => {
            if (closed) folded.delete(key);
            else folded.add(key);
            decorate();
        };
        const on = !paused && count > 0;
        state.setAttribute('aria-checked', String(on));
        state.title = paused ? '恢复之前开启的条目' : on ? '暂停整组' : '组内没有开启的条目';
        state.setAttribute('aria-label', group.name + ' · ' + state.title);
        state.innerHTML = '<span class="prompt-manager-toggle-action fa-solid fa-toggle-' + (on ? 'on' : 'off') + '"></span>';
        copy.onclick = () => showTools(document.getElementById('vp-transfer'), group);
        state.disabled = !paused && !count;
        state.onclick = () => edit(() => toggleGroup(name, group.id));
        remove.onclick = () => edit(() => deleteGroup(name, group.id));
        if (members[0].previousElementSibling !== button) members[0].before(button);
        if (closed) for (const row of members) hidden.add(row);
    }
    for (const button of old.values()) button.remove();
    for (const row of rows.values()) row.classList.toggle('vp-folded', hidden.has(row));
}

let busy = false;
async function edit(action) {
    if (busy) return;
    busy = true;
    try {
        await action();
        decorate();
    } catch (error) {
        toastr.error(error.message);
    } finally {
        busy = false;
    }
}

async function showTools(target, group) {
    const toolbar = target.parentNode;
    const opened = target.getAttribute('aria-pressed') === 'true';
    closeEditor();
    if (opened && !group) return;
    target.setAttribute('aria-pressed', 'true');
    const { openEditor } = await import('./editor.js');
    if (target.getAttribute('aria-pressed') === 'true') openEditor(toolbar, target.id === 'vp-classify', closeEditor, edit, group);
}

function closeEditor() {
    const toolbar = document.getElementById('vp-tools');
    toolbar.parentNode.querySelector('#vp-work')?.remove();
    toolbar.parentNode.classList.remove('vp-editing');
    toolbar.querySelectorAll('button').forEach(b => b.setAttribute('aria-pressed','false'));
}

export function initPresetEditor() {
    if (document.getElementById('vp-open')) return;
    const ctx = context();
    const select = document.getElementById('settings_preset_openai');
    if (!select || !ctx.getPresetManager('openai')) return;
    async function open() {
        try {
            const { show } = await import('./panel.js');
            await show(refreshFolders, decorate);
        } catch (error) {
            console.error('[Veridis Presets]', error);
            toastr.error('预设分类打开失败，请检查扩展文件。');
        }
    }
    const button = document.createElement('button');
    button.type = 'button';
    button.id = 'vp-open';
    button.className = 'menu_button';
    button.title = '预设分类';
    button.setAttribute('aria-label', button.title);
    button.innerHTML = '<i class="fa-solid fa-folder-tree" aria-hidden="true"></i>';
    button.onclick = open;
    document.getElementById('update_oai_preset').before(button);

    const toolbar = document.createElement('div');
    toolbar.id = 'vp-tools';
    toolbar.innerHTML = '<button type="button" class="menu_button" id="vp-classify">条目分组</button><button type="button" class="menu_button" id="vp-transfer">预设转移</button>';
    const editor = document.getElementById('completion_prompt_manager');
    editor.before(toolbar);
    toolbar.onclick = event => {
        const target = event.target.closest('button');
        if (target) showTools(target);
    };

    picker = new MutationObserver(refreshFolders);
    refreshFolders();
    const panel = document.getElementById('completion_prompt_manager');
    panel.addEventListener('click', event => {
        const row = event.target.closest('.prompt-manager-toggle-action')?.closest('li[data-pm-identifier]');
        if (row) void forgetPausedEntry(current(), row.dataset.pmIdentifier).catch(e => toastr.error(e.message));
    }, true);
    let pending;
    function schedule() {
        if (!pending) pending = requestAnimationFrame(() => { pending = 0; decorate(); });
    }
    // PromptManager replaces rows, but token-only previews need no regrouping.
    new MutationObserver(records => {
        for (const record of records) {
            if (record.target.id === 'completion_prompt_manager_list') {
                if ([...record.addedNodes].some(n => n.dataset?.pmIdentifier)
                    || [...record.removedNodes].some(n => n.classList?.contains('vp-fold') && !n.isConnected)) return schedule();
            } else if (record.target === panel || [...record.addedNodes].some(n => n.id === 'completion_prompt_manager_list')) return schedule();
        }
    }).observe(panel, { childList: true, subtree: true });
    ctx.eventSource.on(ctx.eventTypes.OAI_PRESET_CHANGED_AFTER, () => {
        closeEditor();
        syncActiveGroups();
        schedule();
    });
    syncActiveGroups();
    schedule();
}

// Keep jQuery UI's handle, touch support and auto-scroll. Stable rows let a
// collapsed header be a real drop target even when the DOM order is unchanged.
export function beginRuleDrag(list, ui) {
    if (!list.querySelector('.vp-fold')) return null;
    const name = current();
    const item = ui.item[0];
    const id = item.dataset.pmIdentifier;
    const previous = item.previousElementSibling;
    const groups = entryGroups(view(name));
    const membership = new Map();
    for (const group of groups) for (const member of group.memberIdentifiers ?? []) membership.set(member, group.id);
    list.classList.add('vp-sorting');
    item.classList.add('vp-origin');
    ui.helper.css('pointer-events', 'none');
    let hit, drop;
    function clear() {
        hit?.removeAttribute('data-vp-drop');
        hit = drop = null;
    }
    function track(event) {
        clear();
        const x = event.pageX - window.scrollX, y = event.pageY - window.scrollY;
        const row = document.elementFromPoint(x, y)?.closest('li[data-pm-identifier], .vp-fold, .completion_prompt_manager_list_head');
        if (!row || row === item || row.parentElement !== list) return;
        if (row.classList.contains('completion_prompt_manager_list_head')) {
            hit = row;
            hit.dataset.vpDrop = 'inside';
            drop = { position: 'start', groupId: null };
            return;
        }
        const rect = row.getBoundingClientRect();
        const header = row.classList.contains('vp-fold');
        const groupId = header ? row.dataset.group : membership.get(row.dataset.pmIdentifier);
        let targetIdentifier = row.dataset.pmIdentifier;
        let position = y < rect.top + rect.height / 2 ? 'before' : 'after';
        if (header) {
            const peers = groups.find(g => g.id === groupId)?.memberIdentifiers.filter(key => key !== id);
            if (!peers?.length) return;
            targetIdentifier = peers.at(-1);
            position = 'after';
        }
        hit = row;
        hit.dataset.vpDrop = header ? 'inside' : position;
        drop = { groupId, targetIdentifier, position };
    }
    function finish() {
        const destination = drop;
        clear();
        list.classList.remove('vp-sorting');
        item.classList.remove('vp-origin');
        if (item.parentElement !== list || current() !== name) return;
        if (previous?.parentElement === list && item.previousElementSibling !== previous) previous.after(item);
        if (destination) edit(() => moveRule(name, id, destination));
    }
    return { track, finish };
}
