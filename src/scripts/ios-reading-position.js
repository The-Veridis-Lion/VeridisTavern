// WKWebView can reload while the native process stays alive. Restore only
// a row the normal startup path has already opened. Never select a chat,
// fetch more history, alter messages or trigger a model request.
const key = 'veridis:ios:reading-row';

export function installReadingPosition({ root, ready, scope, messageAt, rowAt, offset }) {
    let timer, restoring = true, interacted = false;
    let saved;
    try {
        if (performance.getEntriesByType('navigation')[0]?.type === 'reload') {
            saved = JSON.parse(sessionStorage.getItem(key) || 'null');
        }
        sessionStorage.removeItem(key);
    } catch {
        return; // Storage may be unavailable or cleared by WebKit.
    }

    function remember() {
        clearTimeout(timer);
        if (restoring) return;
        try {
            const id = scope();
            if (!id || root.scrollHeight - root.clientHeight - root.scrollTop < 5) {
                sessionStorage.removeItem(key);
                return;
            }
            const box = root.getBoundingClientRect();
            const row = document.elementsFromPoint(box.left + box.width / 2, box.top + 32)
                .map(el => el.closest('#chat > .mes')).find(Boolean);
            if (!row) return;
            const index = Number(row.getAttribute('mesid'));
            const time = messageAt(index)?.send_date;
            if (!time || rowAt(index) !== row) return;
            sessionStorage.setItem(key, JSON.stringify({ id, index, time, y: row.getBoundingClientRect().top - box.top }));
        } catch {
            // This optional hint must never interrupt a chat.
        }
    }

    const takeover = () => { interacted = true; };
    for (const event of ['pointerdown', 'touchstart', 'wheel', 'keydown']) {
        document.addEventListener(event, takeover, { passive: true, capture: true });
    }
    root.addEventListener('scroll', () => {
        clearTimeout(timer);
        if (!restoring) timer = setTimeout(remember, 300);
    }, { passive: true });
    document.addEventListener('visibilitychange', () => { if (document.hidden) remember(); });
    window.addEventListener('pagehide', remember);

    function restore() {
        const row = saved && rowAt(saved.index);
        if (interacted || !row?.isConnected || !Number.isFinite(saved.y) || !saved.id
            || scope() !== saved.id || messageAt(saved.index)?.send_date !== saved.time) return;
        const delta = row.getBoundingClientRect().top - root.getBoundingClientRect().top - saved.y;
        if (Math.abs(delta) >= 1) offset(delta);
    }
    void ready.then(() => {
        // Startup and its media listeners may still schedule a bottom scroll.
        setTimeout(() => requestAnimationFrame(() => {
            restore();
            requestAnimationFrame(() => {
                restore(); // Offscreen content now has its measured height.
                restoring = false;
                for (const event of ['pointerdown', 'touchstart', 'wheel', 'keydown']) {
                    document.removeEventListener(event, takeover, true);
                }
                if (saved) remember();
            });
        }), saved ? 450 : 0);
    });
}
