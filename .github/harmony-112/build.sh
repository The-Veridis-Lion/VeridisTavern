#!/usr/bin/env bash
set -euo pipefail

root=$(cd -- "$(dirname -- "$0")" && pwd)
arch=${1:-aarch64}
case "$arch" in
  aarch64) abi=arm64-v8a ;;
  x86_64) abi=x86_64 ;;
  *) printf 'Usage: %s [aarch64|x86_64] [output-directory]\n' "$0" >&2; exit 2 ;;
esac
output=${2:-$root/artifacts}
mkdir -p -- "$output"
output=$(cd -- "$output" && pwd)

: "${HARMONY_TOOLS_DIR:?Run with the pinned HarmonyOS toolchain}"
export PATH="$HARMONY_TOOLS_DIR/command-line-tools/bin:$PATH"
command -v cargo pnpm hvigorw ohrs python3 >/dev/null

work=${VERIDIS_HARMONY_RESUME_WORK:-}
if [[ -z $work ]]; then
  work=$(mktemp -d /tmp/veridis-build.XXXXXX)
  cp -R -- "$root/source" "$work/source"
fi
printf 'HarmonyOS build work directory: %s\n' "$work"
cd "$work/source"
export TARGET_TRIPLE="$arch-unknown-linux-ohos"
export VERIDIS_HARMONY_DEPS="$work/dependencies"
export TAURITAVERN_BUILD_BRANCH=harmony-112
export TAURITAVERN_BUILD_REVISION
TAURITAVERN_BUILD_REVISION=$(node -p 'require(process.argv[1]).releaseSourceCommit' "$root/source-record.json")

if [[ -z ${VERIDIS_HARMONY_RESUME_WORK:-} ]]; then
  pnpm install --frozen-lockfile
  python3 -B scripts/ohos/prepare.py
  bash "$root/verify-pins.sh" "$work"
fi
source scripts/ohos/env.sh
host=src-tauri/crates/tauritavern
export VERIDIS_CARGO_EXECUTABLE
VERIDIS_CARGO_EXECUTABLE=$(command -v cargo)
mkdir -p -- "$work/cargo-bin"
install -m 0755 -- "$root/cargo-library.sh" "$work/cargo-bin/cargo"
export PATH="$work/cargo-bin:$PATH"
pnpm ohos build --ci --target "$arch" --config "$host/tauri.ohos.conf.json"

hap="$host/gen/ohos/entry/build/default/outputs/default/entry-default-unsigned.hap"
version=$(node -p 'require("./package.json").version')
name="VeridisTavern-$version-HarmonyOS-NEXT-$abi-unsigned.hap"
python3 -B scripts/ohos/validate-hap.py --target "$TARGET_TRIPLE" --version "$version" "$hap"
install -m 0644 -- "$hap" "$output/$name"
(cd "$output" && sha256sum -- "$name" > "$name.sha256")
