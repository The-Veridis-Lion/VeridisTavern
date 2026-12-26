<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/veridis/banner-dark.png">
    <img src="docs/images/veridis/banner.png" width="100%" alt="VeridisTavern">
  </picture>
</p>

<p align="center"><a href="README.md">简体中文</a> · <strong>English</strong></p>

<p align="center">
  <strong>Pick up the story where you left off.</strong><br>
  Bring your SillyTavern characters and conversations to your phone or computer.
</p>

<p align="center"><sub>With thanks to　<a href="https://github.com/SillyTavern/SillyTavern">SillyTavern</a> · <a href="https://github.com/Darkatse/TauriTavern">TauriTavern</a> · <a href="https://tauri.app/">Tauri</a></sub></p>

<p align="center">
  <a href="https://github.com/The-Veridis-Lion/VeridisTavern/releases/download/v1.0.2/VeridisTavern-1.0.2-Windows-x64-Setup.exe"><img width="154" src="docs/images/veridis/windows.svg" alt="Download Windows"></a>
  <a href="https://github.com/The-Veridis-Lion/VeridisTavern/releases/download/v1.0.2/VeridisTavern-1.0.2-macOS-Universal.dmg"><img width="154" src="docs/images/veridis/macos.svg" alt="Download macOS"></a>
  <a href="https://github.com/The-Veridis-Lion/VeridisTavern/releases/download/v1.0.2/VeridisTavern-1.0.2-Android-arm64-v8a.apk"><img width="154" src="docs/images/veridis/android.svg" alt="Download Android"></a>
  <a href="https://github.com/The-Veridis-Lion/VeridisTavern/releases/download/v1.0.2/VeridisTavern-1.0.2-iPhone.ipa"><img width="154" src="docs/images/veridis/iphone.svg" alt="Download iPhone"></a>
</p>
<p align="center"><sub>Choose your platform to download · <a href="https://github.com/The-Veridis-Lion/VeridisTavern/releases/tag/v1.0.2">Version 1.0.2</a></sub></p>

**Before installing**　The Windows installer is unsigned. The Mac app supports Apple silicon and Intel. It has not been notarized by Apple, so macOS may block it. Android requires an ARM64 phone. The iPhone app requires signing with your Apple Account.

<details>
<summary><strong>How do I start chatting?</strong></summary>

- **Windows**　Run the EXE, follow the installer, then open VeridisTavern from Start.
- **macOS**　Open the DMG and drag VeridisTavern to Applications. If a warning appears, see [Apple’s guidance](https://support.apple.com/en-us/102445).
- **Android**　Open the APK and follow the installation prompts.
- **iPhone**　Save the IPA to Files. In [AltStore Classic](https://faq.altstore.io/altstore-classic/your-altstore), use **My Apps → ＋** to select and sign it.

Open **API Connections**, choose your model provider, enter your key and connect. Choose or import a card in **Character Management** to send your first message. You’ll need your own model service.

</details>

<details>
<summary><strong>How do I bring my chats over?</strong></summary>

1. In SillyTavern, download a backup from **User Settings → Account**. Transfer the ZIP to your new device without unpacking it.
2. Open **Extensions → Data Migration** in VeridisTavern. If you already have chats here, export a backup first.
3. Choose the option to import a data archive and select your ZIP. Files at matching paths will be replaced. Backups may contain keys, so keep them private.

Each device keeps its own data. Back up before updating or switching devices.

</details>

## See the conversation about 13 seconds sooner

We opened the same character card with five interactive panels and the same 11 extensions enabled. After picking the character, the text appeared in **0.96 seconds, down from 14.10 seconds**.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/veridis/time-en-dark.svg">
    <img src="docs/images/veridis/time-en.svg" width="100%" alt="SillyTavern 1.20.1 vs VeridisTavern 1.0.2. Text after selection 14.10 → 0.96 s. Latest panel 14.75 → 1.61 s. Text including page setup 17.04 → 5.19 s.">
  </picture>
</p>

<sub>Medians of six offline runs per version on one Windows PC using a mobile WebKit view. Results apply to this card. Page setup alone took longer (3.02 → 4.28 s) and is included in the third comparison.</sub>

## Get an interrupted reply back

Reopen the conversation after an unexpected exit. If a draft is available, choose **Append reply** to restore the saved text. Drafts last **7 days**. For continuations, alternate replies or edited messages, you can copy the draft instead.

<p align="center">
  <a href="docs/images/veridis/story.png"><img src="docs/images/veridis/story.png" width="42%" alt="Example conversation with a custom theme"></a>
  <a href="docs/images/veridis/draft.png"><img src="docs/images/veridis/draft.png" width="42%" alt="Restore a saved draft"></a>
  <br><sub>Example conversation with a custom theme</sub>
</p>

---

[Build an extension](docs/ExtensionDEV.md) · [Build from source](BUILD.md#en) · [Credits](docs/NOTICE.md) · [AGPL-3.0](LICENSE)
