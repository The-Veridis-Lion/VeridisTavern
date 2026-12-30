#!/usr/bin/env python3
"""Verify a local HarmonyOS NEXT 1.1.2 candidate and its SHA-256 sidecar."""

import argparse
import hashlib
import json
from pathlib import Path
import runpy
from zipfile import ZipFile


def verify(path):
    source = Path(__file__).resolve().parent / 'source'
    validator = runpy.run_path(str(source / 'scripts/ohos/validate-hap.py'))
    digest = validator['validate_hap'](path, 'aarch64-unknown-linux-ohos', '1.1.2')
    sidecar = path.with_name(path.name + '.sha256')
    if sidecar.read_text(encoding='ascii').split() != [digest, path.name]:
        raise ValueError(f'SHA-256 sidecar does not match {path.name}')

    with ZipFile(path) as archive:
        manifest = json.loads(archive.read('module.json'))
        summary = json.loads(archive.read('pack.info'))['summary']
        libraries = [name for name in archive.namelist() if name.endswith('.so')]
        with archive.open('libs/arm64-v8a/libtauritavern_lib.so') as native_library:
            library_digest = hashlib.file_digest(native_library, 'sha256').hexdigest()

    app, module = manifest['app'], manifest['module']
    if not (app['versionCode'] == 1001002 and app['compileSdkType'] == 'HarmonyOS'
            and app['minAPIVersion'] == app['targetAPIVersion'] == 60000020):
        raise ValueError(f'Unexpected versionCode or API metadata in {path.name}')
    if not (summary['app']['bundleName'] == app['bundleName']
            and summary['app']['version'] == {'name': app['versionName'], 'code': app['versionCode']}
            and summary['modules'][0]['apiVersion']['compatible'] == 20
            and summary['modules'][0]['apiVersion']['target'] == 20):
        raise ValueError(f'Pack metadata does not match the application in {path.name}')
    if not (module['type'] == 'entry' and module['mainElement'] == 'EntryAbility'
            and {entry['name'] for entry in module['requestPermissions']} == {'ohos.permission.INTERNET'}):
        raise ValueError(f'Unexpected Ability or permissions in {path.name}')

    print(json.dumps({'file': path.name, 'bytes': path.stat().st_size, 'sha256': digest,
                      'bundleName': app['bundleName'], 'versionName': app['versionName'],
                      'versionCode': app['versionCode'], 'sdk': app['compileSdkVersion'],
                      'api': 20, 'abi': 'arm64-v8a', 'arkts': 'ets/modules.abc',
                      'entryAbility': module['mainElement'], 'libraries': libraries,
                      'nativeLibrarySha256': library_digest,
                      'permissions': module['requestPermissions']}, indent=2))


if __name__ == '__main__':
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument('hap', type=Path)
    verify(cli.parse_args().hap)
