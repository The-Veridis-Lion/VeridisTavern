#!/usr/bin/env bash
set -euo pipefail

# The pinned OHOS CLI also requests the unused desktop-style binary by default.
# The HAP's EntryAbility uses only the shared library.
if [[ ${1:-} == build && $* == *-unknown-linux-ohos* && $* == *tauritavern/Cargo.toml* ]]; then
  printf 'Building the HAP shared library with cargo build --lib\n' >&2
  exec "$VERIDIS_CARGO_EXECUTABLE" build --lib "${@:2}"
fi

exec "$VERIDIS_CARGO_EXECUTABLE" "$@"
