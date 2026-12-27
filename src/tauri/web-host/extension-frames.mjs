// An installed extension may build a scriptable frame through the srcdoc
// property. Give its inline scripts the response nonce only inside that
// document. Raw message markup, event attributes and sandbox previews do not
// use this path. The surrounding page keeps its strict inline-script policy.
// Common unversioned npm links in extension documents can use the same
// local libraries as the app, without granting arbitrary CDN network access.
const localPackages = new Map([
    ['/npm/@fortawesome/fontawesome-free/css/all.min.css', '/css/fontawesome.min.css'],
    ['/npm/jquery/dist/jquery.min.js', '/lib/jquery-3.5.1.min.js'],
    ['/npm/jquery-ui/dist/jquery-ui.min.js', '/lib/jquery-ui.min.js'],
    ['/npm/jquery-ui-touch-punch', '/lib/jquery.ui.touch-punch.min.js'],
    ['/npm/jquery-ui/themes/base/theme.min.css', '/css/jquery-ui.min.css'],
]);

function localize(frame) {
    for (const node of frame.querySelectorAll('script[src], link[rel="stylesheet"][href]')) {
        const key = node.tagName === 'SCRIPT' ? 'src' : 'href';
        let url;
        try { url = new URL(node.getAttribute(key), location.href); } catch { continue; }
        if (url.protocol !== 'https:' || !url.hostname.endsWith('.jsdelivr.net')) continue;
        const local = localPackages.get(url.pathname);
        if (local) node.setAttribute(key, local);
    }
}

// ACU asks the main window for its live worldbook module before sending a
// message. Resolve that one request directly. The inline script never runs.
function installWorldbookBridge() {
    const head = document.head;
    const append = head.appendChild;
    const request = `import("${location.origin}/scripts/world-info.js").then(`;
    head.appendChild = function (node) {
        if (node instanceof HTMLScriptElement && node.type === 'module' && !node.src && node.textContent.startsWith(request)) {
            const id = node.textContent.match(/window\["(__ACU_WI_MODULE_\d+_[a-z0-9]+)"\]/)?.[1];
            const pending = id && window[id];
            if (typeof pending?.resolve === 'function' && typeof pending.reject === 'function') {
                import('../../scripts/world-info.js').then(pending.resolve, pending.reject);
                return node;
            }
        }
        return append.call(this, node);
    };
}

export function installExtensionFrames() {
    const meta = document.querySelector('meta[name="vt-frame-nonce"]');
    if (!meta) return;
    const nonce = meta.content;
    meta.remove();
    installWorldbookBridge();
    const prototype = HTMLIFrameElement.prototype;
    const descriptor = Object.getOwnPropertyDescriptor(prototype, 'srcdoc');
    if (!descriptor?.set || !descriptor.configurable) return;
    // A srcdoc inherits the parent's CSP. The helper loads modules and
    // replaces whole panels (including their scripts) after its initial load.
    // Only documents constructed by the helper get a dedicated response.
    // Never accept markup from the URL, a window name or a postMessage.
    const documents = new WeakMap();
    Object.defineProperty(window, '__VT_HELPER_DOCUMENT__', {
        value: element => documents.get(element),
    });
    Object.defineProperty(prototype, 'srcdoc', {
        ...descriptor,
        get() { return documents.get(this) ?? descriptor.get.call(this); },
        set(value) {
            documents.delete(this);
            if (!this.hasAttribute('sandbox') && typeof value === 'string' && /<script\b/i.test(value)) {
                const frame = new DOMParser().parseFromString(value, 'text/html');
                localize(frame);
                if (/^TH-(message|script)--/.test(this.id)
                    && [...frame.scripts].some(script => script.src.startsWith('blob:' + location.origin + '/'))) {
                    if (!frame.querySelector('base')) {
                        const base = frame.createElement('base');
                        base.href = location.origin + '/';
                        frame.head.prepend(base);
                    }
                    documents.set(this, '<!DOCTYPE html>' + frame.documentElement.outerHTML);
                    this.removeAttribute('srcdoc');
                    this.src = '/tauri/web-host/extension-frame.html';
                    return;
                }
                for (const script of frame.querySelectorAll('script:not([src])')) {
                    script.setAttribute('nonce', nonce);
                }
                value = (frame.doctype ? '<!DOCTYPE html>' : '') + frame.documentElement.outerHTML;
            }
            descriptor.set.call(this, value);
        },
    });
}
