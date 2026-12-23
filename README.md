<div align="center">

<img src="docs/logo-256.png" alt="Nova logo" width="128" height="128">

# Nova

**Windows 11 上的 macOS 风格桌面环境，原生 Rust 实现。**

![Windows 11](https://img.shields.io/badge/Windows-11-0078D4?style=flat&logo=windows11&logoColor=white)
![Rust](https://img.shields.io/badge/Rust-native-B7410E?style=flat&logo=rust&logoColor=white)
[![Latest release](https://img.shields.io/github/v/release/ZiChen-hub/Nova?style=flat&label=release)](https://github.com/ZiChen-hub/Nova/releases/latest)

[![Download Nova](https://img.shields.io/badge/DOWNLOAD-Nova_for_Windows_11-0A84FF?style=for-the-badge&logo=windows11&logoColor=white)](https://github.com/ZiChen-hub/Nova/releases/latest)

</div>

## 什么是 Nova

Nova 是基于 WacOS 源码的个人自用、非商业修改版，把 Windows 11 的桌面交互替换成 macOS 风格：菜单栏、Dock、Finder、Spotlight、控制中心、通知中心、Mission Control、Launchpad、灵动岛、窗口标题栏，以及一整套内置应用。它运行在 Windows 之上，原有程序、游戏和驱动不受影响。

- **主题**：macOS 27 Golden Gate、macOS Tahoe（Liquid Glass）、macOS Sequoia、Mac OS X Leopard、System 1。
- **原生 Rust**：Win32 + Direct2D + DirectComposition，不用 Electron，不依赖 WebView 外壳，空闲时 CPU 占用约 1%。
- **内置应用**：Finder、系统设置、备忘录、日历、音乐、照片、预览、终端、天气、地图、Safari、计算器、时钟、提醒事项、文本编辑、Activity Monitor、Time Machine 等。
- **本修改版已做**：全量更名为 Nova 并换用原创 logo/图标；修复系统自带中文输入法在完整模式下无法输入的问题；更新源改为本仓库 `ZiChen-hub/Nova`；采用 `vX.Y` 版本号与全自动静默更新。

## 安装

1. 到 [Releases](https://github.com/ZiChen-hub/Nova/releases/latest) 下载最新 `Nova-vX.Y.zip` 并解压。
2. 运行 `NovaSetup.exe`（或 `instalar.cmd`），选择安装模式。
3. 在 **系统设置 > 外观 > 主题** 选择主题。

安装位置 `%LOCALAPPDATA%\Programs\Nova`，设置保存在 `%APPDATA%\Shell\ajustes.txt`；仅安装给当前用户，无需管理员权限。退出快捷键 `Ctrl+Alt+Shift+F12`，紧急退出并恢复 Explorer 为 `Ctrl+Alt+Shift+F11`。卸载可再次运行 `NovaSetup.exe`，或在 Windows「设置 > 应用 > 已安装的应用」中卸载 Nova。

## 自动更新

- Nova 启动约 90 秒后检查一次，之后每 6 小时检查一次 `api.github.com/repos/ZiChen-hub/Nova/releases/latest`。
- 发现新版本后下载资产 `Nova-vX.Y.zip`，校验 Release 资产自带的 SHA-256，解压并运行包内 `instalar.ps1 -Atualizar -Silencioso`，静默替换程序、图标、声音与工具，**用户设置保留**。
- `%APPDATA%\Shell\ajustes.txt` 中：`avisar_atualizacao=1` 开启更新提醒，`atualizacao_automatica=1` 开启全自动静默安装。
- 安全校验失败（缺少 SHA-256、包内 `bin\versao.txt` 第一行与 tag 不一致、缺少 `instalar.ps1` 等）会拒绝安装。
- 手动检查：**系统设置 > 通用 > 软件更新**，或运行 `powershell -ExecutionPolicy Bypass -File tools\atualizar-github.ps1 -Verificar`。

## 版本规则

从 `v1.0` 开始，格式为 `vMAJOR.MINOR`。一次修改修复 N 个 bug：

- N < 5：版本号 `+0.1 × N`（例：v1.0 修 2 个 → v1.2）
- N ≥ 5：版本号 `+0.2 × N`（例：v1.0 修 5 个 → v2.0）

每次发版保持三处一致：Git tag `vX.Y`、Release 资产名 `Nova-vX.Y.zip`、包内 `bin\versao.txt` 第一行为 `vX.Y`。

## 内置 Nova Drive（Jarvis 的“手”）

从 v1.1 起，语音助理 Jarvis 自带原生电脑操控层（不再需要额外安装 Stormrider）：

- `drive_tree` / `drive_find`：读取窗口的 UI Automation 控件树、按可见文字定位按钮
- `drive_act`：点击（优先使用 InvokePattern，尽量不移动指针）、真实打字（支持中文）、组合键、滚轮、拖拽
- `drive_state` / `drive_resume`：状态查询与恢复

安全规则：密码框的值永不读取；发送、购买、删除等风险操作会弹出 Nova 的确认对话框，拒绝即终止；按两次 `Esc` 立即停止并松开所有按下的键；你碰鼠标或键盘时它会自动暂停。开关在 设置 → 灵动岛 → 助理 的 `ilha_ia_agente_drive`（默认开启）。实现在 `rust-teste/novadrive/`，输入与安全设计源自 MIT 许可的 Freefall（见 `THIRD-PARTY-NOTICES.md`）。

## 语音助理与电脑操控（Jarvis / Stormrider，可选）

在 **系统设置 > Apple 智能与 Siri** 选好服务商/模型后，开启 **灵动岛 > 助理** 并在其中打开 **模式代理** 与 **模式代理与 API 服务**，即可让语音助理（Win+J）执行 PowerShell 和文档/文件操作。  
如需像真人一样看屏幕、点击和输入任意 Windows 应用，可额外安装开源电脑操控引擎 **Stormrider**（需 Python 3.10+）：

```powershell
powershell -ExecutionPolicy Bypass -File tools\instalar-stormrider.ps1
```

它会安装到 `%LOCALAPPDATA%\Nova\stormrider`（独立虚拟环境），安装后 NovaShell 会自动向 Agent 提供 `pc_state / pc_tree / pc_read / pc_find / pc_act / pc_do / pc_control` 工具。移动鼠标或连按两次 `Esc` 可随时中断；发送消息、删除、付款等风险操作需要在 Stormrider 状态条中确认。

## 源码结构

- `rust-teste/` — Rust 工作区：`shell/`（桌面主程序 NovaShell）、`comum/`（公共库与多语言资源）、`apps/`（Finder、系统设置、Safari 等内置应用）、`janelas/`（第三方窗口标题栏注入 DLL）、`gancho/`、`dialogo/`、`barra/`、`recursos/`、`ferramentas/`
- `instalador/` — 安装 / 更新 / 卸载脚本（`instalar.ps1` 等）
- `tools/` — 构建、打包、资源与更新脚本（`recursos.ps1`、`atualizar-github.ps1` 等）
- `icones/` — 图标资源；`docs/logo.png`、`docs/logo-256.png` — Nova logo

## 许可与声明

Nova 是基于 WacOS 的个人自用、非商业修改版。原项目采用 source-available 许可（非开源），版权归原作者 © 2026 renzyxx 所有；完整条款见 [LICENSE](LICENSE)（原文保留并附 Nova 说明）。请勿公开再分发、镜像、重打包或用于商业用途。第三方组件与素材的许可见 [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md)。

Apple、macOS、Finder 及相关名称与图标归 Apple Inc. 所有；本项目与 Apple 无关。随包附带的图标、字体和声音仅供个人使用。
