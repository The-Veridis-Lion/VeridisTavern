// Generates the built-in `tt-docs` Skill from `docs/`. The output is committed;
// `--check` verifies it is current.
import { mkdir, readFile, readdir, rename, rm, writeFile } from 'node:fs/promises';
import path from 'node:path';
import process from 'node:process';
import { fileURLToPath } from 'node:url';

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
const DOCS_ROOT = path.join(REPO_ROOT, 'docs');
export const TT_DOCS_ROOT = path.join(REPO_ROOT, 'default/skills/tt-docs');

const API_FILES = {
    "README.md": "插件 API 入口与示例",
    "Migration.md": "适配现有的 SillyTavern 扩展",
    "Chat.md": "读取、检索聊天记录，保存单个聊天的数据",
    "Extension.md": "保存扩展设置和文件",
    "WorldInfo.md": "查询世界书激活结果，定位世界书条目",
    "Macros.md": "注册、调用宏",
    "ChatSurface.md": "在消息中显示扩展内容，响应消息变化",
    "Layout.md": "读取可用的屏幕区域，适配手机界面",
    "Database.md": "管理本地数据库，搜索文本和向量"
};
const INTRO = "---\nname: tt-docs\ndescription: VeridisTavern 扩展开发参考。编写插件、适配现有扩展或查询公开 API 时使用。\nlicense: AGPL-3.0\n---\n\n# VeridisTavern 扩展 API\n\n在扩展的异步函数中等待宿主就绪。先检查需要的接口是否可用，再调用它。\n\n```js\nawait (window.__TAURITAVERN__?.ready ?? window.__TAURITAVERN_MAIN_READY__);\nconst store = window.__TAURITAVERN__?.api?.extension?.store;\nif (store) {\n    const saved = await store.tryGetJson({ namespace: 'my-extension', key: 'settings' });\n    const settings = saved.found ? saved.value : {};\n}\n```\n\n把 `my-extension` 换成自己的扩展标识。需要写入时使用同一命名空间和键。\n\n## 按功能查阅\n\n";

export async function buildTtDocs() {
    const files = new Map();
    let index = INTRO;
    for (const [name, description] of Object.entries(API_FILES)) {
        const relative = 'references/API/' + name;
        index += '- `' + relative + '` · ' + description + '\n';
        files.set(relative, await readFile(path.join(DOCS_ROOT, 'API', name)));
        const english = name.replace('.md', '.en.md');
        files.set('references/API/' + english, await readFile(path.join(DOCS_ROOT, 'API', english)));
    }
    files.set('SKILL.md', Buffer.from(index));
    for (const page of ['ExtensionDEV.md', 'ExtensionDEV.en.md']) {
        files.set('references/' + page, await readFile(path.join(DOCS_ROOT, page)));
    }
    return files;
}

async function readTree(root, prefix = '') {
    const files = new Map();
    let entries;
    try {
        entries = await readdir(path.join(root, prefix), { withFileTypes: true });
    } catch (error) {
        if (error?.code === 'ENOENT') return files;
        throw error;
    }
    for (const entry of entries) {
        const relative = prefix ? `${prefix}/${entry.name}` : entry.name;
        if (entry.isDirectory()) {
            for (const [file, bytes] of await readTree(root, relative)) files.set(file, bytes);
        } else {
            files.set(relative, await readFile(path.join(root, relative)));
        }
    }
    return files;
}

/** Lists the paths that differ between the generated and the committed Skill. */
export async function staleTtDocsFiles() {
    const expected = await buildTtDocs();
    const actual = await readTree(TT_DOCS_ROOT);
    const stale = [];
    for (const [file, bytes] of expected) {
        if (!actual.get(file)?.equals(bytes)) stale.push(file);
    }
    for (const file of actual.keys()) {
        if (!expected.has(file)) stale.push(file);
    }
    return stale.sort();
}

async function write() {
    const files = await buildTtDocs();
    const staging = `${TT_DOCS_ROOT}.tmp-${process.pid}`;
    await rm(staging, { recursive: true, force: true });
    for (const [file, bytes] of files) {
        const target = path.join(staging, file);
        await mkdir(path.dirname(target), { recursive: true });
        await writeFile(target, bytes);
    }
    await rm(TT_DOCS_ROOT, { recursive: true, force: true });
    await rename(staging, TT_DOCS_ROOT);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
    if (process.argv.includes('--check')) {
        const stale = await staleTtDocsFiles();
        if (stale.length > 0) {
            console.error(`default/skills/tt-docs is out of date (${stale.join(', ')}). Run: pnpm run skills:tt-docs`);
            process.exit(1);
        }
    } else {
        await write();
    }
}
