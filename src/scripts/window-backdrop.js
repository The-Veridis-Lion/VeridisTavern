import { getWindowSnapshot, subscribeWindowSnapshot } from './util/window-layout.js';
import { hostPlatform } from './util/host-identity.js';

let invoke = null;
let scheduled = false;
let lastWallpaper = null;
let lastColor = null;
let iosColorSample = null;

/** First-party background writers use this entry, including chat locks and generated images. */
export function applyWindowBackdrop({ image, fitting, veridisDefault = false } = {}) {
    const background = document.getElementById('bg1');
    if (image !== undefined) {
        background.toggleAttribute('data-veridis-default', veridisDefault);
        background.style.backgroundImage = image;
    }
    if (fitting !== undefined) {
        for (const option of ['cover', 'contain', 'stretch', 'center']) {
            background.classList.toggle(option, option === fitting);
        }
    }
    if (!invoke || !getWindowSnapshot() || scheduled) return;
    scheduled = true;
    requestAnimationFrame(() => {
        scheduled = false;
        publishBackdrop().catch(error => console.warn('[TauriTavern] Window backdrop:', error));
    });
}

export function installWindowBackdrop(context) {
    invoke = context.safeInvoke;
    if (hostPlatform() === 'ios') {
        // Resolve the system canvas color without changing the WebView's controls or theme.
        iosColorSample = document.createElement('canvas');
        iosColorSample.hidden = true;
        iosColorSample.style.setProperty('display', 'none', 'important');
        iosColorSample.style.setProperty('color-scheme', 'light dark', 'important');
        iosColorSample.style.setProperty('color', 'Canvas', 'important');
        document.body.append(iosColorSample);

        const sync = () => applyWindowBackdrop();
        // Themes and extensions can also change the page colors through root attributes.
        const observer = new MutationObserver(sync);
        const options = { attributeFilter: ['class', 'style'] };
        observer.observe(document.documentElement, options);
        observer.observe(document.body, options);
        matchMedia('(prefers-color-scheme: dark)').addEventListener('change', sync);
        document.addEventListener('visibilitychange', () => {
            if (!document.hidden) sync();
        });
        document.addEventListener('transitionend', event => {
            if (event.propertyName === 'background-color' &&
                (event.target === document.body || event.target === document.documentElement)) sync();
        });
    }
    subscribeWindowSnapshot(() => applyWindowBackdrop());
}

function readBackdropColor() {
    const canvas = iosColorSample ?? document.createElement('canvas');
    canvas.width = canvas.height = 1;
    const paint = canvas.getContext('2d');
    paint.fillStyle = iosColorSample ? getComputedStyle(iosColorSample).color : 'white';
    paint.fillRect(0, 0, 1, 1);
    if (iosColorSample) {
        paint.fillStyle = getComputedStyle(document.documentElement).backgroundColor;
        paint.fillRect(0, 0, 1, 1);
    }
    paint.fillStyle = getComputedStyle(document.body).backgroundColor;
    paint.fillRect(0, 0, 1, 1);
    return Array.from(paint.getImageData(0, 0, 1, 1).data).slice(0, 3);
}

async function publishBackdrop() {
    const windowSnapshot = getWindowSnapshot();
    const background = document.getElementById('bg1');
    const style = getComputedStyle(background);
    const color = readBackdropColor();
    const visible = style.display !== 'none' && style.visibility === 'visible';
    let resourcePath = null;
    if (visible && style.backgroundImage !== 'none') {
        const match = /^url\(["']?(.*?)["']?\)$/.exec(style.backgroundImage);
        const url = match && new URL(match[1], location.href);
        if (url?.origin === location.origin) resourcePath = url.pathname;
    }
    // The native host draws only the narrow strips outside the WebView.
    // Read the actual filter so the stylesheet owns the palette angles.
    const hueDegrees = resourcePath && background.hasAttribute('data-veridis-default')
        ? Number(/^hue-rotate\((-?[\d.]+)deg\)$/.exec(style.filter)?.[1]) || undefined
        : undefined;
    // Keep the source URL in the key: a cache-busting query can replace bytes at the same path.
    const wallpaperKey = JSON.stringify([
        windowSnapshot.revision, visible, style.backgroundImage, style.backgroundSize, style.backgroundPosition, hueDegrees,
    ]);
    const colorKey = color.join(',');
    const replaceWallpaper = wallpaperKey !== lastWallpaper?.key;
    if (!replaceWallpaper && colorKey === lastColor?.key) return;

    const request = {
        windowRevision: windowSnapshot.revision,
        color,
        wallpaper: replaceWallpaper
            ? { resourcePath, size: style.backgroundSize, position: style.backgroundPosition, hueDegrees }
            : undefined,
    };
    if (replaceWallpaper) {
        if (visible && style.backgroundImage !== 'none' && !resourcePath) {
            console.warn('[TauriTavern] Native backdrop uses theme color for unsupported background:', style.backgroundImage);
        }
        lastWallpaper = { key: wallpaperKey, request };
    }
    lastColor = { key: colorKey, request };
    try {
        // Accept new state immediately. Only the Rust decoder is serialized.
        await invoke('set_window_backdrop', { request });
    } catch (error) {
        // A failed publication may retry, without invalidating a newer request's deduplication.
        if (lastWallpaper?.request === request) lastWallpaper = null;
        if (lastColor?.request === request) lastColor = null;
        throw error;
    }
}
