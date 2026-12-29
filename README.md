<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/veridis/banner-dark.png">
    <img src="docs/images/veridis/banner.png" width="100%" alt="VeridisTavern">
  </picture>
</p>

<p align="center"><strong>简体中文</strong> · <a href="README.en.md">English</a></p>

<p align="center">
  <strong>为长对话、复杂角色卡与跨设备游玩而设计的酒馆客户端。</strong><br>
  带上你的角色卡，接着聊上次的故事。
</p>

<p align="center">
  基于 <a href="https://github.com/Darkatse/TauriTavern">TauriTavern</a> 二次开发。特别感谢
  <a href="https://github.com/SillyTavern/SillyTavern">SillyTavern</a>、
  <a href="https://github.com/Darkatse/TauriTavern">TauriTavern</a> 和
  <a href="https://tauri.app/">Tauri</a> 的开发者！
</p>

<p align="center">
  <a href="https://github.com/The-Veridis-Lion/VeridisTavern/releases/download/v1.1.0/VeridisTavern-1.1.0-Windows-x64-Setup.exe"><img width="154" src="docs/images/veridis/windows.svg" alt="下载 Windows"></a>
  <a href="https://github.com/The-Veridis-Lion/VeridisTavern/releases/download/v1.1.0/VeridisTavern-1.1.0-macOS-Universal.dmg"><img width="154" src="docs/images/veridis/macos.svg" alt="下载 macOS"></a>
  <a href="https://github.com/The-Veridis-Lion/VeridisTavern/releases/download/v1.1.0/VeridisTavern-1.1.0-Android-arm64-v8a.apk"><img width="154" src="docs/images/veridis/android.svg" alt="下载 Android"></a>
  <a href="https://github.com/The-Veridis-Lion/VeridisTavern/releases/download/v1.1.0/VeridisTavern-1.1.0-iPhone.ipa"><img width="154" src="docs/images/veridis/iphone.svg" alt="下载 iPhone"></a>
  <a href="https://github.com/The-Veridis-Lion/VeridisTavern/releases/download/v1.1.0/VeridisTavern-1.1.0-HarmonyOS-NEXT-arm64-v8a-unsigned.hap"><img width="154" src="docs/images/veridis/harmonyos.svg" alt="下载 HarmonyOS"></a>
</p>

<p align="center">
  <a href="https://github.com/The-Veridis-Lion/VeridisTavern/releases/download/v1.1.0/VeridisTavern-1.1.0-Windows-x64-Portable.zip">Windows 免安装版</a> ·
  <a href="docs/Changes-1.1.0.md">1.1.0 更新内容</a> ·
  <a href="https://docs.google.com/document/d/15UIQJF3X31NdXtbjE6JEnxiZlgLIPxy6Thwk0MIc3P8/edit">四端图文安装指南</a> ·
  <a href="https://docs.google.com/forms/d/e/1FAIpQLScxarD1kDH9K92EQIlzhECnR2ln9VhiJRnUWUn22M2ObOKw_w/viewform?usp=publish-editor">问题反馈</a>
</p>

## 有哪些不一样？

🐾 **大卡、长对话加载更快**：重构存档读写、消息渲染及变量处理，减少反复解析和重复渲染。  
🐾 **常用插件专项优化**：针对酒馆助手、复杂前端及多互动面板进行本体优化。  
🐾 **跨设备自动增量同步**：启动时发现已配对的设备，同步变更内容，独立保留不同剧情分支。  
🐾 **手机网页轻量化**：合并前端资源请求，减少重复传输，模型生成与存档由电脑处理，降低手机端加载负担。  
🐾 **生成中断恢复**：意外退出或重启后，也能找回未完成的回复。  
🐾 **插件开发者友好**：常见 API、接口、事件与调用方式对齐 SillyTavern，提供中英双语开发文档。

## 打开就聊，不用干等

一次日常使用对比，SillyTavern 启动用了 **42.67 秒**，VeridisTavern 只用了 **7.44 秒**，少等了 35 秒。翻阅长对话时也更顺畅。

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/readme/startup-zh-dark.png">
    <img src="assets/readme/startup-zh.png" width="680" alt="日常启动时间对比：42.67 秒与 7.44 秒">
  </picture>
</p>

### 大卡和互动面板，也能更快打开

同一张带 5 个互动面板的大卡、相同的 11 个插件，1.0.2 已经将打开角色到显示正文的时间从 **14.10 秒缩短至 0.96 秒**，到最近的互动面板从 **14.75 秒缩短至 1.61 秒**。

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/veridis/time-zh-dark.svg">
    <img src="docs/images/veridis/time-zh.svg" width="600" alt="SillyTavern 1.20.1 与 VeridisTavern 1.0.2 的复杂角色卡加载对比">
  </picture>
