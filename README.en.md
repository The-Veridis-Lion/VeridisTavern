<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/veridis/banner-dark.png">
    <img src="docs/images/veridis/banner.png" width="100%" alt="VeridisTavern">
  </picture>
</p>

<p align="center"><a href="README.md">简体中文</a> · <strong>English</strong></p>

<p align="center">
  <strong>A Tavern client built for long chats, complex character cards, and playing across devices.</strong><br>
  Bring your character cards. Pick up your story where you left off.
</p>

<p align="center">
  Built on <a href="https://github.com/Darkatse/TauriTavern">TauriTavern</a>. A big thank you to the developers of
  <a href="https://github.com/SillyTavern/SillyTavern">SillyTavern</a>,
  <a href="https://github.com/Darkatse/TauriTavern">TauriTavern</a>, and
  <a href="https://tauri.app/">Tauri</a>!
</p>

<p align="center">
  <a href="https://github.com/The-Veridis-Lion/VeridisTavern/releases/download/v1.1.0/VeridisTavern-1.1.0-Windows-x64-Setup.exe"><img width="154" src="docs/images/veridis/windows.svg" alt="Download for Windows"></a>
  <a href="https://github.com/The-Veridis-Lion/VeridisTavern/releases/download/v1.1.0/VeridisTavern-1.1.0-macOS-Universal.dmg"><img width="154" src="docs/images/veridis/macos.svg" alt="Download for macOS"></a>
  <a href="https://github.com/The-Veridis-Lion/VeridisTavern/releases/download/v1.1.0/VeridisTavern-1.1.0-Android-arm64-v8a.apk"><img width="154" src="docs/images/veridis/android.svg" alt="Download for Android"></a>
  <a href="https://github.com/The-Veridis-Lion/VeridisTavern/releases/download/v1.1.0/VeridisTavern-1.1.0-iPhone.ipa"><img width="154" src="docs/images/veridis/iphone.svg" alt="Download for iPhone"></a>
  <a href="https://github.com/The-Veridis-Lion/VeridisTavern/releases/download/v1.1.0/VeridisTavern-1.1.0-HarmonyOS-NEXT-arm64-v8a-unsigned.hap"><img width="154" src="docs/images/veridis/harmonyos.svg" alt="Download for HarmonyOS"></a>
</p>

<p align="center">
  <a href="https://github.com/The-Veridis-Lion/VeridisTavern/releases/download/v1.1.0/VeridisTavern-1.1.0-Windows-x64-Portable.zip">Windows portable</a> ·
  <a href="docs/Changes-1.1.0.en.md">What's new in 1.1.0</a> ·
  <a href="docs/Guide.en.md">User guide</a> ·
  <a href="https://docs.google.com/forms/d/e/1FAIpQLScxarD1kDH9K92EQIlzhECnR2ln9VhiJRnUWUn22M2ObOKw_w/viewform?usp=publish-editor">Report an issue</a>
</p>

## What makes it different?

🐾 **Faster loading for complex cards and long chats:** reworked chat storage, message rendering, and variable handling to cut repeated parsing and rendering.  
🐾 **Optimized for popular extensions:** performance improvements for Tavern Helper, complex frontends, and multi-panel messages.  
🐾 **Automatic incremental sync across devices:** discover paired devices on startup, sync changes, and keep divergent story branches separate.  
🐾 **Lighter mobile web access:** bundle frontend resource requests and reduce repeated transfers, while the computer handles model generation and chat storage.  
🐾 **Recover interrupted generations:** retrieve unfinished replies after an unexpected exit or restart.  
🐾 **Extension developer friendly:** common APIs, endpoints, events, and calling conventions aligned with SillyTavern, with documentation in Chinese and English.

## Less waiting, more chatting

In one everyday-use comparison, SillyTavern started in **42.67 seconds** and VeridisTavern in **7.44 seconds**. That's 35 seconds less waiting, with smoother scrolling through long conversations.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/readme/startup-en-dark.png">
    <img src="assets/readme/startup-en.png" width="680" alt="Everyday startup comparison: 42.67 seconds versus 7.44 seconds">
  </picture>
</p>

### Faster even with complex cards and interactive panels

Using the same card with 5 interactive panels and the same 11 extensions, VeridisTavern 1.0.2 brought the time from selecting the card to seeing its text down from **14.10 seconds to 0.96 seconds**, and the nearest interactive panel from **14.75 seconds to 1.61 seconds**.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/veridis/time-en-dark.svg">
    <img src="docs/images/veridis/time-en.svg" width="600" alt="Complex character card loading comparison: SillyTavern 1.20.1 vs. VeridisTavern 1.0.2">
  </picture>
