<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/veridis/banner-dark.png">
    <img src="docs/images/veridis/banner.png" width="100%" alt="VeridisTavern">
  </picture>
</p>

<p align="center"><strong>简体中文</strong> · <a href="README.en.md">English</a></p>

<p align="center">
  <strong>带上你的角色卡，接着聊上次的故事。</strong><br>
  导入 SillyTavern 的角色卡和聊天记录，在电脑或手机上和 AI 角色聊天。
</p>

<p align="center"><sub>特别感谢　<a href="https://github.com/SillyTavern/SillyTavern">SillyTavern</a> · <a href="https://github.com/Darkatse/TauriTavern">TauriTavern</a> · <a href="https://tauri.app/">Tauri</a></sub></p>

<p align="center">
  <a href="https://github.com/The-Veridis-Lion/VeridisTavern/releases/download/v1.0.2/VeridisTavern-1.0.2-Windows-x64-Setup.exe"><img width="154" src="docs/images/veridis/windows.svg" alt="下载 Windows"></a>
  <a href="https://github.com/The-Veridis-Lion/VeridisTavern/releases/download/v1.0.2/VeridisTavern-1.0.2-macOS-Universal.dmg"><img width="154" src="docs/images/veridis/macos.svg" alt="下载 macOS"></a>
  <a href="https://github.com/The-Veridis-Lion/VeridisTavern/releases/download/v1.0.2/VeridisTavern-1.0.2-Android-arm64-v8a.apk"><img width="154" src="docs/images/veridis/android.svg" alt="下载 Android"></a>
  <a href="https://github.com/The-Veridis-Lion/VeridisTavern/releases/download/v1.0.2/VeridisTavern-1.0.2-iPhone.ipa"><img width="154" src="docs/images/veridis/iphone.svg" alt="下载 iPhone"></a>
</p>
<p align="center"><sub>点击平台图标直接下载 · <a href="https://github.com/The-Veridis-Lion/VeridisTavern/releases/tag/v1.0.2">1.0.2 版本说明</a></sub></p>

**第一次安装**　Windows 安装包没有代码签名。Mac 版适用于 Apple 芯片和 Intel，未经 Apple 公证，系统可能阻止打开。Android 版适用于 ARM64 手机。iPhone 需要用自己的 Apple 账号签名安装。

<details>
<summary><strong>怎么安装和开始聊天？</strong></summary>

- **Windows**　双击下载的 EXE，按提示安装，从开始菜单打开。
- **macOS**　打开 DMG，把 VeridisTavern 拖到「应用程序」。遇到安全提示请先查看 [Apple 的说明](https://support.apple.com/zh-cn/102445)。
- **Android**　打开下载的 APK，按系统提示安装。
- **iPhone**　把 IPA 存到「文件」。可使用 [AltStore Classic](https://faq.altstore.io/altstore-classic/your-altstore) 的 **My Apps → ＋** 选择安装包并签名。

打开「API 连接」，选择你使用的模型服务，填入密钥并连接。再去「角色管理」选择或导入一张角色卡，就能发出第一条消息。应用不附带模型服务。

</details>

<details>
<summary><strong>怎样把现有聊天搬过来？</strong></summary>

1. 在 SillyTavern 的「用户设置 → 帐户」下载备份，原样传到新设备，无需解压。
2. 在 VeridisTavern 打开「扩展 → 数据迁移」。如果已经有聊天，先点「导出当前数据」。
3. 选择「导入数据归档包」，打开刚才的 ZIP。导入会覆盖同路径的文件。备份可能包含密钥，请妥善保管。

各设备分别保存资料。换设备或更新前，记得先备份。

</details>

## 打开复杂角色卡，少等约 13 秒

同一张带 5 个互动面板的角色卡，启用相同的 11 个插件。选中角色后，看到正文的等待时间从 **14.10 秒缩短到 0.96 秒**。

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/veridis/time-zh-dark.svg">
    <img src="docs/images/veridis/time-zh.svg" width="100%" alt="SillyTavern 1.20.1 与 VeridisTavern 1.0.2 对比。选角到正文 14.10 → 0.96 秒，到最近的互动面板 14.75 → 1.61 秒。从页面准备到正文 17.04 → 5.19 秒。">
  </picture>
</p>

<sub>同一台 Windows 电脑，WebKit 手机视图，各测 6 次取中位数。仅代表这张卡的离线测试。页面准备本身较慢（3.02 → 4.28 秒），第三项已包含这段时间。</sub>

## 意外中断，也能接着聊

意外退出后，重新打开原来的聊天。看到草稿提示时，点「追加回复」就能接回已经保存的文字。草稿保留 **7 天**。续写、切换候选或原消息已变动时，可以复制草稿。

<p align="center">
  <a href="docs/images/veridis/story.png"><img src="docs/images/veridis/story.png" width="42%" alt="自定义主题与示例对话"></a>
  <a href="docs/images/veridis/draft.png"><img src="docs/images/veridis/draft.png" width="42%" alt="找回中断的回复"></a>
  <br><sub>自定义主题与示例对话</sub>
</p>

---

[开发插件](docs/ExtensionDEV.md) · [从源码构建](BUILD.md#zh) · [致谢与许可](docs/NOTICE.md) · [AGPL-3.0](LICENSE)
