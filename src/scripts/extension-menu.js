const OTHER = 'other';
const PINNED = 'pinned';
const GROUP_PREFIX = 'group:';
const defaultPreferences = {};
let uninstall;
let activePreferences;

function menuLabels() {
    const chinese = document.documentElement.lang.toLowerCase().startsWith('zh');
    return chinese ? {
        other: '其他菜单项',
        pinned: '常用（置顶）',
        organize: '整理菜单',
        steady: '阅读时保持位置',
        defaultState: '分组默认状态',
        expanded: '展开',
        collapsed: '收起',
        name: '新分组名称',
        add: '添加分组',
        clean: '移除空分组',
        category: '分组',
    } : {
        other: 'Other menu items',
        pinned: 'Favorites (pinned)',
        organize: 'Organize menu',
        steady: 'Keep reading position',
        defaultState: 'Default group state',
        expanded: 'Expanded',
        collapsed: 'Collapsed',
        name: 'New group name',
        add: 'Add group',
        clean: 'Remove empty groups',
        category: 'Group',
    };
}

function button(label, className, iconName) {
    const control = document.createElement('button');
    control.type = 'button';
    control.className = className;
    if (iconName) {
        const icon = document.createElement('i');
        icon.className = `fa-solid ${iconName} extensionsMenuExtensionButton`;
        icon.setAttribute('aria-hidden', 'true');
        control.append(icon);
    }
    control.append(label);
    return control;
}

function listMenuItems(menu) {
    const items = [];
    const seen = new Map();
    for (const child of menu.children) {
        if (child.matches('.vt-extension-menu-control, [hidden]') || child.style.display === 'none') continue;
        const isContainer = child.classList.contains('extension_container');
        const candidates = isContainer ? child.children : [child];
        for (const element of candidates) {
            if (!element.matches('button, a, div, [role="button"]')
                || element.hidden || element.style.display === 'none') continue;
            const text = element.textContent.trim().replace(/\s+/g, ' ');
            const label = element.getAttribute('aria-label') || text || element.title || element.id;
            if (!label) continue;
            const identity = element.id
                ? `id:${element.id}`
                : JSON.stringify([isContainer ? child.id : '', element.dataset.i18n || element.title || label]);
            const occurrence = seen.get(identity) || 0;
            seen.set(identity, occurrence + 1);
            items.push({ element, label, key: occurrence ? `${identity}:${occurrence}` : identity });
        }
    }
    return items;
}

function restoreItem(element) {
    element.classList.remove('vt-extension-menu-hidden', 'vt-extension-menu-assigned');
    element.style.removeProperty('--vt-extension-menu-order');
}

/** Preferences use the same group and item keys as the standalone Veridis Menu. */
export function setExtensionMenuEnabled(enabled, preferences = defaultPreferences, save = () => {}) {
    if (!enabled || activePreferences !== preferences) {
        uninstall?.();
        uninstall = undefined;
        activePreferences = undefined;
    }
    if (!enabled || uninstall) return;
    activePreferences = preferences;
    uninstall = installMenu(preferences, save);
}

function installMenu(preferences, save) {
    preferences.menuGroups ??= [];
    preferences.menuAssignments ??= {};
    preferences.menuCollapsed ??= {};

    let uninstallMenu;
    let currentMenu;
    const matchMenu = () => {
        const menu = document.getElementById('extensionsMenu');
        if (menu === currentMenu) return;
        uninstallMenu?.();
        currentMenu = menu;
        uninstallMenu = menu && enhanceMenu(menu, preferences, save);
    };
    const observer = new MutationObserver(matchMenu);
    observer.observe(document.body, { childList: true });
    matchMenu();
    return () => {
        observer.disconnect();
        uninstallMenu?.();
    };
}

