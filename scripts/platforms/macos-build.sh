#!/usr/bin/env bash
# Ad-hoc local test build. A public distribution requires Developer ID and notarization.
set -euo pipefail
source "$(dirname "$0")/apple-build.sh"
[[ $# == 1 ]] || fail 'Usage: bash scripts/platforms/macos-build.sh <output-directory>'
[[ $(uname -s) == Darwin ]] || fail 'Use a Mac with Xcode 26 or newer.'
major="$(xcodebuild -version | awk '/^Xcode / { print int($2) }')"
[[ $major -ge 26 ]] || fail 'Select Xcode 26 or newer for the AppIcon.icon asset.'

prepare_apple_build "$1" macOS-Universal.dmg aarch64-apple-darwin x86_64-apple-darwin
export APPLE_SIGNING_IDENTITY=-
# Retain the intermediate .app for inspection, and export only the DMG.
pnpm run tauri:build --target universal-apple-darwin --bundles app,dmg --ci \
    --config "{\"bundle\":{\"macOS\":{\"bundleVersion\":\"$version\"}}}" -- --locked
bundle="$CARGO_TARGET_DIR/universal-apple-darwin/release/bundle"
images=("$bundle"/dmg/*.dmg)
[[ ${#images[@]} == 1 && -f "${images[0]}" ]] || fail "Expected one DMG in $bundle/dmg."
python3 scripts/platforms/apple-verify.py "$bundle/macos/VeridisTavern.app" macOS
hdiutil verify "${images[0]}"
save_apple_artifact "${images[0]}"
