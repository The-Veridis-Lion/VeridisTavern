"""Validate a packaged app, including the native files that will actually run."""

import argparse
import json
import plistlib
import subprocess
from pathlib import Path


def require(condition, message):
    if not condition:
        raise SystemExit(message)


def check_info(info, platform, version):
    expected = {
        "CFBundleIdentifier": "com.veridistavern.client",
        "CFBundleName": "VeridisTavern",
        "CFBundleExecutable": "VeridisTavern",
        "CFBundleShortVersionString": version,
        "CFBundleVersion": version,
    }
    if platform != "macOS":
        expected.update(CFBundleDisplayName="VeridisTavern", CFBundleSupportedPlatforms=[platform])
    for key, value in expected.items():
        require(info.get(key) == value, f"{key}: expected {value!r}, got {info.get(key)!r}")
    require("_tauritavern._tcp" in info.get("NSBonjourServices", []), "LAN discovery is missing")
    require("VeridisTavern" in info.get("NSLocalNetworkUsageDescription", ""), "Missing LAN disclosure")
    if platform == "macOS":
        return
    for key in ("NSCameraUsageDescription", "NSMicrophoneUsageDescription"):
        description = info.get(key)
        require(isinstance(description, str) and description.strip(), f"Missing iOS media disclosure: {key}")
    require("processing" in info.get("UIBackgroundModes", []), "Missing background processing mode")
    task = info["CFBundleIdentifier"] + ".ai-generation.*"
    require(task in info.get("BGTaskSchedulerPermittedIdentifiers", []), f"Missing {task}")
    for key in ("CFBundleIcons", "CFBundleIcons~ipad"):
        if key.endswith("~ipad") and key not in info:
            continue
        icons = info[key]
        require(icons["CFBundlePrimaryIcon"]["CFBundleIconName"] == "RosePath", f"Invalid {key} primary")
        alternates = {"DuskPath", "ForestPath", "DuskCurtain", "ForestCurtain", "RoseCurtain"}
        require(set(icons["CFBundleAlternateIcons"]) == alternates, f"Invalid {key} alternate icons")


def check_architectures(path, required):
    output = subprocess.check_output(["xcrun", "lipo", "-archs", path], text=True).strip()
    print(f"{path.name}: {output}")
    require(required <= set(output.split()), f"Missing architecture in {path}")


def check_app(app, platform):
    mac = platform == "macOS"
    root = app / "Contents" if mac else app
    version = json.loads((Path(__file__).resolve().parents[2] / "package.json").read_text())["version"]
    with (root / "Info.plist").open("rb") as stream:
        info = plistlib.load(stream)
    check_info(info, platform, version)
    executable = (root / "MacOS" if mac else root) / info["CFBundleExecutable"]
    if mac:
        subprocess.run(["codesign", "--verify", "--deep", "--strict", app], check=True)
        required = {"arm64", "x86_64"}
        check_architectures(executable, required)
        # Frameworks can contain extensionless Mach-O executables. Check the real
        # files under Versions/, not their convenience symlinks.
        for path in root.rglob("*"):
            if path.is_symlink() or not path.is_file() or path == executable:
                continue
            if path.suffix == ".dylib" or (
                path.stat().st_mode & 0o111
                and "Mach-O" in subprocess.check_output(["file", "-b", path], text=True)
            ):
                check_architectures(path, required)
    else:
        check_architectures(executable, {"arm64"})
        build = subprocess.check_output(["xcrun", "vtool", "-show-build", executable], text=True)
        expected = "IOSSIMULATOR" if platform == "iPhoneSimulator" else "IOS"
        require(any(line.split() == ["platform", expected] for line in build.splitlines()),
                f"Expected a {platform} executable, got:\n{build}")
    print(f"Verified {info['CFBundleIdentifier']} {version} ({platform})")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("app", type=Path)
    parser.add_argument("platform", choices=["iPhoneOS", "iPhoneSimulator", "macOS"])
    args = parser.parse_args()
    check_app(args.app, args.platform)
