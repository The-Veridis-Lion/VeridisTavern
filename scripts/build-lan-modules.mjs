// Keep the browser's ES module graph, bindings, cycles and evaluation order.
// An import map lets existing plug-ins keep importing the original URLs while
// WebKit can retrieve the startup sources in one compressed response.
import { readFile, writeFile } from 'node:fs/promises';
import { posix } from 'node:path';
import { init, parse } from 'es-module-lexer';

await init;
const root = new URL('../src/', import.meta.url);
const pending = new Set(['/script.js', '/lib.js', '/tauri-main.js', '/tauri/web-host/remote-bootstrap.mjs']);
const sources = {};
for (const path of pending) {
    const url = new URL(path.slice(1), root);
    if (!url.href.startsWith(root.href) || !/\.m?js$/.test(path)
        || path.startsWith('/dist/') || path.startsWith('/lib/') || path.includes('/extensions/third-party/')) continue;
    let code = await readFile(url, 'utf8');
    const [imports] = parse(code);
    let portable = true;
    for (const { n, s, e, d } of imports.reverse()) {
        // Computed imports and import.meta need the original module base URL.
        if (!n || !/^(\.{1,2}\/|\/[^/])/.test(n) || /[?#]/.test(n)) {
            portable = false;
            continue;
        }
        const target = posix.resolve(posix.dirname(path), n);
        if (d < 0) pending.add(target);
        const absolute = '__VT_LAN_ORIGIN__' + target;
        code = code.slice(0, s) + (d < 0 ? absolute : JSON.stringify(absolute)) + code.slice(e);
    }
    if (portable && path !== '/tauri/web-host/remote-bootstrap.mjs') sources[path] = code;
}

// Install before the first module script. No map support or missing asset
// leaves the regular file-by-file loader intact. Keep object URLs for late
// imports throughout this document's lifetime.
function installModules(modules) {
    if (!HTMLScriptElement.supports?.('importmap')) return;
    const imports = {};
    for (const [path, source] of Object.entries(modules)) {
        const code = source.replaceAll('__VT_LAN_ORIGIN__', location.origin);
        imports[path] = URL.createObjectURL(new Blob([code], { type: 'text/javascript' }));
    }
    const map = document.createElement('script');
    map.type = 'importmap';
    map.nonce = document.currentScript.nonce;
    map.textContent = JSON.stringify({ imports });
    document.head.append(map);
}

await writeFile(new URL('dist/lan-modules.js', root),
    '(' + installModules.toString() + ')(' + JSON.stringify(sources) + ');\n');
console.log('LAN startup modules:', Object.keys(sources).length);
