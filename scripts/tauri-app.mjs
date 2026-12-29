#!/usr/bin/env node

import { spawnSync } from "node:child_process";
import { existsSync } from "node:fs";
import path from "node:path";
import process from "node:process";
import { fileURLToPath } from "node:url";

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(scriptDir, "..");
const tauriCli = path.join(repoRoot, "node_modules", "@tauri-apps", "cli", "tauri.js");
const frontendBuildHook = path.join(scriptDir, "tauri-before-build.mjs");

if (!existsSync(tauriCli)) {
    console.error(`Missing Tauri CLI at ${tauriCli}. Run pnpm install first.`);
    process.exit(1);
}

const env = {
    ...process.env,
    TAURI_APP_PATH: path.join(repoRoot, "src-tauri", "crates", "tauritavern"),
    TAURI_FRONTEND_PATH: repoRoot,
};

if (process.platform === "darwin") {
    env.PATH = `${path.join(scriptDir, "macos")}${path.delimiter}${env.PATH}`;
}

const args = process.argv.slice(2);
if (args[0] === "--") {
    args.shift();
}

if (args[0] === "--prepare-frontend") {
    args.shift();
    const isDev = args[0] === "dev"
        || (["android", "ios"].includes(args[0]) && args[1] === "dev");
    if (!isDev) {
        const frontendResult = spawnSync(process.execPath, [frontendBuildHook], {
            cwd: repoRoot,
            stdio: "inherit",
            env,
        });
        if (frontendResult.error) {
            console.error(frontendResult.error.message);
            process.exit(1);
        }
        if (frontendResult.status !== 0) {
            process.exit(frontendResult.status ?? 1);
        }
    }
    env.TAURITAVERN_SKIP_WEB_BUILD = "1";
}

// The pinned HarmonyOS toolchain provides the experimental Cargo CLI command.
const isHarmony = args[0] === "ohos";
const cli = isHarmony ? "cargo" : process.execPath;
const cliArgs = isHarmony ? ["tauri", ...args] : [tauriCli, ...args];
const result = spawnSync(cli, cliArgs, {
    cwd: repoRoot,
    stdio: "inherit",
    env,
});

if (result.error) {
    console.error(result.error.message);
    process.exit(1);
}

process.exit(result.status ?? 1);