function enhanceMenu(menu, preferences, save) {
    const labels = menuLabels();
    const headings = new Map();
    const assignmentRows = new Map();
    const toolbar = document.createElement('div');
    toolbar.className = 'vt-extension-menu-control vt-extension-menu-toolbar';
    const organize = button(labels.organize, 'list-group-item vt-extension-menu-organize', 'fa-list');
    organize.setAttribute('aria-controls', 'vt-extension-menu-editor');
    organize.setAttribute('aria-expanded', 'false');
    const editor = document.createElement('div');
    editor.className = 'vt-extension-menu-control vt-extension-menu-editor';
    editor.id = 'vt-extension-menu-editor';
    editor.hidden = true;

    const groupsBar = document.createElement('div');
    groupsBar.className = 'vt-extension-menu-editor-bar';
    const groupName = document.createElement('input');
    groupName.type = 'text';
    groupName.className = 'text_pole';
    groupName.maxLength = 30;
    groupName.placeholder = labels.name;
    groupName.setAttribute('aria-label', labels.name);
    const add = button(labels.add, 'menu_button');
    groupsBar.append(groupName, add);
    const assignments = document.createElement('div');
    const clean = button(labels.clean, 'menu_button vt-extension-menu-clean');
    const steadyLabel = document.createElement('label');
    steadyLabel.className = 'vt-extension-menu-steady';
    const steady = document.createElement('input');
    steady.type = 'checkbox';
    steady.id = 'vt-extension-menu-steady';
    steady.checked = preferences.steady !== false;
    steadyLabel.append(steady, labels.steady);
    const defaultState = document.createElement('label');
    defaultState.className = 'vt-extension-menu-editor-row';
    const defaultSelect = document.createElement('select');
    defaultSelect.id = 'vt-extension-menu-default';
    defaultSelect.className = 'text_pole';
    defaultSelect.add(new Option(labels.expanded, 'expanded'));
    defaultSelect.add(new Option(labels.collapsed, 'collapsed'));
    defaultSelect.value = preferences.menuDefaultCollapsed === true ? 'collapsed' : 'expanded';
    defaultState.append(labels.defaultState, defaultSelect);
    editor.append(steadyLabel, defaultState, groupsBar, assignments, clean);
    toolbar.append(organize);
    menu.prepend(toolbar, editor);
    menu.classList.add('vt-extension-menu');

    let items = [];
    let frame = 0;
    let scrollAnchor;

    function rememberScroll() {
        scrollAnchor = null;
        if (menu.scrollTop <= 0 || !menu.getClientRects().length) return;
        const { top, bottom } = menu.getBoundingClientRect();
        for (const { element } of items) {
            const row = element.getBoundingClientRect();
            if (!row.height || row.bottom <= top || row.top >= bottom) continue;
            const offset = row.top - top;
            if (!scrollAnchor || offset < scrollAnchor.offset) scrollAnchor = { element, offset };
        }
    }

    function setGroup(key, value) {
        if (value === OTHER) delete preferences.menuAssignments[key];
        else preferences.menuAssignments[key] = value;
    }

    function groupFor(key, groups) {
        const value = Object.hasOwn(preferences.menuAssignments, key) && preferences.menuAssignments[key];
        return value === PINNED || groups.includes(value) ? value : OTHER;
    }

    function isCollapsed(group) {
        return preferences.menuCollapsed[group] ?? (preferences.menuDefaultCollapsed === true);
    }

    function renderEditor(groups) {
        const activeKeys = new Set(items.map(item => item.key));
        for (const [key, row] of assignmentRows) {
            if (activeKeys.has(key)) continue;
            row.element.remove();
            assignmentRows.delete(key);
        }

        const options = [OTHER, PINNED, ...groups];
        const optionsKey = JSON.stringify(options);
        for (const item of items) {
            let row = assignmentRows.get(item.key);
            if (!row) {
                const element = document.createElement('label');
                element.className = 'vt-extension-menu-editor-row';
                const label = document.createElement('span');
                const select = document.createElement('select');
                select.className = 'text_pole';
                select.dataset.vtMenuItem = item.key;
                element.append(label, select);
                assignments.append(element);
                row = { element, label, select };
                assignmentRows.set(item.key, row);
            }
            if (row.label.textContent !== item.label) {
                row.label.textContent = item.label;
                row.select.setAttribute('aria-label', `${labels.category} · ${item.label}`);
            }
            if (row.optionsKey !== optionsKey) {
                row.select.replaceChildren(...options.map(value => new Option(
                    labels[value] ?? value.slice(GROUP_PREFIX.length), value)));
                row.optionsKey = optionsKey;
            }
            row.select.value = groupFor(item.key, groups);
        }
        const usedGroups = new Set(Object.values(preferences.menuAssignments));
        clean.hidden = groups.every(group => usedGroups.has(group));
    }

    function render() {
        const nextItems = listMenuItems(menu);
        const elements = new Set(nextItems.map(item => item.element));
        for (const { element } of items) {
            if (!elements.has(element)) restoreItem(element);
        }
        items = nextItems;
        toolbar.hidden = items.length === 0;

        const groups = preferences.menuGroups.map(name => GROUP_PREFIX + name);
        const visibleGroups = new Set();
        for (const { element, key } of items) {
            const group = groupFor(key, groups);
            element.classList.toggle('vt-extension-menu-hidden', group !== PINNED && isCollapsed(group));
            element.classList.toggle('vt-extension-menu-assigned', group !== OTHER);
            const order = group === PINNED ? '-2' : group === OTHER ? '' : String(2 + groups.indexOf(group) * 2);
            if (element.style.getPropertyValue('--vt-extension-menu-order') !== order) {
                if (order) element.style.setProperty('--vt-extension-menu-order', order);
                else element.style.removeProperty('--vt-extension-menu-order');
            }
            if (group !== PINNED) visibleGroups.add(group);
        }

        for (const [group, heading] of headings) {
            if (visibleGroups.has(group)) continue;
            heading.remove();
            headings.delete(group);
        }
        for (const group of visibleGroups) {
            let heading = headings.get(group);
            if (!heading) {
                const label = labels[group] ?? group.slice(GROUP_PREFIX.length);
                heading = button(label, 'vt-extension-menu-control list-group-item vt-extension-menu-group', 'fa-chevron-right');
                heading.dataset.vtMenuGroup = group;
                headings.set(group, heading);
                menu.append(heading);
            }
            const order = group === OTHER ? '-1' : String(1 + groups.indexOf(group) * 2);
            if (heading.style.order !== order) heading.style.order = order;
            const expanded = !isCollapsed(group);
            heading.setAttribute('aria-expanded', String(expanded));
            const icon = heading.firstElementChild;
            icon.classList.toggle('fa-chevron-down', expanded);
            icon.classList.toggle('fa-chevron-right', !expanded);
        }

        if (!editor.hidden) renderEditor(groups);
    }

    function addGroup() {
        const name = groupName.value.trim();
        if (!name) return;
        if (!preferences.menuGroups.includes(name)) {
            preferences.menuGroups.push(name);
            save();
        }
        groupName.value = '';
        render();
    }

    function removeEmptyGroups() {
        const usedGroups = new Set(Object.values(preferences.menuAssignments));
        preferences.menuGroups = preferences.menuGroups.filter(name => {
            const key = GROUP_PREFIX + name;
            if (usedGroups.has(key)) return true;
            delete preferences.menuCollapsed[key];
            return false;
        });
        save();
        render();
    }

    function onControlClick(event) {
        const control = event.target instanceof Element && event.target.closest('.vt-extension-menu-control');
        if (!control || control.parentElement !== menu) return;
        const target = event.target.closest('button');
        if (target === organize) {
            if (editor.hidden) editor.style.setProperty('--vt-extension-menu-left', Math.max(0, menu.getBoundingClientRect().left) + 'px');
            editor.hidden = !editor.hidden;
            organize.setAttribute('aria-expanded', String(!editor.hidden));
            render();
        } else if (target === add) {
            addGroup();
        } else if (target === clean) {
            removeEmptyGroups();
        } else if (target?.dataset.vtMenuGroup) {
            const group = target.dataset.vtMenuGroup;
            const offset = target.getBoundingClientRect().top - menu.getBoundingClientRect().top;
            preferences.menuCollapsed[group] = !isCollapsed(group);
            save();
            render();
            const current = target.getBoundingClientRect().top - menu.getBoundingClientRect().top;
            menu.scrollTop += current - offset;
            rememberScroll();
        }
    }

    function onChange(event) {
        const target = event.target;
        if (target === steady) {
            preferences.steady = steady.checked;
        } else if (target === defaultSelect) {
            preferences.menuDefaultCollapsed = defaultSelect.value === 'collapsed';
            // A new default applies to every group until it is toggled again.
            preferences.menuCollapsed = {};
        } else if (target instanceof HTMLSelectElement && target.dataset.vtMenuItem) {
            setGroup(target.dataset.vtMenuItem, target.value);
        } else {
            return;
        }
        save();
        render();
    }

    groupName.addEventListener('keydown', event => {
        if (event.key !== 'Enter' || event.isComposing) return;
        event.preventDefault();
        addGroup();
    });
    menu.addEventListener('click', onControlClick);
    editor.addEventListener('change', onChange);
    menu.addEventListener('scroll', rememberScroll, { passive: true });

    const observer = new MutationObserver(records => {
        const dirty = records.some(({ target, type, addedNodes, removedNodes }) => {
            if (target === menu) {
                return type === 'childList' && [...addedNodes, ...removedNodes].some(node =>
                    node instanceof HTMLElement && !node.classList.contains('vt-extension-menu-control'));
            }
            const element = target instanceof Element ? target : target.parentElement;
            return element && !element.closest('.vt-extension-menu-control');
        });
        if (!dirty || frame) return;
        frame = requestAnimationFrame(() => {
            frame = 0;
            render();
            if (scrollAnchor?.element.getClientRects().length && menu.contains(scrollAnchor.element)) {
                const current = scrollAnchor.element.getBoundingClientRect().top - menu.getBoundingClientRect().top;
                menu.scrollTop += current - scrollAnchor.offset;
            }
            rememberScroll();
        });
    });
    render();
    observer.observe(menu, {
        childList: true,
        subtree: true,
        characterData: true,
        attributes: true,
        attributeFilter: ['hidden', 'style', 'id', 'title', 'aria-label', 'data-i18n'],
    });

    return () => {
        observer.disconnect();
        cancelAnimationFrame(frame);
        menu.removeEventListener('click', onControlClick);
        editor.removeEventListener('change', onChange);
        menu.removeEventListener('scroll', rememberScroll);
        for (const { element } of items) restoreItem(element);
        for (const heading of headings.values()) heading.remove();
        toolbar.remove();
        editor.remove();
        menu.classList.remove('vt-extension-menu');
    };
}