</p>

The full mobile web interface in 1.0.4 also bundles frontend modules. In one paired test, main-page requests dropped from 760 to 353, and the first text appeared in 7.44 seconds instead of 8.84.

<sub><a href="docs/Timings.en.md">Full benchmark results and methodology</a></sub>

<details>
<summary><strong>Under the hood</strong></summary>

- Chat storage and message variable parsing
- Long-chat rendering and alternative response management
- Interactive panel loading and lifecycle
- Regex, quick replies, and settings persistence
- Device synchronization and interrupted generation recovery

</details>

## Pick up the same story on another device

### VeridisTavern installed on both devices?

Enable Cross-device Continuity and pair them once. When you open the app on the same trusted local network, it can automatically discover paired devices and synchronize only the changes. Changes merge in both directions, with the same selectable data scope for manual and automatic sync. If your stories diverge, their separate branches are preserved rather than overwriting each other.

### No app on your phone?

Enable LAN Web Access on Windows or macOS, connect your phone to the same Wi-Fi, scan the QR code, and approve it on the computer. Continue an existing one-to-one chat in the full browser interface, view interactive panels, switch alternative replies, and edit messages and lorebooks. Your model connection and chat data stay on the computer.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/readme/phone-en-dark.png">
    <img src="assets/readme/phone-en.png" width="100%" alt="Pairing a phone with the desktop app">
  </picture>
</p>

- **HTTP:** no certificate installation, for trusted home networks.
- **HTTPS:** encrypted connection, with valid certificates reused after initial setup.
- Remember paired browsers, reconnect after a brief disconnect or screen lock, and revoke authorization whenever needed.

[Mobile web access and device continuity guide](docs/Guide.en.md)

## An interruption doesn't mean starting over

The app closes halfway through a generation? Return to the original chat and recover the text already received. Eligible drafts can be appended directly, and other drafts can be copied. Drafts are kept for 7 days.

<p align="center">
  <a href="docs/images/veridis/story-en.png"><img src="docs/images/veridis/story-en.png" width="42%" alt="VeridisTavern chat interface"></a>
  <a href="docs/images/veridis/draft-en.png"><img src="docs/images/veridis/draft-en.png" width="42%" alt="Recovering an interrupted reply"></a>
</p>

## Built with extension developers in mind

We aim to align common SillyTavern APIs, HTTP endpoints, events, and frontend calling conventions. Ordinary frontend extensions should not need a separate implementation for VeridisTavern. Extensions that depend on Node.js, server-side plugins, or platform-specific capabilities may need additional adaptation.

- [API reference (English)](docs/API/README.en.md) · [API 参考（中文）](docs/API/README.md)
- [Extension development (English)](docs/ExtensionDEV.en.md) · [插件开发指南（中文）](docs/ExtensionDEV.md)

**VeridisRewrite** is also available in a separately maintained [VeridisTavern edition](https://github.com/The-Veridis-Lion/Veridis-Rewrite-VeridisTavern), with rule-based replacements, targeted AI rewrites, diff previews, and individual undo. [Install or update 3.6.3](docs/Rewrite.en.md).

## Install and migrate

- **Windows:** run the EXE installer or extract and launch the portable edition.
- **macOS:** open the DMG and drag the app into Applications. Supports both Apple silicon and Intel.
- **Android:** install the ARM64 APK.
- **iPhone:** download the IPA and sign it with AltStore or Sideloadly.
- **HarmonyOS NEXT:** unsigned test HAP; requires a matching certificate and profile.

[Installation and usage guide](docs/Guide.en.md) · [Illustrated iPhone signing guide (Chinese)](https://docs.google.com/document/d/15UIQJF3X31NdXtbjE6JEnxiZlgLIPxy6Thwk0MIc3P8/edit)

Already using SillyTavern? Export your backup from User Settings → Account, then import the original ZIP through Extensions → Data Migration in VeridisTavern to bring over your cards and chats.

Configure your own model provider under API Connections, and you're ready to chat. Check for updates in Extensions → VeridisTavern Version.

Found a bug? Please use the [feedback form](https://docs.google.com/forms/d/e/1FAIpQLScxarD1kDH9K92EQIlzhECnR2ln9VhiJRnUWUn22M2ObOKw_w/viewform?usp=publish-editor).

---

[User guide](docs/Guide.en.md) · [Build from source](BUILD.md#en) · [Acknowledgments and licenses](docs/NOTICE.md) · [AGPL-3.0](LICENSE)
