#!/usr/bin/env bash
# Device IPA for personal signing, or a debug simulator build.
set -euo pipefail
source "$(dirname "$0")/apple-build.sh"
[[ $# == 2 && ( $1 == device || $1 == simulator ) ]] ||
    fail 'Usage: bash scripts/platforms/ios-build.sh <device|simulator> <output-directory>'
[[ $(uname -s) == Darwin && $(uname -m) == arm64 ]] || fail 'Use an Apple silicon Mac.'
sdk="$(xcrun --sdk iphoneos --show-sdk-version)"
[[ ${sdk%%.*} -ge 27 ]] || fail "Select Xcode with iOS SDK 27 or newer, found $sdk."

if [[ $1 == device ]]; then
    prepare_apple_build "$2" iPhone.ipa aarch64-apple-ios
    platform=iPhoneOS
    args=(--target aarch64)
else
    prepare_apple_build "$2" Simulator.zip aarch64-apple-ios-sim
    platform=iPhoneSimulator
    args=(--target aarch64-sim --debug --features devtools-pilot)
fi

export TAURITAVERN_IOS_POLICY_PROFILE=full
bash scripts/ci/configure-mobile-http.sh enable ios
node scripts/tauri-app.mjs --prepare-frontend ios build --ci --no-sign "${args[@]}" -- --locked

# Tauri can return an archive directory or an IPA. Only this build's outputs exist here.
build=src-tauri/crates/tauritavern/gen/apple/build
app="$(find "$build" -type d -name VeridisTavern.app -print -quit)"
if [[ -z "$app" ]]; then
    ipa="$(find "$build" -type f -name '*.ipa' -print -quit)"
    [[ -n "$ipa" ]] || fail "No $platform application found in $build."
    ditto -x -k "$ipa" "$work/expanded"
    app="$work/expanded/Payload/VeridisTavern.app"
fi
python3 scripts/platforms/apple-verify.py "$app" "$platform"

if [[ $1 == device ]]; then
    mkdir "$work/Payload"
    ditto "$app" "$work/Payload/VeridisTavern.app"
    (cd "$work" && /usr/bin/zip -qry "$artifact" Payload)
else
    ditto -c -k --keepParent "$app" "$work/$artifact"
fi
unzip -tq "$work/$artifact"
save_apple_artifact "$work/$artifact"
