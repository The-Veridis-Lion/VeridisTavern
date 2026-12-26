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
  <a href="https://github.com/The-Veridis-Lion/VeridisTavern/releases/download/v1.0.3/VeridisTavern-1.0.3-Windows-x64-Setup.exe"><img width="154" src="docs/images/veridis/windows.svg" alt="Download Windows"></a>
  <a href="https://github.com/The-Veridis-Lion/VeridisTavern/releases/download/v1.0.3/VeridisTavern-1.0.3-macOS-Universal.dmg"><img width="154" src="docs/images/veridis/macos.svg" alt="Download macOS"></a>
  <a href="https://github.com/The-Veridis-Lion/VeridisTavern/releases/download/v1.0.3/VeridisTavern-1.0.3-Android-arm64-v8a.apk"><img width="154" src="docs/images/veridis/android.svg" alt="Download Android"></a>
  <a href="https://github.com/The-Veridis-Lion/VeridisTavern/releases/download/v1.0.3/VeridisTavern-1.0.3-iPhone.ipa"><img width="154" src="docs/images/veridis/iphone.svg" alt="Download iPhone"></a>
</p>
<p align="center"><sub>Choose your platform to download · <a href="https://github.com/The-Veridis-Lion/VeridisTavern/releases/tag/v1.0.3">Release notes for 1.0.3</a></sub></p>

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

## Pick up your desktop chat on your phone

Keep VeridisTavern open on Windows or Mac and turn on **LAN web access**. Connect your phone to the same home Wi-Fi and chat in your browser. **No app to install. No IP address to type.**

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/readme/phone-en-dark.png">
    <img src="assets/readme/phone-en.png" width="100%" alt="Scan, request access and match all six digits before approving on your computer.">
  </picture>
</p>

**Set up the certificate once.** As long as the address stays the same and your phone still trusts the valid certificate, there’s no need to reinstall it. Each time you connect, scan the QR code and tap **Request access**. Match the six digits on both screens, then approve on your computer. **You don’t need to type the code.**

<details>
<summary><strong>How do I connect for the first time?</strong></summary>

1. On your computer, open **VeridisTavern Settings → LAN web access → Manage phone access**. Choose **Prepare certificate**, then **Export public certificate**. Transfer the `.cer` file privately to your own phone.
2. Open the certificate details on your phone. Compare the entire SHA-256 fingerprint with the one on your computer. Trust the certificate in your phone’s system settings only if they match. **Stop if the fingerprints differ, verification is unavailable or your browser shows a certificate warning.**
3. Web access is off by default. Start it on your computer and confirm the address. On your phone, scan the QR code or open the link shown on your computer. Tap **Request access**. Your computer detects the phone’s IP address automatically.
4. Make sure you sent the request and both screens show the same six digits. On your computer, select **Allow and hand over control** and confirm. Only one device can edit at a time. When you’re done, wait for **Saved on computer**, then tap **End session**.

</details>

### Read the conversation sooner on your phone

Your phone shows the chat text first and loads images as you scroll near them. Your computer handles replies and saves the chat, so your phone can skip loading the full character card and its extensions.

In our mobile simulation, we tapped the same character on both connected pages. The same passage appeared after **14.51 seconds** in SillyTavern and **1.29 seconds** in VeridisTavern. When the chat was already open on the computer, the passage appeared **1.63 seconds** after approval.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/readme/phone-time-en-dark.png">
    <img src="assets/readme/phone-time-en.png" width="100%" alt="From character selection to text on the phone, SillyTavern 1.20.1 took 14.51 s and VeridisTavern 1.0.3 took 1.29 s, saving 13.22 s. Chat data fell from 17.24 MB to 63.2 KB.">
  </picture>
</p>

<sub>Medians of six runs per scenario in a simulated mobile browser on one Windows PC, with automatic scrolling to the same passage. SillyTavern ran 11 extensions in the phone view. VeridisTavern ran them on the computer. Its phone page showed 8 of 31 entries and skipped 23 marked as system messages. Interactive panels stay on the computer and some markup may appear on the phone. Sizes cover one uncompressed chat response. No physical phone or Wi-Fi traffic was measured.</sub>

## Faster access to interactive panels in the full app

We compared SillyTavern 1.20.1 and **VeridisTavern 1.0.2** using the same character card with five interactive panels and the same 11 extensions. After character selection, text appeared in **0.96 seconds, down from 14.10**. The latest panel was ready in **1.61 seconds, down from 14.75**.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/veridis/time-en-dark.svg">
    <img src="docs/images/veridis/time-en.svg" width="100%" alt="SillyTavern 1.20.1 vs VeridisTavern 1.0.2. Text after selection 14.10 → 0.96 s. Latest panel 14.75 → 1.61 s. Text including page setup 17.04 → 5.19 s.">
  </picture>
</p>

<sub>Medians of six offline runs per version on one Windows PC using a mobile WebKit view. Results apply to this card. Page setup alone took longer (3.02 → 4.28 s) and is included in the third comparison.</sub>

## Get an interrupted reply back

Version 1.0.3 restores the **Append reply** option for eligible drafts that previously appeared as copy-only after a restart. Reopen the original chat and choose **Append reply** to restore the saved text. Drafts last **7 days**. For continuations, alternate replies or edited messages, you can copy the draft instead.

<p align="center">
  <a href="docs/images/veridis/story.png"><img src="docs/images/veridis/story.png" width="42%" alt="Example conversation with a custom theme"></a>
  <a href="docs/images/veridis/draft.png"><img src="docs/images/veridis/draft.png" width="42%" alt="Restore a saved draft"></a>
  <br><sub>Example conversation with a custom theme</sub>
</p>

---

[Build an extension](docs/ExtensionDEV.md) · [Build from source](BUILD.md#en) · [Credits](docs/NOTICE.md) · [AGPL-3.0](LICENSE)
