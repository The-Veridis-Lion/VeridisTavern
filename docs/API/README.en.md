# VeridisTavern API Reference

[简体中文](README.md) · **English**

This index covers the frontend extension APIs in the currently public version. If you are building an extension for the first time, start with the [extension development guide](../ExtensionDEV.en.md). To port an existing SillyTavern extension, see the [migration guide](Migration.en.md).

| API | Purpose |
| --- | --- |
| [Chat](Chat.en.md) | Access the current chat, messages, handles, and save operations |
| [Chat Surface](ChatSurface.en.md) | Message-rendering extensions and component lifecycle |
| [Database](Database.en.md) | Local database, vectors, JSON, graph relationships, text indexes, and TQL |
| [Extension Storage](Extension.en.md) | Extension data and Blob file management |
| [Layout](Layout.en.md) | Content viewport, keyboard, and mobile layout |
| [Macros](Macros.en.md) | Macro registration, context capture, and independent evaluation |
| [World Info](WorldInfo.en.md) | World info access and related data structures |
| [Migration](Migration.en.md) | Port frontend extensions from SillyTavern |

For SillyTavern compatibility, check that an API is available before calling it. The internal host name `window.__TAURITAVERN__` is a compatibility interface; do not rename it.
