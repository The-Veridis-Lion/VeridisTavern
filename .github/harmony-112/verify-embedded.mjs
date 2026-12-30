import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { extname, join } from 'node:path';
import { brotliDecompressSync } from 'node:zlib';

const [source, built, buildDirectory, sourceRecord] = process.argv.slice(2);
const hash = bytes => createHash('sha256').update(bytes).digest('hex');
const library = readFileSync(0);
const revision = JSON.parse(readFileSync(sourceRecord, 'utf8')).releaseSourceCommit.slice(0, 12);
if (!library.includes(Buffer.from(revision)) || !library.includes(Buffer.from('harmony-112'))) {
    throw new Error('The native HAP build revision does not match the 112 frozen source');
}
console.log(`Native build revision ${revision}`);
const startupCommand = 'get_startup_splash_css';
if (!library.includes(Buffer.from(startupCommand))) {
    throw new Error(`The HAP native library is missing the startup command ${startupCommand}`);
}
console.log(`Native startup command ${startupCommand}`);
const presetDirectory = 'scripts/veridis-presets';
const originalFiles = [
    'index.html',
    'css/loader.css',
    'css/popup.css',
    'css/promptmanager.css',
    'scripts/action-loader.js',
    'scripts/loader.js',
    'scripts/tauri/startup/startup-status-overlay.js',
    'scripts/tauri/startup/splash.js',
    'scripts/window-backdrop.js',
    'locales/zh-cn.json',
    'locales/zh-tw.json',
    'script.js',
    'scripts/PromptManager.js',
    'scripts/RossAscends-mods.js',
    'scripts/dom-handlers.js',
    'scripts/kai-settings.js',
    'scripts/nai-settings.js',
    'scripts/textgen-settings.js',
    'scripts/extensions.js',
    'scripts/html-code-preview.js',
    'scripts/ios-reading-position.js',
    'scripts/power-user.js',
    'scripts/tauri/perf/streaming-render-policy.js',
    'scripts/tauri/retry-ui.js',
    'scripts/tauri/setting/extension-menu-shortcuts.js',
    'scripts/tauri/setting/setting-panel/continuity.js',
    'scripts/tauri/setting/setting-panel/continuity-writes.js',
    'scripts/tauri/setting/setting-panel/sync-app.css',
    'scripts/util/ios-floating-controls.js',
    'scripts/util/window-layout.js',
    'tauri/main/services/ai/connection-retry.js',
    'tauri/main/services/ai/generation-stream.js',
    'tauri/main/services/chat-surface/chat-surface-controller.js',
    ...readdirSync(join(source, presetDirectory)).map(file => join(presetDirectory, file)),
];
const builtFiles = [
    'scripts/tauri/setting/dist/settings.bundle.js',
    'scripts/tauri/setting/dist/sync.bundle.js',
];
const entries = [
    ...originalFiles.map(file => [source, file]),
    ...builtFiles.map(file => [built, file]),
];
const pending = new Map(entries.map(([base, file]) => [hash(readFileSync(join(base, file))), file]));
const extensions = new Set(entries.map(([, file]) => extname(file)));
const syncBundle = readFileSync(join(built, builtFiles[1]), 'utf8');
if (!syncBundle.includes('editContinuityScope') || !syncBundle.includes('backupArchive')) {
    throw new Error('Expected the shared scope and archive actions in the compiled sync UI');
}

for (const output of readdirSync(buildDirectory)) {
    if (!output.startsWith('tauritavern-')) continue;
    const cache = join(buildDirectory, output, 'out', 'tauri-codegen-assets');
    if (!existsSync(cache)) continue;
    for (const file of readdirSync(cache)) {
        if (!extensions.has(extname(file))) continue;
        const payload = readFileSync(join(cache, file));
        let digest = hash(payload);
        if (!pending.has(digest)) {
            try {
                digest = hash(brotliDecompressSync(payload));
            } catch {
                continue;
            }
        }
        if (!pending.has(digest) || !library.includes(payload)) continue;
        console.log(`Embedded ${pending.get(digest)} ${digest}`);
        pending.delete(digest);
    }
}

if (pending.size) throw new Error(`Not found in the HAP native library: ${[...pending.values()].join(', ')}`);
console.log(`Native library SHA-256 ${hash(library)}`);
