#!/usr/bin/env bash
set -euo pipefail

work=${1:?Provide the in-image build work path}
target="$work/source/src-tauri/target/aarch64-unknown-linux-ohos/release"
hap="$work/source/src-tauri/crates/tauritavern/gen/ohos/entry/build/default/outputs/default/entry-default-unsigned.hap"
/usr/bin/python3 -B -c '
from shutil import copyfileobj
import sys
from zipfile import ZipFile
with ZipFile(sys.argv[1]) as archive, archive.open("libs/arm64-v8a/libtauritavern_lib.so") as library:
    copyfileobj(library, sys.stdout.buffer)
' "$hap" | /usr/local/bin/node /input/verify-embedded.mjs \
  /input/source/src "$work/source/src" "$target/build" /input/source-record.json
sha256sum -- "$hap"

java_home=/usr/lib/jvm/java-21-openjdk-amd64
jar=/opt/harmony/command-line-tools/sdk/default/openharmony/toolchains/lib/hap-sign-tool.jar
signature_output=$(env "JAVA_HOME=$java_home" "LD_LIBRARY_PATH=$java_home/lib:$java_home/lib/server" \
  "$java_home/bin/java" -jar "$jar" verify-app -inFile "$hap" -outCertChain /tmp/veridis-112-cert.cer \
  -outProfile /tmp/veridis-112-profile.p7b 2>&1) && {
    printf 'The candidate unexpectedly contains a signing block:\n%s\n' "$signature_output" >&2
    exit 1
  }
printf '%s\n' "$signature_output"
grep -qF 'No Hap Signing Block before ZIP Central Directory' <<< "$signature_output"
