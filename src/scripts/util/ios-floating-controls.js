// Docking the iOS keyboard shrinks WKWebView. Some scripts copy the temporary
// viewport-relative position to inline pixels on resize, others never clamp it.
function captureControls() {
    const controls = [];
    for (const node of document.body.children) {
        if (!(node instanceof HTMLElement) || node.hidden || node.matches('dialog, iframe, [popover]')) continue;
        const style = getComputedStyle(node);
        if (style.position !== 'fixed' || style.visibility !== 'visible' || style.transform !== 'none') continue;
        const rect = node.getBoundingClientRect();
        if (!rect.width || !rect.height || rect.width > 88 || rect.height > 88) continue;
        // Common script shapes are a draggable button or a wrapper around a handle.
        if (style.touchAction !== 'none' && !Array.from(node.children).some(child => getComputedStyle(child).touchAction === 'none')) continue;
        if (Math.abs(parseFloat(style.top) - rect.top) > 1 || (node.style.bottom && node.style.bottom !== 'auto')) continue;
        if (['top', 'left', 'right'].some(key => node.style.getPropertyPriority(key))) continue;
        const { top, left, right } = node.style;
        controls.push({ node, rect, original: { top, left, right } });
    }
    return controls.sort((a, b) => a.rect.top - b.rect.top);
}

export function installFloatingControlAnchors() {
    let session;
    let frame = 0;
    const viewport = window.visualViewport;
    const editing = () => document.activeElement?.matches('textarea, input:not([type=checkbox],[type=radio],[type=button]), [contenteditable=true]');
    const formObserver = new ResizeObserver(schedule);

    function capture() {
        if (session || !editing()) return;
        const controls = captureControls();
        if (controls.length) session = { controls, width: innerWidth, height: innerHeight, resized: false };
    }

    function fit() {
        frame = 0;
        if (!session || (viewport && viewport.scale !== 1)) return;
        const { controls, width, height } = session;
        const top = viewport?.offsetTop || 0;
        const bottom = Math.min(innerHeight, top + (viewport?.height || innerHeight));
        if (innerWidth === width && bottom >= height - 1) {
            if (session.resized) {
                for (const { node, original } of controls) Object.assign(node.style, original);
                session.resized = false;
            }
            formObserver.disconnect();
            if (!editing()) session = undefined;
            return;
        }
        const composer = document.getElementById('send_form');
        if (!session.resized && composer) formObserver.observe(composer);
        session.resized = true;
        const form = composer?.getBoundingClientRect();
        const limit = form?.height && form.top > 0 && form.bottom >= bottom - 32 ? Math.min(bottom, form.top) : bottom;
        const placed = [];
        for (const { node, rect } of controls) {
            if (!node.isConnected) continue;
            const left = rect.left > width / 2 ? innerWidth - (width - rect.left) : rect.left;
            const x = Math.max(0, Math.min(left, innerWidth - rect.width));
            let y = Math.min(rect.top, limit - rect.height - 4);
            for (const other of placed) {
                if (x < other.right && x + rect.width > other.left && y < other.bottom && y + rect.height > other.top) {
                    y = other.top - rect.height - 4;
                }
            }
            y = Math.max(top, y);
            placed.push({ left: x, right: x + rect.width, top: y, bottom: y + rect.height });
            placed.sort((a, b) => b.top - a.top);
            node.style.top = y + 'px';
            node.style.left = x + 'px';
            node.style.right = 'auto';
        }
        if (innerWidth !== width && !editing()) {
            formObserver.disconnect();
            session = undefined;
        }
    }

    function schedule() {
        if (session && !frame) frame = requestAnimationFrame(fit);
    }
    document.addEventListener('focusin', capture);
    document.addEventListener('focusout', schedule);
    // Once the user grabs a control its own script owns the new position.
    document.addEventListener('pointerdown', event => {
        if (session) session.controls = session.controls.filter(({ node }) => !node.contains(event.target));
    }, true);
    window.addEventListener('resize', schedule);
    viewport?.addEventListener('resize', schedule);
    viewport?.addEventListener('scroll', schedule);
}
