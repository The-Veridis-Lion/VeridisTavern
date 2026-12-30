(() => {
    const get = id => document.getElementById(id);
    const zh = navigator.language.toLowerCase().startsWith('zh');
    const text = (cn, en) => zh ? cn : en;
    document.documentElement.lang = zh ? 'zh-CN' : 'en';
    const grantMeta = document.querySelector('meta[name="vt-key-grant"]');
    const grant = grantMeta.content;
    grantMeta.remove();
    const key = location.hash.slice(1);
    const provider = key.replace(/^api_key_/, '').replaceAll('_', ' ').toUpperCase();
    const heading = get('key-heading');
    const list = get('key-list');
    const form = get('key-form');
    const label = get('key-label');
    const value = get('key-value');
    const status = get('key-status');
    const add = get('key-add');
    const save = get('key-save');
    const cancel = get('key-cancel');
    let action;
    let busy = false;
    heading.textContent = text('API 密钥', 'API Keys') + (provider ? ' · ' + provider : '');
    get('key-instructions').textContent = text('在此管理电脑上的密钥。完成后关闭此页，回到酒馆。', 'Manage the keys stored on your computer. Close this page to return to Tavern.');
    get('key-label-title').textContent = text('名称', 'Label');
    get('key-value-title').textContent = text('新密钥', 'New API key');
    add.textContent = text('新增密钥', 'Add key');
    cancel.textContent = text('取消', 'Cancel');
    get('key-delete-warning').textContent = text('确定删除这个密钥吗？', 'Delete this key?');

    async function send(change) {
        if (busy) return;
        busy = true;
        add.disabled = save.disabled = true;
        status.textContent = '';
        try {
            const response = await fetch('/key-manager/api', {
                method: 'POST', mode: 'same-origin', cache: 'no-store',
                headers: { 'Content-Type': 'application/json', 'X-VT-CSRF': grant },
                body: JSON.stringify({ key, ...change }),
            });
            if (!response.ok) {
                status.textContent = response.status === 403
                    ? text('管理权限已失效。请回到酒馆，从密钥按钮重新打开。', 'Access expired. Reopen key management from Tavern.')
                    : text('操作未确认。请重新打开此页核对。', 'Operation could not be confirmed. Reopen this page to check.');
                return;
            }
            const { keys } = await response.json();
            render(keys);
            form.hidden = true;
            action = null;
            status.textContent = change.action === 'list' ? '' : text('已保存到电脑。返回酒馆并取回电脑控制，确认模型连接后再接管。', 'Saved on the computer. Return control, confirm the desktop model connection and reconnect.');
        } catch {
            status.textContent = text('无法连接电脑。', 'Could not connect to the computer.');
        } finally {
            busy = false;
            add.disabled = save.disabled = false;
        }
    }

    function edit(kind, entry) {
        action = { action: kind, ...(entry && { id: entry.id }) };
        label.value = kind === 'rename' ? entry.label : '';
        value.value = '';
        get('key-label-field').hidden = !['add', 'rename'].includes(kind);
        get('key-value-field').hidden = !['add', 'replace'].includes(kind);
        get('key-delete-warning').hidden = kind !== 'delete';
        label.required = kind === 'rename';
        value.required = kind === 'add' || kind === 'replace';
        save.textContent = kind === 'delete' ? text('删除', 'Delete') : text('保存', 'Save');
        form.hidden = false;
        (value.required ? value : label.required ? label : save).focus();
    }

    function render(keys) {
        list.replaceChildren();
        if (!keys.length) {
            const empty = document.createElement('li');
            empty.textContent = text('还没有密钥', 'No keys saved');
            list.append(empty);
        }
        for (const entry of keys) {
            const row = document.createElement('li');
            row.dataset.keyId = entry.id;
            const details = document.createElement('strong');
            details.textContent = [entry.label || text('未命名', 'Unnamed'), entry.configured ? '••••' : text('空值', 'Empty'), entry.active ? text('当前选用', 'Active') : ''].filter(Boolean).join(' · ');
            const controls = document.createElement('div');
            for (const [kind, caption] of [
                ['select', text('选用', 'Select')], ['replace', text('更新', 'Update')],
                ['rename', text('改名', 'Rename')], ['delete', text('删除', 'Delete')],
            ]) {
                if (kind === 'select' && (entry.active || !entry.configured)) continue;
                const button = document.createElement('button');
                button.type = 'button';
                button.dataset.action = kind;
                button.textContent = caption;
                button.addEventListener('click', event => {
                    if (!event.isTrusted || busy) return;
                    if (kind === 'select') void send({ action: kind, id: entry.id });
                    else edit(kind, entry);
                });
                controls.append(button);
            }
            row.append(details, controls);
            list.append(row);
        }
    }

    add.addEventListener('click', event => { if (event.isTrusted) edit('add'); });
    cancel.addEventListener('click', () => { form.hidden = true; value.value = ''; action = null; });
    form.addEventListener('submit', event => {
        event.preventDefault();
        if (!event.isTrusted || !action || busy) return;
        const change = { ...action };
        if (['add', 'rename'].includes(action.action)) change.label = label.value.trim();
        if (value.required) change.value = value.value.trim();
        value.value = '';
        void send(change);
    });
    if (window.opener || !/^api_key_[a-z0-9_]+$/.test(key)) {
        add.hidden = true;
        status.textContent = text('请从酒馆的密钥按钮打开此页。', 'Open this page from Tavern’s key button.');
        return;
    }
    void send({ action: 'list' });
})();
