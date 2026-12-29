import { assignPresets, renamePresetGroup } from './groups.js';
import { placePreset, presetFolderOrder } from './folder-order.js';
import { current, names, folders, saveFolders } from './store.js';

const markup = `
<header>
    <strong>预设分类</strong>
    <button type="button" id="vp-close" class="menu_button" aria-label="关闭">×</button>
</header>
<div class="vp-bar">
    <input type="search" id="vp-query" class="text_pole" placeholder="搜索预设或分类" aria-label="搜索预设或分类">
    <button type="button" id="vp-all" class="menu_button">全选</button>
</div>
<div id="vp-items"></div>
<footer>
    <div class="vp-bar">
        <input id="vp-folder" class="text_pole" type="text" list="vp-options" placeholder="输入或选择分类" autocomplete="off" aria-label="分类名">
        <datalist id="vp-options"></datalist>
        <button type="button" id="vp-ungroup" class="menu_button">移出分类</button>
        <button type="button" id="vp-apply" class="menu_button">归入</button>
    </div>
    <div class="vp-bar">
        <span id="vp-count">已选 0</span>
        <output id="vp-status" role="status"></output>
    </div>
</footer>`;

function node(tag, text, className) {
    const element = document.createElement(tag);
    if (text !== undefined) element.textContent = text;
    if (className) element.className = className;
    return element;
}