</p>

1.0.4 的完整手机网页还合并了前端模块传输，同次对比中页面请求从 760 个降至 353 个，首段正文从 8.84 秒提前到 7.44 秒。

<sub><a href="docs/Timings.md">完整测试数据与计时说明</a></sub>

<details>
<summary><strong>主要重构与优化</strong></summary>

- 存档读写与消息变量解析
- 长对话渲染与候选消息管理
- 互动面板加载与生命周期
- 正则、快速回复与设置读写
- 跨设备同步与生成中断恢复

</details>

## 电脑手机，接着聊同一个故事

### 两台设备都装了 VeridisTavern？

开启「跨设备接续」并完成一次配对。之后在同一可信网络中启动应用，便可自动发现已配对设备，只同步发生变化的资料。两台设备上的新内容可以双向合并；自动和手动共用可选资料范围。独立发展的剧情分支会分别保留，避免彼此覆盖。

### 手机没有装 App？

Windows 或 macOS 开启「局域网网页访问」，手机连上同一 Wi-Fi，扫码并在电脑确认，就能直接进入完整的单聊网页，查看互动面板、切换候选、编辑消息与世界书。模型连接和聊天资料留在电脑上。

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/readme/phone-zh-dark.png">
    <img src="assets/readme/phone-zh.png" width="100%" alt="手机扫码配对流程">
  </picture>
</p>

- **HTTP**：无需安装证书，适合可信家庭网络。
- **HTTPS**：加密连接，首次信任证书后可沿用有效证书。
- 记住已配对的浏览器，锁屏或短暂断网后恢复连接；授权设备可以随时移除。

[手机网页与跨设备接续指南](docs/Guide.md)

## 意外中断，也不用重来

生成到一半闪退、断电或退出应用？回到原聊天，找回已经收到的文字。符合条件的草稿可以直接追加到聊天，其他草稿也能复制，保留 7 天。

<p align="center">
  <a href="docs/images/veridis/story.png"><img src="docs/images/veridis/story.png" width="42%" alt="VeridisTavern 聊天界面"></a>
  <a href="docs/images/veridis/draft.png"><img src="docs/images/veridis/draft.png" width="42%" alt="回复草稿恢复界面"></a>
</p>

## 对插件开发者友好

尽量对齐 SillyTavern 的常用 API、HTTP 接口、事件与前端调用方式。常规前端扩展不必专门为 VeridisTavern 开发另一套逻辑；依赖 Node.js、服务端插件或平台专属能力的扩展可能需要额外适配。

- [API 参考（中文）](docs/API/README.md) · [API Reference (English)](docs/API/README.en.md)
- [插件开发指南（中文）](docs/ExtensionDEV.md) · [Extension Development (English)](docs/ExtensionDEV.en.md)

**VeridisRewrite 词汇映射** 也有独立维护的 [VeridisTavern 专用版](https://github.com/The-Veridis-Lion/Veridis-Rewrite-VeridisTavern)，支持规则替换、AI 定向改写、差异预览与逐条撤回。[3.6.3 安装与更新](docs/Rewrite.md)

## 安装与迁移

- **Windows**：运行 EXE 安装包，或解压免安装版直接打开。
- **macOS**：打开 DMG，将应用拖入「应用程序」，兼容 Apple 芯片与 Intel。
- **Android**：安装 ARM64 APK。
- **iPhone**：下载 IPA，使用 AltStore 或 Sideloadly 签名安装。
- **HarmonyOS NEXT**：未签名测试 HAP，需要匹配证书和 Profile。

[四端图文安装指南（含 iOS 签名与续签）](https://docs.google.com/document/d/15UIQJF3X31NdXtbjE6JEnxiZlgLIPxy6Thwk0MIc3P8/edit)

已经在用 SillyTavern？从「用户设置 → 帐户」导出备份，在 VeridisTavern 的「扩展 → 数据迁移」导入原始 ZIP，就可以继续使用原来的角色卡和聊天记录。

打开「API 连接」配置自己的模型服务即可开聊。以后可在「扩展 → VeridisTavern 版本」检查更新。

遇到问题欢迎提交 [反馈表](https://docs.google.com/forms/d/e/1FAIpQLScxarD1kDH9K92EQIlzhECnR2ln9VhiJRnUWUn22M2ObOKw_w/viewform?usp=publish-editor)。

---

[使用指南](docs/Guide.md) · [从源码构建](BUILD.md#zh) · [致谢与许可](docs/NOTICE.md) · [AGPL-3.0](LICENSE)
