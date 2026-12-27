# VeridisTavern 1.0.4 changes

[简体中文](Changes-1.0.4.md) · **English** · [User guide](Guide.en.md) · [Home](../README.en.md)

## Chats and character cards

- Tavern Helper can process affected messages again when you reopen a chat, load history, edit a message or switch replies. Multiple panels in a message stack in reading order. Ordinary code blocks and the option to inspect source remain available.
- Enable trusted character scripts and install the prerequisites listed by the card author for MVU, EJS or remote status panels. Connectivity, asset URLs and browser permissions can still affect external content.
- Loaded chat history and alternate replies remain available. Expand long fields to edit in full screen. Supported fields use CodeMirror.
- Filter World Info by character, tag and persona. When replacing a card, choose to switch to its newer embedded book, update the current one or leave it unchanged.

## Phones and computers

- LAN web access on Windows and macOS now opens the full chat interface. Continue an existing one-to-one chat, view panels, switch replies and edit World Info in your browser. Model connections and data stay on the computer. Use the native app to start chats, manage extensions or write to groups.
- Web access starts off. Choose encrypted HTTPS (default port 8443) or, on a trusted home network, unencrypted HTTP (default port 8080, no certificate). HTTPS can reuse a valid certificate. Each protocol has its own pairing. Paired browsers can reconnect automatically when the desktop is free. You can revoke access per browser.
- Combined delivery of startup modules reduces the number of individual requests while keeping panels and extensions available. See the [timing notes](Timings.en.md).
- If both devices run the native app, pair them under Cross-device continuity and choose what to sync on each device. Web access and native continuity are separate options. Both start off.

## Appearance, updates and extensions

- New profiles start with the Veridis Lantern theme and Veridis Valley background. Choose the app icon per device. Existing custom themes and backgrounds are retained.
- Check for stable updates manually in **Extensions → VeridisTavern version**. Windows has separate installer and portable builds. The portable build keeps data in a folder named data next to the executable. The iPhone device build still requires personal signing.
- [VeridisRewrite 3.6.3](Rewrite.en.md) is a separate extension with one import package for all four platforms.
- Extension authors can read about [web host restrictions](ExtensionDEV.en.md), [message rendering](API/ChatSurface.en.md) and [World Info](API/WorldInfo.en.md).

Version 1.0.4 keeps the existing application identifier. Back up important data before updating an existing installation. To keep a separate copy on Windows, extract the portable ZIP to a new writable folder.
