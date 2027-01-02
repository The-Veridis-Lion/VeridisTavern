#!/usr/bin/env bash
# Shared setup for ios-build.sh and macos-build.sh. The Apple toolchain, Tauri
# and the HTTP profile may all edit the project, so build a fresh private copy.
set -euo pipefail

fail() { printf '%s\n' "$*" >&2; exit 1; }

prepare_apple_build() {
    local dest="$1" suffix="$2"
    shift 2
    mkdir -p "$dest"
    output="$(cd "$dest" && pwd -P)"
    cd "$(dirname "$0")/../.."
    version="$(node -p 'require("./package.json").version')"
    node scripts/ci/verify-release-version.mjs "v$version"
    artifact="VeridisTavern-$version-$suffix"
    for file in "$output/$artifact" "$output/$artifact.sha256"; do
        [[ ! -e "$file" && ! -L "$file" ]] || fail "Already exists: $file"
    done

    if [[ -z "${TAURITAVERN_BUILD_REVISION:-}" && -z "${GITHUB_SHA:-}" && -e .git ]]; then
        TAURITAVERN_BUILD_REVISION="$(git rev-parse --short=12 HEAD)"
        export TAURITAVERN_BUILD_REVISION
    fi
    unset TAURITAVERN_SKIP_WEB_BUILD
    work="$(mktemp -d "$output/.vt-apple.XXXXXXXX")"
    trap 'cd /; rm -rf -- "$work"' EXIT
    rsync -a --exclude='.vt-apple.*' --exclude='.git' --exclude='node_modules' \
        --exclude='.cache' --exclude='.pnpm-store' --exclude='/target/' \
        --exclude='/src-tauri/target/' --exclude='/src-tauri/crates/tauritavern/gen/apple/build/' \
        --exclude='/src-tauri/crates/tauritavern/gen/apple/Externals/' \
        --exclude='/src-tauri/crates/tauritavern/gen/apple/assets/' \
        ./ "$work/source/"
    cd "$work/source"
    chmod +x scripts/tauri-ios-xcode-script.sh scripts/macos/actool
    # A release runner may restore native dependencies outside the disposable copy.
    # Xcode and Cargo must agree on the target directory even for relative lookups.
    if [[ "${GITHUB_ACTIONS:-}" == true && "${CARGO_TARGET_DIR:-}" == "${GITHUB_WORKSPACE:-}/src-tauri/target" ]]; then
        mkdir -p "$CARGO_TARGET_DIR"
        ln -s "$CARGO_TARGET_DIR" "$work/source/src-tauri/target"
    else
        export CARGO_TARGET_DIR="$work/source/src-tauri/target"
    fi
    xcodebuild -version
    rustup target add "$@"
    pnpm install --frozen-lockfile
}

save_apple_artifact() {
    # Link from the staging directory on the same filesystem without overwriting earlier builds.
    ln "$1" "$output/$artifact"
    (cd "$output" && shasum -a 256 "$artifact" | tee "$artifact.sha256")
}
