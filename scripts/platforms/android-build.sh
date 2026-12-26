#!/usr/bin/env bash
# Ubuntu x86_64, JDK 21, Android SDK 36 + NDK r29, Node 24 and a frozen pnpm install.
set -euo pipefail
cd "$(dirname "$0")/../.."
die() { echo "Android build: $*" >&2; exit 1; }

android=src-tauri/crates/tauritavern/gen/android
mode=${1:-debug}
args=(--ci --apk --split-per-abi)
unset VERIDIS_ANDROID_OFFLINE_SIGNING
case "$mode" in
    debug)          arch=x86_64; target=x86_64; abi=x86_64; suffix=-debug ;;
    debug-arm64)    arch=arm64; target=aarch64; abi=arm64-v8a; suffix=-debug ;;
    unsigned-arm64) arch=arm64; target=aarch64; abi=arm64-v8a; suffix=-unsigned
                    export VERIDIS_ANDROID_OFFLINE_SIGNING=1 ;;
    release)        arch=arm64; target=aarch64; abi=arm64-v8a; suffix=
                    [[ -f "$android/keystore.properties" ]] ||
                        die "Signed release requires $android/keystore.properties. For offline signing use unsigned-arm64." ;;
    *) die "Expected debug, debug-arm64, unsigned-arm64 or release" ;;
esac
profile=release
if [[ $mode == debug* ]]; then
    profile=debug
    args+=(--debug)
    export CARGO_PROFILE_DEV_DEBUG=0
fi

export ANDROID_HOME=${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}
export NDK_HOME=${NDK_HOME:-${ANDROID_NDK_HOME:-}}
: "${ANDROID_HOME:?Missing Android SDK root}" "${NDK_HOME:?Missing Android NDK r29 root}"
export ANDROID_NDK_HOME="$NDK_HOME"
sdk="$ANDROID_HOME/build-tools/36.0.0"
llvm="$NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64"
[[ -f "$ANDROID_HOME/platforms/android-36/android.jar" && -x "$sdk/apksigner" ]] ||
    die "Install platforms;android-36 and build-tools;36.0.0"
