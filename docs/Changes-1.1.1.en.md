# VeridisTavern 1.1.1 release notes

This update focuses on startup, large presets and switching devices. You can pick up a chat on another device even if the last reply stopped halfway through, as long as it was saved.

## Startup and presets

- Restoring model settings at startup takes less work. Custom themes can show their loading animations again.
- The prompt list loads its header, column labels and footer together on first open. Reopening a large preset skips unnecessary layout work for offscreen entries.
- Opening and closing the preset panel on mobile no longer saves the entire settings file each time.

## Picking up a conversation on another device

- A saved partial reply no longer leaves sync waiting for a local save. Sync still waits for active generation and writes to finish.
- When two devices merge a group chat at the same time, VeridisTavern checks for changes on the other device and refreshes the chat list so both story branches remain accessible.

## Chat and appearance

- If the model has already signaled that a reply is complete, a later disconnect no longer reports a generation failure. When a stream ends early, the text received so far is preserved.
- Open the gear next to Retry above the message box and expand Retry log. Entries use status colors and thin dividers, and the log scrolls within the dialog.
- The top and bottom edges on iPhone follow changes to dark and transparent themes.
- If a chat ends with a null record, Recent chats uses the last valid message for its preview and timestamp. The chat file stays untouched.
- Background images are identified by their actual format. A damaged image no longer triggers a warning on every refresh. Replacing it lets the app try again.

[Download 1.1.1](https://github.com/The-Veridis-Lion/VeridisTavern/releases/tag/v1.1.1) · [AltStore Classic source](https://raw.githubusercontent.com/The-Veridis-Lion/VeridisTavern/main/altstore/altstore.json) · [中文](Changes-1.1.1.md)
