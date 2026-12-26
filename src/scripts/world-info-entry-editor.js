import { debounce_timeout } from './constants.js';

// Mobile hosts exclude the docked keyboard from the viewport. Dismissing it
// can leave the same editor focused. Ignore small toolbar changes and rotation.
function watchKeyboardDismissal(finish) {
    const viewport = window.visualViewport;
    const size = () => ({
        width: viewport?.width ?? window.innerWidth,
        height: viewport?.height ?? window.innerHeight,
    });
    let smallest = size();
    let settled;
    function resize() {
        clearTimeout(settled);
        const next = size();
        if (Math.abs(next.width - smallest.width) > 1 || next.height < smallest.height) smallest = next;
        if (next.height - smallest.height >= 80) {
            settled = setTimeout(finish, debounce_timeout.short);
        }
    }
    window.addEventListener('resize', resize);
    viewport?.addEventListener('resize', resize);
    return () => {
        clearTimeout(settled);
        window.removeEventListener('resize', resize);
        viewport?.removeEventListener('resize', resize);
    };
}

/** One editing session, with the same token count in the drawer and full-screen view. */
export function createWorldInfoEntryEditor({ source, counter, mobile, flush, countTokens }) {
    let fullscreenCounter;
    let idleTimer;
    let stopWatching;
    let needsFlush = false;
    let dirty = false;
    let disposed = false;
    let last;

    function display(value) {
        counter.textContent = value;
        if (fullscreenCounter) fullscreenCounter.textContent = value;
    }

    async function updateCount() {
        const value = source.value;
        if (last?.value !== value) {
            last = { value, count: Promise.resolve().then(() => countTokens(value)) };
        }
        const request = last;
        try {
            const count = await request.count;
            if (!disposed && !dirty && last === request) display(String(count));
        } catch (error) {
            if (disposed || last !== request) return;
            last = undefined;
            if (!dirty) display('—');
            console.error('Could not count world info entry tokens', error);
        }
    }

    // Saving always uses the normal idle delay, including with a mobile
    // keyboard open. Tokenization never participates in a save or a flush.
    function commit() {
        clearTimeout(idleTimer);
        if (needsFlush) {
            flush();
            needsFlush = false;
        }
    }

    function finish() {
        if (disposed || !dirty) return;
        stopWatching?.();
        stopWatching = undefined;
        commit();
        dirty = false;
        void updateCount();
    }

    function changed() {
        if (disposed) return;
        dirty = true;
        clearTimeout(idleTimer);
        idleTimer = setTimeout(mobile ? commit : finish, debounce_timeout.relaxed);
        if (mobile) stopWatching ??= watchKeyboardDismissal(finish);
    }

    void updateCount();
    return {
        onChange() {
            needsFlush = true;
            changed();
        },
        onInput() {
            // The editor's own flush dispatches input synchronously.
            if (needsFlush) return;
            changed();
            if (mobile && !source.matches(':focus')) finish();
        },
        onFullscreen(host) {
            const label = counter.parentElement.cloneNode(true);
            label.style.flex = 'none';
            fullscreenCounter = label.querySelector('.world_entry_form_token_counter');
            host.append(label);
            return () => {
                fullscreenCounter = undefined;
                finish();
            };
        },
        finish,
        dispose() {
            disposed = true;
            clearTimeout(idleTimer);
            stopWatching?.();
        },
    };
}
