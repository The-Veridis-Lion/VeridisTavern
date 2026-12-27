# 从源码构建 VeridisTavern

[简体中文](#zh) · [English](#en)

<a id="zh"></a>

## 构建准备

安装 Git、Node.js 24、pnpm 11.22.0 和 Rust stable（通过 rustup）。在仓库根目录运行对应平台的命令。首次构建需要联网下载依赖。

**可选**　构建 1.0.4 时，可在同一 Bash 终端先核对版本号并设置四端通用的 Rust 编译参数。跳过这一步会使用项目默认值。

```bash
node scripts/ci/verify-release-version.mjs v1.0.4
export CARGO_PROFILE_RELEASE_LTO=false
export CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16
export CARGO_INCREMENTAL=0
```

### Windows x64

安装 Visual Studio 的“使用 C++ 的桌面开发”工作负载和 Windows SDK，使用 MSVC 版 Rust。在 Git Bash 中运行以下命令。安装程序生成在 `src-tauri/target/release/bundle/nsis/`。

```bash
pnpm install --frozen-lockfile
node scripts/tauri-app.mjs --prepare-frontend build --bundles nsis -- --locked
```

另建免安装版时，启用 `portable` 特性。将生成的 VeridisTavern.exe 放在独立可写目录，程序在同目录保存资料。

```bash
node scripts/tauri-app.mjs --prepare-frontend build --features portable --no-bundle -- --locked
```

### Android ARM64

使用 Ubuntu 24.04 x86_64、JDK 21、Android SDK 36、Platform Tools、Build Tools 36.0.0 和 NDK r29。将 `JAVA_HOME`、`ANDROID_HOME` 和 `NDK_HOME` 分别指向 JDK、SDK 和 NDK 目录，确认 `java -version` 显示 21。

```bash
sudo apt-get update
sudo apt-get install -y build-essential pkg-config cmake libclang-dev unzip \
  libglib2.0-dev libgtk-3-dev libwebkit2gtk-4.1-dev
rustup target add aarch64-linux-android
pnpm install --frozen-lockfile
bash scripts/platforms/android-build.sh unsigned-arm64
```

`dist/android/` 内的 APK 需用自己的密钥签名后安装。仅在本机试用时，可将最后一行的 `unsigned-arm64` 改为 `debug-arm64`，生成带调试签名的 APK。请将正式密钥保存在仓库外，后续更新沿用同一把密钥。

### macOS 和 iPhone

在 Mac 上安装完整的 Xcode 和 Python 3。用 `xcodebuild -version` 确认当前工具链，两个平台均可使用 Xcode 27.2。脚本会安装依赖和所需的 Rust 目标，将成品和 SHA-256 校验文件放入 `../vt-build/`。如已存在同名文件，请指定新的输出目录。

**macOS** 需要 Xcode 26 或更高版本，生成兼容 Apple 芯片和 Intel 的通用 DMG。应用使用临时签名，未经 Apple 公证。

```bash
bash scripts/platforms/macos-build.sh ../vt-build
```

**iPhone** 需要 Apple 芯片 Mac 和包含 iOS 27 或更高版本 SDK 的 Xcode。生成的 IPA 需自行签名后安装。

```bash
bash scripts/platforms/ios-build.sh device ../vt-build
```

---

<a id="en"></a>

## Build VeridisTavern from source

Install Git, Node.js 24, pnpm 11.22.0 and stable Rust through rustup. Run the commands for your platform from the repository root. The first build downloads dependencies.

**Optional**　For 1.0.4, run these commands in the same Bash session to check version numbers and set Rust build options for all four platforms. Skip this step to use the project defaults.

```bash
node scripts/ci/verify-release-version.mjs v1.0.4
export CARGO_PROFILE_RELEASE_LTO=false
export CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16
export CARGO_INCREMENTAL=0
```

### Windows x64

Install the Visual Studio **Desktop development with C++** workload, the Windows SDK and the MSVC Rust toolchain. Run these commands in Git Bash. The installer appears in `src-tauri/target/release/bundle/nsis/`.

```bash
pnpm install --frozen-lockfile
node scripts/tauri-app.mjs --prepare-frontend build --bundles nsis -- --locked
```

For a portable build, enable the `portable` feature. Put the resulting VeridisTavern.exe in a writable directory of its own. The app keeps its data there.

```bash
node scripts/tauri-app.mjs --prepare-frontend build --features portable --no-bundle -- --locked
```

### Android ARM64

Use Ubuntu 24.04 x86_64 with JDK 21, Android SDK 36, Platform Tools, Build Tools 36.0.0 and NDK r29. Set `JAVA_HOME`, `ANDROID_HOME` and `NDK_HOME` to the JDK, SDK and NDK directories respectively. Check that `java -version` reports 21.

```bash
sudo apt-get update
sudo apt-get install -y build-essential pkg-config cmake libclang-dev unzip \
  libglib2.0-dev libgtk-3-dev libwebkit2gtk-4.1-dev
rustup target add aarch64-linux-android
pnpm install --frozen-lockfile
bash scripts/platforms/android-build.sh unsigned-arm64
```

Sign the APK in `dist/android/` with your own key before installing it. For local testing, replace `unsigned-arm64` with `debug-arm64` to build a debug-signed APK. Keep your release key outside the repository and reuse it for updates.

### macOS and iPhone

Install the full Xcode app and Python 3 on a Mac. Run `xcodebuild -version` to check the active toolchain. Xcode 27.2 works for both platforms. The scripts install dependencies and Rust targets, then save each package and its SHA-256 checksum in `../vt-build/`. Choose a new output directory if a file with the same name already exists.

**macOS** requires Xcode 26 or later. The universal DMG contains an ad hoc signed app for Apple silicon and Intel. The app is unnotarized.

```bash
bash scripts/platforms/macos-build.sh ../vt-build
```

**iPhone** requires an Apple silicon Mac and Xcode with the iOS 27 SDK or newer. Sign the IPA before installing it.

```bash
bash scripts/platforms/ios-build.sh device ../vt-build
```