export async function show(refreshFolders, _decorate) {
    if (document.getElementById('vp-panel')) return;
    const dialog = node('dialog');
    dialog.id = 'vp-panel';
    dialog.setAttribute('aria-label', '预设分类');
    dialog.innerHTML = markup;
    (document.getElementById('left-nav-panel') ?? document.body).append(dialog);
    const $ = id => dialog.querySelector('#vp-' + id);
    const list = $('items');
    const chosen = new Set();
    let rows = [], sections = [], drag;
    const status = (message, error = false) => {
        $('status').textContent = message;
        $('status').classList.toggle('vp-folder-error', error);
    };

    function refreshSelection() {
        $('count').textContent = '已选 ' + chosen.size;
        $('apply').disabled = !chosen.size || !$('folder').value.trim();
        $('ungroup').disabled = !chosen.size;
        const shown = rows.filter(row => !row.element.hidden);
        $('all').disabled = !shown.length;
        $('all').textContent = shown.length && shown.every(row => chosen.has(row.name)) ? '取消全选' : '全选';
        for (const section of sections) {
            const visible = section.rows.filter(row => !row.element.hidden);
            const count = visible.filter(row => chosen.has(row.name)).length;
            section.checkbox.checked = count > 0 && count === visible.length;
            section.checkbox.indeterminate = count > 0 && count < visible.length;
        }
    }

    function selectRows(selected, enabled) {
        for (const row of selected) {
            row.checkbox.checked = enabled;
            if (enabled) chosen.add(row.name);
            else chosen.delete(row.name);
        }
        refreshSelection();
    }

    function filter() {
        const query = $('query').value.trim().toLowerCase();
        for (const row of rows) {
            row.element.hidden = !row.name.toLowerCase().includes(query) && !row.group.toLowerCase().includes(query);
        }
        for (const section of sections) {
            section.element.hidden = !section.rows.some(row => !row.element.hidden);
            section.element.open = !!query || !section.collapsed;
        }
        refreshSelection();
    }

    function draw() {
        const data = folders();
        const existing = new Set(names());
        const active = current();
        const content = document.createDocumentFragment();
        const previousScroll = list.scrollTop;
        rows = [];
        sections = [];

        function presetRow(name, group = '') {
            const element = node('div', undefined, 'vp-item');
            element.dataset.vpId = name;
            element.dataset.vpFolder = group;
            const label = node('label');
            const checkbox = node('input');
            checkbox.type = 'checkbox';
            checkbox.checked = chosen.has(name);
            label.append(checkbox, node('span', name));
            if (name === active) label.append(node('small', '使用中'));
            const grip = node('span', undefined, 'vp-folder-grip');
            grip.title = '拖动以调整分类或顺序';
            grip.setAttribute('aria-hidden', 'true');
            grip.innerHTML = '<i class="fa-solid fa-grip-vertical"></i>';
            element.append(grip, label);
            const row = { name, group, element, checkbox };
            rows.push(row);
            checkbox.onchange = () => selectRows([row], checkbox.checked);
            return row;
        }

        const edge = (side, title) => {
            const element = node('div', title, 'vp-folder-root-edge');
            element.dataset.vpRootEdge = side;
            return element;
        };
        content.append(edge('start', '未分组开头'));
        for (const token of presetFolderOrder(data, [...existing])) {
            const name = token.slice(2);
            if (token.startsWith('p:')) {
                if (existing.has(name)) content.append(presetRow(name).element);
                continue;
            }
            const members = data.groups[name].filter(preset => existing.has(preset));
            if (!members.length) continue;
            const details = node('details');
            const summary = node('summary');
            summary.dataset.vpDropGroup = name;
            const checkbox = node('input');
            checkbox.type = 'checkbox';
            checkbox.setAttribute('aria-label', '选择整组 ' + name);
            summary.append(checkbox, node('span', name), node('small', members.length));
            const section = {
                element: details, checkbox, rows: members.map(preset => presetRow(preset, name)),
                collapsed: Object.hasOwn(data.collapsed, name) && data.collapsed[name],
            };
            sections.push(section);
            checkbox.onchange = () => selectRows(section.rows.filter(row => !row.element.hidden), checkbox.checked);
            summary.onclick = event => {
                if (event.target === checkbox) return;
                event.preventDefault();
                details.open = !details.open;
                if (!$('query').value.trim()) {
                    section.collapsed = !details.open;
                    const next = folders();
                    next.collapsed = { ...next.collapsed, [name]: section.collapsed };
                    saveFolders(next);
                }
            };
            details.append(summary, ...section.rows.map(row => row.element));
            content.append(details);
        }
        content.append(edge('end', '未分组末尾'));
        list.replaceChildren(content);
        $('options').replaceChildren(...Object.keys(data.groups).map(name => new Option(name, name)));
        filter();
        list.scrollTop = previousScroll;
    }

    function commit(next, message) {
        try {
            saveFolders(next);
            refreshFolders();
            draw();
            status(message);
        } catch (error) {
            status(error.message || '未能保存，请重试。', true);
        }
    }

    function assign(group) {
        if (!chosen.size) return;
        const previous = folders();
        const entire = Object.entries(previous.groups).find(([, members]) =>
            members.length === chosen.size && members.every(name => chosen.has(name)));
        const next = entire && (!group || !Object.hasOwn(previous.groups, group))
            ? renamePresetGroup(previous, entire[0], group)
            : assignPresets(previous, [...chosen], group);
        chosen.clear();
        $('folder').value = '';
        commit(next, group ? '已归入「' + group + '」' : '已移出分类');
    }

    function dropAt(x, y) {
        const target = document.elementFromPoint(x, y)?.closest('[data-vp-id],[data-vp-drop-group],[data-vp-root-edge]');
        if (!target || !list.contains(target)) return;
        const { vpId, vpFolder, vpDropGroup, vpRootEdge } = target.dataset;
        if (vpId === drag.name) return;
        const rect = target.getBoundingClientRect();
        const offset = (y - rect.top) / rect.height;
        if (vpId !== undefined) {
            const side = offset < .5 ? 'before' : 'after';
            return { target, mark: side, place: { group: vpFolder, reference: vpFolder ? vpId : 'p:' + vpId, side } };
        }
        if (vpRootEdge !== undefined) {
            return { target, mark: 'inside', place: { side: vpRootEdge === 'start' ? 'before' : 'after' } };
        }
        if (offset < .17 || offset > .83) {
            const side = offset < .17 ? 'before' : 'after';
            return { target, mark: side, place: { reference: 'g:' + vpDropGroup, side } };
        }
        return { target, mark: 'inside', place: { group: vpDropGroup, side: 'after' } };
    }

    function highlight(drop) {
        if (drag.drop?.target === drop?.target && drag.drop?.mark === drop?.mark) return;
        drag.drop?.target.removeAttribute('data-vp-landing');
        drag.drop = drop;
        if (drop) drop.target.dataset.vpLanding = drop.mark;
    }

    function scrollDuringDrag() {
        drag.frame = 0;
        const rect = list.getBoundingClientRect();
        if (drag.x < rect.left || drag.x > rect.right || drag.y < rect.top || drag.y > rect.bottom) return;
        const edge = Math.min(45, rect.height / 4);
        const step = Math.max(0, drag.y - rect.bottom + edge) - Math.max(0, rect.top + edge - drag.y);
        if (!step) return;
        const before = list.scrollTop;
        list.scrollTop += Math.round(step / 4) || Math.sign(step);
        if (list.scrollTop === before) return;
        highlight(dropAt(drag.x, drag.y));
        drag.frame = requestAnimationFrame(scrollDuringDrag);
    }

    function endDrag(event) {
        if (!drag || (event && event.pointerId !== drag.pointerId)) return;
        const drop = event?.type === 'pointerup' && drag.started && dropAt(event.clientX, event.clientY);
        const { name, row, pointerId, frame } = drag;
        highlight();
        drag = undefined;
        if (frame) cancelAnimationFrame(frame);
        row.removeAttribute('data-vp-dragging');
        if (list.hasPointerCapture(pointerId)) list.releasePointerCapture(pointerId);
        if (!drop) return;
        const next = placePreset(folders(), names(), name, drop.place);
        if (!next) return;
        const group = drop.place.group;
        if (group) next.collapsed = { ...next.collapsed, [group]: false };
        commit(next, group ? '已移动到「' + group + '」' : '已调整未分组顺序');
        rows.find(item => item.name === name)?.element.scrollIntoView({ block: 'nearest' });
    }

    list.addEventListener('pointerdown', event => {
        if (drag || !event.isPrimary || event.button !== 0 || !event.target.closest('.vp-folder-grip')) return;
        const row = event.target.closest('[data-vp-id]');
        const { clientX: x, clientY: y, pointerId } = event;
        drag = { name: row.dataset.vpId, row, x, y, pointerId };
        list.setPointerCapture(pointerId);
        event.preventDefault();
    });
    list.addEventListener('pointermove', event => {
        if (!drag || event.pointerId !== drag.pointerId) return;
        const { clientX: x, clientY: y } = event;
        if (!drag.started && Math.hypot(x - drag.x, y - drag.y) < 6) return;
        drag.started = true;
        drag.row.dataset.vpDragging = '';
        Object.assign(drag, { x, y });
        highlight(dropAt(x, y));
        if (!drag.frame) scrollDuringDrag();
    });
    for (const type of ['pointerup', 'pointercancel', 'lostpointercapture']) list.addEventListener(type, endDrag);

    $('close').onclick = () => dialog.close();
    dialog.onclose = () => { endDrag(); dialog.remove(); };
    dialog.addEventListener('keydown', event => {
        event.stopPropagation();
        if (event.key === 'Escape' && drag) {
            event.preventDefault();
            endDrag();
        }
    });
    $('query').oninput = filter;
    $('folder').oninput = refreshSelection;
    $('folder').onkeydown = event => { if (event.key === 'Enter' && !event.isComposing) $('apply').click(); };
    $('all').onclick = () => {
        const visible = rows.filter(row => !row.element.hidden);
        selectRows(visible, visible.some(row => !chosen.has(row.name)));
    };
    $('apply').onclick = () => assign($('folder').value.trim());
    $('ungroup').onclick = () => assign('');
    draw();
    dialog.showModal();
}