// Use the visible block as the reference. A change in total height alone
// cannot tell us whether content grew above or below the reader.
export function watchReadingPosition(ctx) {
    const chat = document.getElementById('chat');
    if (!chat) return;
    const events = new AbortController();
    const options = { passive: true, signal: events.signal };
    const bottom = () => chat.scrollHeight - chat.clientHeight - chat.scrollTop < 5;
    let anchor, frame, gestureUntil = 0, changing = false;

    function reset() {
        anchor = undefined;
        changing = false;
        gestureUntil = 0;
    }

    function remember() {
        if (bottom() || ctx.powerUserSettings?.waifuMode) return reset();
        const box = chat.getBoundingClientRect();
        const x = box.left + box.width * 0.55;
        for (const offset of [28, 86, 154]) {
            const hit = document.elementsFromPoint(x, box.top + offset)
                .find(el => el.closest('#chat .mes'));
            if (!hit) continue;
            const row = hit.closest('.mes');
            const block = hit.closest('.mes_text > *') ?? row;
            anchor = {
                row, block, y: block.getBoundingClientRect().top - box.top,
                rowY: row.getBoundingClientRect().top - box.top,
                height: chat.scrollHeight, top: chat.scrollTop,
            };
            return;
        }
        reset();
    }

    function restore() {
        if (!anchor?.row.isConnected || ctx.powerUserSettings?.waifuMode) return reset();
        const block = anchor.block.isConnected ? anchor.block : anchor.row;
        const y = block === anchor.row ? anchor.rowY : anchor.y;
        const delta = block.getBoundingClientRect().top - chat.getBoundingClientRect().top - y;
        if (Math.abs(delta) >= 1) chat.scrollTop += delta;
        anchor.height = chat.scrollHeight;
        anchor.top = chat.scrollTop;
    }

    // A user gesture always takes priority, including inertial scrolling.
    function intent(event) {
        if (event.isTrusted) gestureUntil = performance.now() + 160;
    }
    function scrolling() { return performance.now() < gestureUntil; }
    for (const type of ['wheel', 'touchmove']) chat.addEventListener(type, intent, options);
    chat.addEventListener('pointerdown', e => { if (e.target === chat) intent(e); }, options);
    document.addEventListener('keydown', e => {
        if (['PageUp','PageDown','Home','End','ArrowUp','ArrowDown',' '].includes(e.key)
            && !e.target.closest('input,textarea,select,[contenteditable=true]')) intent(e);
    }, options);
    chat.addEventListener('scroll', () => {
        // Only an actual reading gesture can establish an anchor. Native follow
        // and layout-driven scroll events also fire while replies are growing.
        if (scrolling()) {
            remember();
            if (anchor) gestureUntil = performance.now() + 90;
            return;
        }
        if (!anchor || Math.abs(chat.scrollTop - anchor.top) < 1) return;
        if (changing || anchor.height !== chat.scrollHeight) restore();
        else reset();
    }, options);

    // Observer delivery is before paint. Preserve the position even when the
    // browser already applied some or all of its own scroll anchoring.
    const sizes = new ResizeObserver(() => {
        if (anchor && !scrolling()) restore();
    });
    for (const row of chat.querySelectorAll(':scope > .mes')) sizes.observe(row);
    const changes = new MutationObserver(records => {
        for (const record of records) {
            if (record.target !== chat) continue;
            for (const row of record.removedNodes) if (row.nodeType === 1) sizes.unobserve(row);
            for (const row of record.addedNodes) if (row.classList?.contains('mes')) sizes.observe(row);
        }
        if (!anchor || frame) return;
        changing = true;
        frame = requestAnimationFrame(() => {
            frame = 0;
            if (!scrolling()) restore();
            changing = false;
        });
    });
    changes.observe(chat, { childList: true, subtree: true });
    ctx.eventSource.on(ctx.eventTypes.CHAT_CHANGED, reset);
    return () => {
        events.abort();
        changes.disconnect();
        sizes.disconnect();
        cancelAnimationFrame(frame);
        ctx.eventSource.removeListener(ctx.eventTypes.CHAT_CHANGED, reset);
    };
}
