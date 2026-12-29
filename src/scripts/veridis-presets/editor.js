import { current, names, load, view, entryGroups, classifyEntries, send } from './store.js';
import { orderedEntries } from './transfer.js';

function element(tag, text, cls) {
    const el = document.createElement(tag);
    if (cls) el.className = cls;
    if (text) el.textContent = text;
    if (tag === 'button') el.type = 'button';
    return el;
}

// Only the insertion picker is transient. The host keeps its active prompt manager.
export function openEditor(toolbar, classify, close, edit, outgoing) {
    const active = current();
    let to = active;
    const work = element('section');
    work.id = 'vp-work';
    work.innerHTML = `
        <div class="vp-source">
            <div class="vp-line"><strong>选择来源</strong><select aria-label="来源预设"></select></div>
            <input class="text_pole" type="search" placeholder="搜索条目、分组或正文" aria-label="搜索条目">
            <div class="vp-scroll"></div>
            <div class="vp-line vp-actions"><input class="text_pole" placeholder="新组名或已有分组" list="vp-groups"><datalist id="vp-groups"></datalist>
                <button type="button" class="menu_button" id="vp-unassign">移出组</button>
                <button type="button" class="menu_button" id="vp-next"></button>
            </div>
        </div>
        <div class="vp-target">
            <div class="vp-line"><button type="button" class="menu_button" id="vp-back">‹ 来源</button><strong></strong></div>
            <small aria-live="polite"></small>
            <div class="vp-scroll"></div>
        </div>`;
    toolbar.after(work);
    toolbar.parentNode.classList.add('vp-editing');
    const find = selector => work.querySelector(selector);
    const picker = find('select');
    const query = find('input[type=search]');
    const source = find('.vp-source .vp-scroll');
    const target = find('.vp-target .vp-scroll');
    const info = find('small');
    const groupInput = find('input[list]');
    const next = find('#vp-next');
    const unassign = find('#vp-unassign');
    const narrow = matchMedia('(max-width: 760px)');
    const selected = new Set();
    const mark = element('button', '＋ 插入这里', 'vp-insert');
    let sourceGroup, destination, from, sourcePreset, entries, dragged;
    const title = find('.vp-source strong');
    title.textContent = classify ? '整理条目' : '选择来源';
    find('.vp-target strong').textContent = '当前预设 · ' + to;
    work.classList.toggle('vp-classifying', classify);
    groupInput.hidden = unassign.hidden = !classify;
    picker.hidden = classify;
    for (const name of (classify ? [to] : names().filter(name => name !== to))) picker.add(new Option(name, name));
    for (const group of entryGroups(view(to))) find('datalist').append(new Option(group.name, group.name));
    function update() {
        mark.remove();
        destination = null;
        next.disabled = !selected.size || (classify && !groupInput.value.trim());
        unassign.disabled = !selected.size;
        next.textContent = (classify ? '归入' : '选择插入位置') + (selected.size ? ' (' + selected.size + ')' : '');
        info.textContent = sourceGroup ? '复制整组 · ' + sourceGroup.name
            : selected.size ? '已选 ' + selected.size + ' 条 · 点选插入位置' : '拖入条目，或先勾选再点目标位置';
    }
    function showTarget() {
        work.classList.add('vp-picking');
        target.scrollTop = 0;
    }
    function finish() {
        if (!work.isConnected) return;
        close();
        const origin = outgoing && Array.from(document.querySelectorAll('.vp-fold')).find(row => row.dataset.group === outgoing.id);
        (origin || toolbar).scrollIntoView({block:'nearest'});
    }
    function classifyAs(group) {
        edit(async () => {
            await classifyEntries(to, [...selected], group);
            finish();
        });
    }
    next.onclick = () => classify ? classifyAs(groupInput.value.trim()) : showTarget();
    unassign.onclick = () => classifyAs('');
    groupInput.oninput = update;
    find('#vp-back').onclick = () => work.classList.remove('vp-picking');
    async function insert() {
        if (!destination || !selected.size || current() !== active || !work.isConnected) return;
        const options = { ...destination, sourceGroupId: sourceGroup?.id };
        await edit(async () => {
            const result = await send(from, to, [...selected], options);
            if (result.skipped.length) toastr.info('已跳过 ' + result.skipped.length + ' 个相同条目');
            finish();
        });
    }
    mark.onclick = insert;
    function choose(row, options, before = false) {
        if (!selected.size) return;
        destination = options;
        if (before) row.before(mark);
        else row.after(mark);
        if (!dragged) mark.scrollIntoView({ block:'nearest' });
    }
    function spot(row, options) {
        row.onclick = () => choose(row, options);
        row.ondragover = event => {
            if (!dragged) return;
            event.preventDefault();
            const before = row.dataset.id && event.clientY < row.getBoundingClientRect().top + row.offsetHeight / 2;
            choose(row, before ? { ...options, position:'before' } : options, before);
        };
    }
    function renderTarget() {
        const preset = view(to);
        const membership = new Map();
        for (const group of entryGroups(preset)) {
            for (const id of group.memberIdentifiers ?? []) membership.set(id, group);
        }
        const fragment = document.createDocumentFragment();
        function heading(text, options, group) {
            const header = element('button', text, 'vp-anchor');
            if (group) header.dataset.group = group.id;
            spot(header, options);
            fragment.append(header);
        }
        heading('预设开头', { position:'start', targetGroupId:null });
        let previous;
        for (const entry of orderedEntries(preset)) {
            if (!entry.inOrder) continue;
            const group = membership.get(entry.identifier);
            const anchor = { targetIdentifier:entry.identifier, targetGroupId:group?.id ?? null };
            if (group !== previous) heading(group ? group.name + ' · ' + group.memberIdentifiers.length : '未分类', { ...anchor, position:'before' }, group);
            previous = group;
            const row = element('button', entry.name, 'vp-entry');
            row.dataset.id = entry.identifier;
            row.append(element('small', entry.enabled ? '开' : '关'));
            spot(row, { ...anchor, position:'after' });
            fragment.append(row);
        }
        heading('预设末尾', { position:'end', targetGroupId:null });
        target.replaceChildren(fragment);
    }
    target.ondragover = e => { if (dragged) e.preventDefault(); };
    target.ondrop = e => {
        if (!dragged || !e.target.closest('.vp-entry,.vp-anchor,.vp-insert')) return;
        e.preventDefault();
        insert();
    };
    function syncChecks() {
        for (const box of source.querySelectorAll('input')) box.checked = selected.has(box.value);
        update();
    }
    function renderSource() {
        if (!sourcePreset) return;
        const groups = entryGroups(sourcePreset);
        const byId = new Map(entries.map(e => [e.identifier, e]));
        const term = query.value.trim().toLowerCase();
        const fragment = document.createDocumentFragment();
        function section(group, items) {
            if (!items.length) return;
            const name = group?.name ?? '未分类';
            const rows = !term || name.toLowerCase().includes(term) ? items :
                items.filter(e => e.name.toLowerCase().includes(term) || String(e.prompt.content).toLowerCase().includes(term));
            if (!rows.length) return;
            const block = element('details');
            block.open = !!term || !fragment.childElementCount;
            const heading = element('summary', name + ' · ' + rows.length);
            if (group && !classify) {
                const arrow = element('button', '→', 'vp-copy-group');
                arrow.title = '复制整组到当前预设';
                if (narrow.matches) arrow.textContent = '→ 整组';
                arrow.setAttribute('aria-label', arrow.title);
                arrow.dataset.group = group.id;
                arrow.onclick = e => {
                    e.preventDefault();
                    selected.clear();
                    for (const item of items) selected.add(item.identifier);
                    sourceGroup = group;
                    syncChecks();
                    if (narrow.matches) showTarget();
                    else {
                        destination = { position:'end' };
                        insert();
                    }
                };
                heading.append(arrow);
            }
            block.append(heading);
            for (const entry of rows) {
                const label = element('label', '', 'vp-entry');
                const box = element('input');
                box.type = 'checkbox';
                box.checked = selected.has(entry.identifier);
                box.value = label.dataset.id = entry.identifier;
                box.onchange = () => {
                    sourceGroup = undefined;
                    if (box.checked) selected.add(box.value);
                    else selected.delete(box.value);
                    update();
                };
                label.append(box, element('span', entry.name), element('small', entry.enabled ? '开' : '关'));
                if (!classify) {
                    label.draggable = true;
                    label.ondragstart = e => {
                        dragged = entry.identifier;
                        e.dataTransfer.setData('text/plain', entry.name);
                        e.dataTransfer.effectAllowed = 'copy';
                        sourceGroup = undefined;
                        if (!selected.has(dragged)) {
                            selected.clear();
                            selected.add(dragged);
                        }
                        syncChecks();
                        work.classList.add('vp-dragging');
                    };
                    label.ondragend = () => { dragged = null; work.classList.remove('vp-dragging'); };
                }
                block.append(label);
            }
            fragment.append(block);
        }
        for (const group of groups) {
            const items = (group.memberIdentifiers ?? []).map(id => byId.get(id)).filter(Boolean);
            section(group, items);
            for (const item of items) byId.delete(item.identifier);
        }
        section(null, [...byId.values()]);
        source.replaceChildren(fragment.childElementCount ? fragment : '没有匹配的条目');
    }
    // A group header already specifies the source. Reuse the same target
    // renderer and insertion action without selecting the other host preset.
    if (outgoing) {
        work.classList.add('vp-outgoing');
        from = active;
        sourceGroup = outgoing;
        title.textContent = '目标预设';
        picker.setAttribute('aria-label', '目标预设');
        query.hidden = true;
        find('#vp-back').textContent = '‹ 目标';
        const groupIds = new Set(outgoing.memberIdentifiers);
        source.append(element('strong', '复制整组 · ' + outgoing.name, 'vp-summary'));
        const rows = new Map(orderedEntries(view(active)).map(entry => [entry.identifier, entry]));
        for (const id of groupIds) {
            const entry = rows.get(id);
            if (!entry) continue;
            selected.add(id);
            const item = element('div', entry.name, 'vp-entry');
            item.append(element('small', entry.enabled ? '开' : '关'));
            source.append(item);
        }
        picker.onchange = async () => {
            const name = to = picker.value;
            update();
            next.disabled = true;
            find('.vp-target strong').textContent = name ? '插入到 · ' + name : '没有其他预设';
            if (!name) { source.prepend(element('p','没有其他可用预设')); return; }
            target.textContent = '读取中…';
            try {
                await load(name);
                if (to !== name || !work.isConnected) return;
                renderTarget();
                target.scrollTop = 0;
                next.disabled = !selected.size;
            } catch (error) {
                if (to === name) target.textContent = error.message;
            }
        };
        picker.onchange();
        toolbar.scrollIntoView({block:'start'});
        return;
    }
    picker.onchange = async () => {
        const name = from = picker.value;
        sourcePreset = sourceGroup = undefined;
        selected.clear();
        query.value = '';
        update();
        if (!name) { source.textContent = '没有其他可用预设'; return; }
        source.textContent = '读取中…';
        try {
            await load(name);
            if (from !== name || !work.isConnected) return;
            sourcePreset = view(name);
            entries = orderedEntries(sourcePreset);
            renderSource();
        } catch (error) {
            if (from === name) source.textContent = error.message;
        }
    };
    query.oninput = renderSource;
    if (!classify) renderTarget();
    picker.onchange();
    toolbar.scrollIntoView({block:'start'});
}