grep -Eq '^Pkg.Revision *= *29\.' "$NDK_HOME/source.properties" || die "Expected NDK r29"
java -version 2>&1 | grep -E 'version "21[."]' || die "Expected JDK 21"
triple="$target-linux-android"
rustup target list --installed | grep -Fx "$triple" || die "Run rustup target add $triple"
cc="$llvm/bin/${triple}26-clang"
[[ -x $cc ]] || die "Missing API 26 compiler for $triple"
env_target=${triple//-/_}
export "CC_$env_target=$cc" "CXX_$env_target=$cc++" "AR_$env_target=$llvm/bin/llvm-ar"
export "CARGO_TARGET_${env_target^^}_LINKER=$cc" "BINDGEN_EXTRA_CLANG_ARGS_$env_target=--sysroot=$llvm/sysroot"

version=$(node -p "require('./package.json').version")
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "Expected a stable version"
IFS=. read -r major minor patch <<< "$version"
code=$((major*1000000 + minor*1000 + patch))
chmod +x "$android/gradlew"
pnpm run android:build "${args[@]}" --target "$target"

out=dist/android
mkdir -p "$out"
name="VeridisTavern-$version-Android-$abi$suffix"
staging=$(mktemp -d "$out/.verify-XXXXXXXX")
trap 'rm -f "$staging"/{package.apk,manifest,badging,lib.so,symbols,signature}; rmdir "$staging"' EXIT
apk="$staging/package.apk"
# Only use the APK from this specific flavor and profile, even in a reused checkout.
dir="$android/app/build/outputs/apk/$arch/$profile"
source="$dir/app-$arch-$profile.apk"
if [[ $mode == unsigned-arm64 ]]; then
    "$sdk/zipalign" -P 16 -f 4 "${source%.apk}-unsigned.apk" "$apk"
else
    cp "$source" "$apk"
fi
"$sdk/zipalign" -c -P 16 4 "$apk"
unzip -tq "$apk"
"$sdk/aapt" dump badging "$apk" > "$staging/badging"
"$sdk/aapt2" dump xmltree --file AndroidManifest.xml "$apk" > "$staging/manifest"
expect() { grep -F -- "$1" "$staging/${2:-badging}" > /dev/null || die "APK missing $1"; }
expect "package: name='com.veridistavern.client' versionCode='$code' versionName='$version'"
expect "application-label:'VeridisTavern'"
# Read component states from the compiled manifest. Badging may report disabled aliases.
node --input-type=module - "$staging/manifest" <<'NODE'
import { readFileSync } from 'node:fs';
const tree = readFileSync(process.argv[2], 'utf8');
const launchers = tree.split(/(?=^ +E: (?:activity(?:-alias)?|service|receiver|provider) )/m)
    .filter(entry => entry.includes('="android.intent.category.LAUNCHER"'));
const expected = new Set(['RosePath', 'ForestPath', 'DuskPath', 'RoseCurtain', 'ForestCurtain', 'DuskCurtain']);
const icons = new Set();
for (const entry of launchers) {
    const name = entry.match(/:name\([^)]+\)="com\.tauritavern\.client\.Launcher(\w+)"/)?.[1];
    const icon = entry.match(/:icon\([^)]+\)=(@0x[\da-f]+)/i)?.[1];
    if (!/^ +E: activity-alias /.test(entry) || !expected.delete(name) || !icon || icons.has(icon)
        || !/:targetActivity\([^)]+\)="com\.tauritavern\.client\.LauncherActivity"/.test(entry)
        || !entry.includes('="android.intent.action.MAIN"')
        || !entry.includes('="android.intent.category.LEANBACK_LAUNCHER"')
        || !/:exported\([^)]+\)=true\b/.test(entry)
        || entry.match(/:enabled\([^)]+\)=(true|false)\b/)?.[1] !== String(name === 'RosePath')) {
        throw new Error('Unexpected launcher component or icon in AndroidManifest.xml');
    }
    icons.add(icon);
}
if (expected.size) throw new Error('Missing launcher icons: ' + [...expected].join(', '));
NODE
expect "sdkVersion:'26'"
expect "targetSdkVersion:'36'"
expect "com.veridistavern.client.fileprovider" manifest
expect "com.tauritavern.client.AiGenerationForegroundService" manifest
grep -Fx "native-code: '$abi'" "$staging/badging" || die "Unexpected native ABIs"
unzip -p "$apk" "lib/$abi/libtauritavern_lib.so" > "$staging/lib.so"
"$llvm/bin/llvm-nm" -D --defined-only "$staging/lib.so" > "$staging/symbols"
for method in read close; do
    expect "Java_com_tauritavern_client_HostResourceBodyStream_$method" symbols
done
if [[ $profile == debug ]]; then
    expect application-debuggable
elif grep -q application-debuggable "$staging/badging"; then
    die "Release must not be debuggable"
fi

if [[ $mode == unsigned-arm64 ]]; then
    if "$sdk/apksigner" verify "$apk" > /dev/null 2>&1; then
        die "Offline signing expected an unsigned APK"
    fi
    echo "Unsigned. Offline signing and verification are required before distribution." > "$staging/signature"
else
    "$sdk/apksigner" verify --verbose --print-certs "$apk" > "$staging/signature"
    if [[ $mode == release ]] && grep -qi 'CN=Android Debug' "$staging/signature"; then
        die "A debug certificate cannot be used for release"
    fi
fi
{
    printf 'mode=%s\ncommit=%s\n' "$mode" "${GITHUB_SHA:-$(git rev-parse HEAD 2>/dev/null || echo unknown)}"
    node --version
    pnpm --version
    rustc --version
    javac -version
    grep '^Pkg.Revision' "$NDK_HOME/source.properties" "$sdk/source.properties"
    grep -E '^(package:|sdkVersion:|targetSdkVersion:|application-label:|launchable-activity:|native-code:)' "$staging/badging"
    cat "$staging/signature"
} | tee "$out/$name.txt"
mv "$apk" "$out/$name.apk"
(cd "$out" && sha256sum "$name.apk" | tee "$name.apk.sha256")
