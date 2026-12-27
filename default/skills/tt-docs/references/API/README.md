# VeridisTavern API 参考

**简体中文** · [English](README.en.md)

本页索引 VeridisTavern 1.0.4 的前端扩展 API。首次开发扩展，请先阅读[插件开发指南](../ExtensionDEV.md)；从 SillyTavern 迁移现有扩展，请阅读[迁移指南](Migration.md)。

| API | 用途 |
| --- | --- |
| [Chat](Chat.md) | 访问当前聊天、消息、句柄与保存操作 |
| [Chat Surface](ChatSurface.md) | 消息渲染扩展及组件生命周期 |
| [Database](Database.md) | 本地数据库、向量、JSON、图关系、文本索引与 TQL |
| [Extension Storage](Extension.md) | 扩展数据及 Blob 文件管理 |
| [Layout](Layout.md) | 内容视口、键盘与移动端布局 |
| [Macros](Macros.md) | 宏注册、上下文捕获与独立求值 |
| [World Info](WorldInfo.md) | 世界书访问与相关数据结构 |
| [Migration](Migration.md) | 从 SillyTavern 迁移前端扩展 |

如需保持 SillyTavern 兼容性，请先检测所需接口是否存在。宿主内部名称 `window.__TAURITAVERN__` 是兼容接口，请勿替换为其他名称。
