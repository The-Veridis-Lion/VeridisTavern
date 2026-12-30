#!/usr/bin/env bash
set -euo pipefail

root=$(cd -- "$(dirname -- "$0")" && pwd)
previous=${1:?Provide the previous build snapshot}
python3 -B - "$root" "$previous" <<'PY'
import json
from pathlib import Path
import subprocess
import sys

root, work = map(Path, sys.argv[1:])
ohos = root / 'source/scripts/ohos'
pins = {
    work / 'dependencies/runtime' / name: pin
    for name, pin in json.loads((ohos / 'tauri-pins.json').read_bytes()).items()
}
pins[work / 'dependencies/plugins'] = json.loads((ohos / 'plugins-pin.json').read_bytes())
for checkout, pin in pins.items():
    actual = subprocess.check_output(['git', '-C', str(checkout), 'rev-parse', 'HEAD'], text=True).strip()
    if actual != pin['revision']:
        raise SystemExit(f"Unexpected pinned commit for {pin['repository']}: {actual}")
    print(f"{pin['repository']} {actual}")
PY
