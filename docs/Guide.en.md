# VeridisTavern user guide

**English** · [简体中文](Guide.md)

This guide covers version 1.0.4. To get started, set up a model under **API Connections**, then select or import a character card from the character panel. If the card requires third-party extensions, install them in the app as directed by the card author.

## Continue a desktop chat in your phone browser

Open VeridisTavern on Windows or macOS and connect both devices to the same trusted local network. Once paired, your phone opens the full web interface. Continue a one-to-one chat, view interactive panels or edit World Info without installing a phone app. Keep the desktop app running.

On the computer, open **VeridisTavern Settings → LAN web access → Manage phone access**. Web access is off by default. Choose **Protocol** and **Network address**. You can leave the port at its default.

| Protocol | Default port | Before connecting |
| --- | --- | --- |
| **HTTPS (default)** | `8443` | Encrypts traffic. On first use, set up trust for this computer’s certificate on your phone. |
| **HTTP** | `8080` | No certificate needed. Use only on a trusted home network. Traffic is unencrypted, so others on the network could read or change chats and device credentials. |

<details>
<summary><strong>How do I set up HTTPS for the first time?</strong></summary>

1. Select the computer’s address and let the app look for a certificate. If none is available, choose **Prepare certificate**. Skip installation if your phone already trusts the same valid certificate.
2. Select **Export public certificate (.cer)** and transfer that file privately to your phone. Compare the entire SHA-256 fingerprint in the certificate details with the one on the computer. **Install and trust the certificate only if they match exactly.** Stop if you cannot verify the fingerprint, the values differ or the browser shows a certificate warning.
3. On iPhone, after installing the profile, go to **Settings → General → About → Certificate Trust Settings**. Enable full trust for the root certificate you verified. See [Apple’s instructions](https://support.apple.com/en-us/102390).

</details>

**First pairing with either protocol**

1. On the computer, select **Start web access**. Check the address and protocol in the dialog, then confirm.
2. Scan the QR code or open the full address in your preferred phone browser. Tap **Request access**.
3. Compare the six digits on both screens. **No typing is needed.** If you made the request and the digits match, select **Allow and hand over control** on the computer and confirm the permission dialog.

**Next time**　Open the same address in the paired browser. It reconnects automatically when the desktop is free. If the page says **Control returned to the computer**, tap **Request access**. HTTP and HTTPS have separate pairings.

**When finished**　Choose **Return control to computer** in the phone’s chat menu. The browser stays paired. To remove its access, open **Cross-device continuity → Pair & manage devices** on the computer, find the **Browser** entry and select **Revoke access**.

### Choosing an address or switching protocols

If the computer has several addresses, choose the local IPv4 address on the phone’s subnet. Ports 1024 through 65535 are supported. If a firewall prompts you, allow access only on the trusted local network.

To change protocol, address or port, return control from the phone and select **Stop web access** on the desktop. Make the change, start the service again and open the new address shown. Changing just the port usually preserves pairing. A new computer IP, a different browser or clearing site data can require a new pairing.

HTTPS looks in the current data folder for a valid certificate for the selected address. Check the fingerprint again if you change the computer’s address or use a separate installation. Transfer only the public `.cer` file. Keep private keys on the computer.

### Reconnecting after a screen lock or interruption

Return to the original tab and allow it to retry. If prompted, copy unsaved text before tapping to resume. Refresh the original page if necessary. You can leave `/full` in the address. After restarting the computer, start web access again.

Only one side can edit at a time. If the phone stays on **Resuming**, finish any edit, generation or sync on the desktop. If **Another page is connected**, return control from that page. The desktop can also **Take back control**, but forced handoff may discard unsaved edits on the phone. Closing the management window leaves web access running.

If the address is unreachable, check the protocol, computer IP and port first. Then check the phone’s local network permission, network isolation and the desktop firewall. With HTTPS, check certificate trust too.

### What can I do on the web?

The browser uses the chat completion model connected on the desktop. Continue existing one-to-one chats, edit messages, swipe between replies or edit World Info. Use the native app for new chats, group writes, full character management and installing extensions. Settings and theme changes apply only to the current page. Web permissions and network conditions can affect external scripts.

## Continue between two native apps

Open **VeridisTavern Settings → Cross-device continuity** on both devices and enable it. Under **Pair & manage devices**, enter the other device's six-digit code or the IP address shown under **Manual sync** on that device. Approve pairing on both devices, select each other and choose the content to sync. Native continuity syncs selected data between app installations. LAN web access lets the phone work with data on the computer.

## World Info, editors and appearance

- **Filter World Info entries.** Open an entry and add a character, tag or persona to its filter. At least one **One of** item must match when present. Every **Required** item must match. Any matching **Excluded** item blocks the entry. Clear the list to remove the filter.
- **Update a lorebook.** When replacing a character card with a version that has different embedded World Info, choose **Switch to New** to link the new lorebook and preserve the old one. **Update Current** overwrites the current book. **Keep Current** continues using the existing contents.
- **Editor.** Expand supported fields such as the chat input and World Info entry text to edit in full screen. Supported fields enable CodeMirror automatically.
- **App icon.** Choose your local app icon in **VeridisTavern Settings → App Icon**. The default theme and background follow the icon palette. Select custom themes and backgrounds in their respective panels.

## Interactive character cards and scripts

Open **Extensions → Install extension** to install a card's dependencies, then check **Manage extensions** to confirm they are enabled. For cards that use Tavern Helper (JS-Slash-Runner), open **Tavern Helper → Render** and turn on **Enable Renderer**. Check **Rendering Depth**. With a depth of 5, the renderer processes the five most recent messages and source code may appear as text on older messages. With a depth of 0, it can render all eligible loaded messages.

The renderer controls interactive panels inside chat messages. If a card also needs its own scripts, open the card and check **Tavern Helper → Script → Character Script**. Allow scripts only for cards and scripts you trust. EJS cards also need ST-Prompt-Template installed and enabled. The phone browser uses extensions enabled on the computer, subject to browser network restrictions. Some external status panels, scripts or assets may fail to load. Open the card in the native app to check its behavior there.

## Text replacement extension

Use the same separate ZIP on all four platforms to [install or update VeridisRewrite 3.6.3](Rewrite.en.md).

## Check for app updates

In the native app, open **Extensions → VeridisTavern Version → Check for Updates** to check for official releases. You can open the matching download if available, or visit the release page when there is no matching package. The iPhone IPA requires signing before installation.

For extension authors, see the [extension development guide](ExtensionDEV.en.md) and [API reference](API/README.en.md).
