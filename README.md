<div align="center">

<img src="docs/logo-256.png" alt="Nova logo" width="128" height="128">

# Nova

**Windows 11 上的 macOS 风格桌面环境，原生 Rust 实现，内置能看屏幕、会动手的 AI 助理。**

![Windows 11](https://img.shields.io/badge/Windows-11-0078D4?style=flat&logo=windows11&logoColor=white)
![Rust](https://img.shields.io/badge/Rust-native-B7410E?style=flat&logo=rust&logoColor=white)
[![Latest release](https://img.shields.io/github/v/release/ZiChen-hub/Nova?style=flat&label=release)](https://github.com/ZiChen-hub/Nova/releases/latest)

[![Download Nova](https://img.shields.io/badge/DOWNLOAD-Nova_for_Windows_11-0A84FF?style=for-the-badge&logo=windows11&logoColor=white)](https://github.com/ZiChen-hub/Nova/releases/latest)

</div>

## 什么是 Nova

Nova 是把 Windows 11 的桌面交互替换成 macOS 风格的个人自用项目：菜单栏、Dock、Finder、Spotlight、控制中心、通知中心、Mission Control、Launchpad、灵动岛、窗口标题栏，以及一整套内置应用。它运行在 Windows 之上，原有程序、游戏和驱动不受影响。

与只做外观的主题壳不同，Nova 还内置了一对 AI 助理 **Jarvis 与 Siri**：同一个大脑、同一份持久记忆、同一套能力，能读取屏幕与控件、移动鼠标和键盘、在屏幕上画标注，并把每一轮对话与工具调用记录在本地随时回看。

- **主题**：macOS 27 Golden Gate、macOS Tahoe（Liquid Glass）、macOS Sequoia、Mac OS X Leopard、System 1。
- **原生 Rust**：Win32 + Direct2D + DirectComposition，不用 Electron，不依赖 WebView 外壳，空闲时 CPU 占用约 1%。
- **中英双语**：安装时选择语言，之后可在设置里随时切换，Shell 与已打开的 Nova 应用立即跟随。

## 项目来源与修改说明

- **原项目**：Nova 来源于 **WacOS**（作者 renzyxx，原仓库 https://github.com/renzyxx/WacOS ）。本仓库 Fork 自 WacOS，不是从零编写的项目，也没有更换底层桌面架构；WacOS 原有的主题、渲染、窗口管理、内置应用与脚本构成本项目的基础。
- **使用范围**：Nova 是**个人自用、非商业**的修改版，仅供作者本人个人学习与日常使用，**不用于任何商业用途**，也不对外提供商业服务、售卖、代装或托管。公开发布只是为了方便自己在多台设备上安装与自动更新。
- **与原项目的关系**：Nova 与 WacOS 原作者无隶属、合作或背书关系；Nova 与 Apple 也无任何关系。原项目的 WacOS Source-Available License（非开源，版权 © 2026 renzyxx）完整保留并继续约束 Nova 及所有修改文件，详见 [LICENSE](LICENSE) 中的 NOVA NOTICE。
- **再分发限制**：除非获得原作者事先书面许可，不得复制、再分发、镜像、重打包、制作修改版或将该代码用于其他项目与商业产品。若你需要这些授权，请直接联系原作者。

### 相比原项目 WacOS 做了哪些修改

1. **品牌与发行**：全量更名为 Nova，替换原创 logo、图标与安装程序；更新源改为本仓库 `ZiChen-hub/Nova`；版本号改为 `vX.Y`，加入 SHA-256 校验的静默自动更新与安装/更新/卸载脚本。
2. **中文输入修复**：修复 WacOS 完整模式下系统中文输入法（微软拼音）候选窗被菜单监听误取消的问题。
3. **Jarvis 与 Siri 双语音助理**：新增统一大脑、持久记忆、自定义指令与双入口界面；接入多家国内外 AI 服务商、实时全双工语音（Gemini Live / Qwen-Omni / 豆包）、多种语音合成与识别引擎、叫名字唤醒、连续对话与打断、本机 CAM++ 声纹白名单（多语调录入与增强）。
4. **Nova Drive 电脑操控**：新增原生 UI Automation 感知与真实鼠标键盘控制层（`drive_*` 工具集）、只读/受限/完全控制三档权限、本地审计日志、风险操作确认、两次 Esc 急停、用户接管暂停、跨应用文件拖拽搬运与 PowerShell 脚本工具。
5. **屏幕感知与标注**：新增屏幕截图/局部放大/OCR 坐标框/视觉模型输入/环境观察与回忆；新增屏幕标注（圈、框、箭头、下划线、文字、坐标系网格），支持桌面图标「图标+名称」整体定位、排除 Nova 自身窗口、多屏混合 DPI 坐标归一。
6. **记录与后台任务**：新增本地 JSONL 对话与工具调用记录面板（筛选、搜索、删除、导出、90 天保留）；长任务自动转入后台队列，可委托 DSH、Trae CN 或内置代理执行并通知结果。
7. **中英双语**：新增完整的中文/英文界面与设置页切换、应用热切换，安装时可选语言。
8. **体验与细节**：持续修复原项目遗留的菜单栏、输入法、通知、多屏、更新与稳定性问题，并补充大量设置项与体验优化。

> 说明：以上修改均基于 WacOS 原有代码与许可进行；原项目的完整历史仍保留在 Git 记录与 `LICENSE` 中。本 README 会在每次发布新版本后按实际版本状态同步重写。

## 最新版本（v11.25）亮点

- **Set-of-Mark 屏幕元素编号**：`drive_see` / `drive_zoom` 在截图上绘制彩色 #N 编号框并列出整屏真实框；模型优先通过 `target_id=N` 点击/悬停/拖拽/标注，不再凭空估坐标。
- **动作后验证闭环**：动作前后比较屏幕指纹（32×18 灰度哈希），没有可见变化时明确返回 `verify=no_visible_change` 提示换策略；重复 3 次相同失败调用自动拦截并要求重新规划；上下文过长时自动裁剪早期步骤。
- **实时模式可插话打断（实验性）**：播报期间按自适应回声门限区分人声与扬声器回声，用户提高音量说话约 220 ms 即可打断并让 Jarvis 听你说；设置里可关闭恢复完全半双工。
- **实时会话稳定性**：网络类断线稳定运行 15 秒后自动重连（最多 2 次）；单次会话最长时长默认 30 分钟可调；屏幕画面改为变化驱动发送（每 4 秒心跳一帧），减少 token 与带宽。
- **OpenAI Realtime**：实时全双工新增 OpenAI Realtime 协议接入（需外网与对应 API Key）。
- **结构化长期记忆**：记忆按 fact / preference / instruction / habit / contact / episode 分类，可带标签与过期日期；支持 `drive_remember action=list|search` 查询与过期过滤。
- **环境上下文感知**：每轮请求自动带上本地时间、前台窗口、剪贴板内容（标记为不可信数据）以及声纹白名单确认的说话人姓名。
- **唤醒与语音更稳**：名字唤醒期间保持 Whisper 预热、失败快速重试，短促/轻声名字继续二次复听；语音合成与识别链路增加预加载与自动降级。
- **工具与国际化**：`drive_act` 新增 `clipboard_get` / `clipboard_set`；新增设置项均补齐中英文；新增回归测试脚本 `tools\testar.ps1`。

## 桌面环境

- 菜单栏、Dock、Finder、Spotlight、控制中心、通知中心、Mission Control、Launchpad、灵动岛、窗口标题栏注入。
- 多显示器：控制中心可分别调节每块屏幕的亮度；跨屏混合缩放（100% / 125% / 150% / 200%）下坐标统一。
- 窗口标题栏与玻璃材质跟随所选主题，切换主题无需重启。

## 内置应用

Finder、系统设置、Safari、备忘录、日历、提醒事项、音乐、照片、预览、QuickTime、地图、天气、时钟、计算器、终端、文本编辑、活动监视器、时间机器、截图、Photo Booth、联系人、App Store、归档实用工具、强制退出，以及若干工具类小应用（见 `rust-teste/apps/`）。

## Jarvis 与 Siri

在 **系统设置 > 系统 > Siri 与 Jarvis** 里配置。两者共用一个大脑、一份记忆和一套能力：Jarvis 会朗读回答，Siri 只输出文字。

- **快捷键**：`Win+J` 聆听（再按一次取消）；`Win+Shift+J` 直接用键盘提问，`Enter` 发送、`Esc` 关闭。
- **大脑服务**：DeepSeek、OpenAI、Gemini、通义千问、豆包、Groq、OpenRouter、Mistral、xAI、LM Studio 等；Key 用 DPAPI 加密保存在当前 Windows 账户，不进仓库、不进安装包。
- **实时全双工（Realtime）**：Gemini Live、通义千问 Qwen-Omni-Realtime（阿里云百炼）、豆包实时（火山引擎）、OpenAI Realtime（需外网）。麦克风与屏幕持续送入模型，模型边说边调用工具操作电脑，字幕与其他输出同步显示；支持网络断线自动重连、单次会话最长时长保护（默认 30 分钟，可在设置调整）、变化驱动的屏幕帧发送，以及实验性的「提高音量插话打断」。
- **语音输出**：Edge Neural（免费、自然）、Azure 神经语音、OpenAI、ElevenLabs、Fish Audio、Gemini、Qwen3 TTS、Piper（190+ 本地音色，可在线试听下载）、Windows 本地语音；失败时自动降级，不会卡住回答。
- **语音识别**：本机 Whisper（Base / Small / Turbo，有 NVIDIA 显卡时走 CUDA）、Groq 云端、Qwen3-ASR；按可用性自动切换。
- **叫名字唤醒**：说「Jarvis」「贾维斯」等常见音译即可；使用设置中选择的麦克风，短促轻声的呼叫会带提示词二次复听，减少“有时能叫醒、有时不能”。
- **连续对话与打断**：回答后继续聆听；你开口说话时它会立即停下听你讲。
- **声纹白名单**：本机运行的 CAM++ 神经网络声纹（192 维，ONNX Runtime 推理）。同一人可在不同语调/语速下多次录入并追加样本，录入时自动生成音高与语速增强模板、过滤稳态噪声，因此感冒、压低声音或换麦克风后仍能通过；实时模式首次判定约 0.8 秒，可疑时延长复核。
- **自定义指令**：告诉它你的身份、偏好与回答风格，随每轮请求发送给所选服务商。
- **结构化长期记忆**：区分事实、偏好、长期指令、习惯、联系人、任务片段等类别，可带标签与过期日期；支持搜索、遗忘与过期自动忽略；每轮对话附带当前时间、前台窗口、剪贴板（标记为不可信数据）与声纹确认的说话人。

## Nova Drive：电脑操控

Jarvis 的“手和眼睛”，工具按用途分组：

- **感知**：`drive_state`、`drive_windows`、`drive_tree`、`drive_find`、`drive_see`、`drive_zoom`、`drive_screenshot`、`drive_recall`。其中 `drive_see` / `drive_zoom` 会在截图上绘制 **Set-of-Mark** 彩色编号框 `#N` 并返回整屏对应框，模型可直接用 `target_id=N` 精确操作。
- **动作**：`drive_act`（点击、真实打字含中文、组合键、滚轮、拖拽、`target_id` 定位、`clipboard_get` / `clipboard_set`）、`drive_wait`、`drive_resume`。每次动作前后比对屏幕指纹，返回 `verify=screen_changed` 或 `verify=no_visible_change`，失败自动要求模型重新规划；连续 3 次完全相同的无效调用会被拦截。
- **记忆与任务**：`drive_remember`、`drive_forget`、`drive_note`、`drive_task`、`drive_watch`、`drive_macro`。
- **标注**：`drive_mark`、`drive_clear_marks`。
- **脚本**：`run_powershell`（可执行本机 PowerShell 命令）。

**权限与安全**：电脑控制权限分「只读 / 受限（可操作界面，不能运行脚本）/ 完全控制」三档，同时约束 Jarvis 与 Siri，实际动作写入本地审计日志。密码框的值永不读取；删除、发送、购买、卸载等风险操作会弹出 Nova 自己的确认框，拒绝即终止；连按两次 `Esc` 立即停止并松开所有按住的键；你碰鼠标或键盘时它会自动暂停。

**跨应用文件搬运**：`drive_act action=drag` 按真实手感拖拽——越过系统拖动阈值后平滑移动、在目标上方短暂悬停等待接收、先松开鼠标再松开修饰键；支持 `Ctrl` 复制、`Shift` 移动，可按坐标、屏幕文字或目标窗口指定起点与终点。

实现在 `rust-teste/novadrive/`，输入与安全设计源自 MIT 许可的 Freefall（见 `THIRD-PARTY-NOTICES.md`）。

## 屏幕标注与定位

Jarvis 与 Siri 可以直接在你的屏幕上画圈、方框、箭头、下划线、文字标签和坐标系网格，点击穿透、不抢焦点。

- **桌面快捷方式整体定位**：说“标注微信”时，定位的是「上方图标 + 下方名称」的整个快捷方式，而不是名称那一行文字，也不会误标到旁边的图标。
- **不认错目标**：定位与 OCR 会排除 Nova 自己的对话窗口和面板，不会把发给它的那句话里的词当成屏幕目标；不确定时先 `find` / `see` / `zoom` 拿到整屏物理像素框再标注，而不是凭空猜坐标。
- **坐标系网格**：支持 `type:'grid'`（网格 + 坐标轴）与 `type:'axes'`（仅坐标轴），以左上角为原点、向右为 +X、向下为 +Y，带箭头和像素刻度标签。整屏 1 像素网格会有数百万条线、任何渲染都画不出来，工具会自动放宽步长并如实告知实际步长；需要更细时传 `region=[x,y,w,h]` 做局部网格。
- **样式**：主题、主辅色、背景、字体与字号、整体缩放、线宽、圆角、填充与透明度、显示时长、阴影、默认位置都可在设置里保存为默认值；对话中也能临时覆盖，只对本次标注生效，不改保存的设置。

## 记录面板

每一轮 Jarvis / Siri 的问句、回答、工具调用（参数与返回）、截图路径和后台任务都会写入本地文件：

- 位置 `%APPDATA%\Shell\registro-ia.jsonl`，一轮一行、追加写。
- 默认保留 **90 天**（可改，`0` 表示永久），启动时与每 6 小时自动清理过期记录。
- 面板会盯着该文件，新记录一到就自动刷新；支持筛选、搜索、单条或多条删除、清空，以及导出 Markdown。
- 可分别开关「记录对话与调用」「记录工具参数与 PowerShell 命令原样」「记录截图路径」。入口：**系统设置 > Siri 与 Jarvis > 记录（对话与调用）> 打开「记录」**。

## 后台任务

耗时较长的请求（整理书稿、生成 PDF/HTML、编写项目等）会自动转入后台队列：Jarvis / Siri 先立即回复“已转到后台”，你可以继续聊天；完成后在灵动岛通知，Jarvis 还会语音播报摘要。执行方可选 **DSH（DeepSeek Harness）**、**Trae CN** 或内置代理，产出文件保存在任务文件夹（默认 `%LOCALAPPDATA%\Nova\tarefas`，可修改）。

## 语言

Nova 支持 **简体中文** 与 **English**：

- 安装时选择；之后可在 **系统设置 > 通用 > 语言** 切换。
- 切换后 Shell 立即生效，记录面板、系统设置等已打开的 Nova 应用自动跟随重绘；其余应用重新打开后生效。
- 专有名词保持原文，不翻译，例如 Siri、Jarvis、Finder、Spotlight、Dock、Safari。

## 安装

1. 到 [Releases](https://github.com/ZiChen-hub/Nova/releases/latest) 下载最新 `Nova-vX.Y.zip` 并解压。
2. 运行 `NovaSetup.exe`（或 `instalar.cmd`），选择语言与安装模式。
3. 在 **系统设置 > 外观 > 主题** 选择主题。

安装位置 `%LOCALAPPDATA%\Programs\Nova`，设置保存在 `%APPDATA%\Shell\ajustes.txt`；仅安装给当前用户，无需管理员权限。退出快捷键 `Ctrl+Alt+Shift+F12`，紧急退出并恢复 Explorer 为 `Ctrl+Alt+Shift+F11`。卸载可再次运行 `NovaSetup.exe`，或在 Windows「设置 > 应用 > 已安装的应用」中卸载 Nova。

## 自动更新

- Nova 启动约 90 秒后检查一次，之后每 6 小时检查一次 `api.github.com/repos/ZiChen-hub/Nova/releases/latest`。
- 发现新版本后下载资产 `Nova-vX.Y.zip`，校验 Release 资产自带的 SHA-256，解压并运行包内 `instalar.ps1 -Atualizar -Silencioso`，静默替换程序、图标、声音与工具，**用户设置保留**。
- `%APPDATA%\Shell\ajustes.txt` 中：`avisar_atualizacao=1` 开启更新提醒，`atualizacao_automatica=1` 开启全自动静默安装。
- 安全校验失败（缺少 SHA-256、包内 `bin\versao.txt` 第一行与 tag 不一致、缺少 `instalar.ps1` 等）会拒绝安装。
- 手动检查：**系统设置 > 通用 > 软件更新**，或运行 `powershell -ExecutionPolicy Bypass -File tools\atualizar-github.ps1 -Verificar`。

## 快捷键

| 快捷键 | 作用 |
| --- | --- |
| `Win+J` | 开始聆听 Jarvis（再按一次取消；实时模式下开关实时会话） |
| `Win+Shift+J` | 直接打开输入框用键盘提问 |
| `Win+F12` | Dashboard 小组件（Leopard 主题） |
| `Esc` 连按两次 | 立即停止 AI 正在执行的动作并松开所有按键 |
| `Ctrl+Alt+Shift+F12` | 退出 Nova |
| `Ctrl+Alt+Shift+F11` | 紧急退出并恢复 Explorer |

## 版本规则

从 `v1.0` 开始，格式为 `vMAJOR.MINOR`。一次修改修复 N 个 bug：

- N < 5：版本号 `+0.1 × N`（例：v1.0 修 2 个 → v1.2）
- N ≥ 5：版本号 `+0.2 × N`（例：v1.0 修 5 个 → v2.0）

每次发版保持三处一致：Git tag `vX.Y`、Release 资产名 `Nova-vX.Y.zip`、包内 `bin\versao.txt` 第一行为 `vX.Y`。

## 源码结构

- `rust-teste/` — Rust 工作区：
  - `shell/` — 桌面主程序 NovaShell（菜单栏、Dock、Finder 集成、灵动岛、Jarvis/Siri、标注、视觉与电脑操控调度）
  - `comum/` — 公共库：绘制与控件、多语言（`idioma`）、声纹（`vozprint`）、记录（`registro`）
  - `novadrive/` — 电脑操控引擎（UI Automation、真实输入、安全确认）
  - `novalive/` — 实时全双工会话（Gemini Live / Qwen-Omni / 豆包）
  - `apps/` — Finder、系统设置、Safari、记录面板等内置应用
  - `janelas/` — 第三方窗口标题栏注入 DLL；`gancho/`、`dialogo/`、`barra/`、`recursos/`、`ferramentas/` — 钩子、对话框、菜单栏与资源工具
- `instalador/` — 安装 / 更新 / 卸载脚本（`instalar.ps1` 等）
- `tools/` — 构建、打包、资源与更新脚本（`recursos.ps1`、`empacotar.ps1`、`atualizar-github.ps1` 等）
- `icones/` — 图标资源；`docs/logo.png`、`docs/logo-256.png` — Nova logo

## 许可与声明

Nova 是基于原项目的个人自用、非商业修改版。原项目采用 source-available 许可（非开源），版权归原作者 © 2026 renzyxx 所有；完整条款见 [LICENSE](LICENSE)（原文保留并附 Nova 说明）。请勿公开再分发、镜像、重打包或用于商业用途。第三方组件与素材的许可见 [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md)。

Apple、macOS、Finder 及相关名称与图标归 Apple Inc. 所有；本项目与 Apple 无关。随包附带的图标、字体和声音仅供个人使用。
