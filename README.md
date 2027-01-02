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

## 最新版本（v11.40）亮点

- **长期记忆去重**：`drive_remember` / `@remember` 写入时不再只比整句是否完全相同，而是按「去重键」（首分句去掉括号说明/逗号后内容，再去掉开头人称与常见偏好动词归一化）加字符二元组相似度判断近似重复。同一条偏好被换措辞重复说——例如「用户喜欢深色模式（暗色主题）」「用户喜欢深色模式（Dark Mode）。在可选主题/外观的应用或网页里默认使用深色主题…」——会合并到已有条目：保留信息最完整的那条文本、合并标签、补全类型与过期日，不再叠出 6 条同名偏好；相反偏好（喜欢/不喜欢）、不同对象（猫/猫粮、Chrome/微信）不会误合并。
- **旧数据自动修复**：启动加载 `assistente.bin` 时自动合并历史重复条目（结构化记忆内部、结构化与简单记忆交叉、简单记忆内部），保留最完整的一条并合并标签，随后原子写回；简单记忆与结构化记忆互相查重，`drive_remember` 工具说明也要求用简洁规范措辞、勿重复写入。
- **实测（`avaliacao/v11.40.md`，20/20 覆盖）**：成功率 **95.0%**（T14「暂停正在播放的音乐」在无播放器环境下 180 秒超时，属该任务已知波动），平均步数 **6.25**（上一版 7.85），平均耗时 26.6 秒（上一版 24.3 秒），重复率 **7.2%**（上一版 10.2%）；T11「查一下我记住的偏好」只列出 1 条深色模式偏好（此前答复“被重复记了 6 次”），真实记忆文件由 3742 字节降为 3246 字节；T12 5.0 秒、T16 47.3 秒、T18 35.2 秒、T20 11.5 秒；新增 `assistente::memoria_tests` 回归测试覆盖去重键、近似重复、误合并防护与旧数据合并。

> 此前版本（v11.39）已具备：观察预算覆盖只读 PowerShell（反向判定）与连续 10 次只读观察提醒，T14 从 180 秒超时 → 98.2 秒完成，基线成功率 100%；v11.38：评测复位补全（记事本标签会话清理、记忆回滚、固定评测页面）、`drive_state` 的 `locked` 字段与锁屏拒绝开跑；v11.37：观察预算强制收尾（24 次提示、32 次不再给工具，T09 178.6 秒 → 69.6 秒）、评测保持显示器常亮；v11.36：评测前置复位（关残留程序/删产物/重置空白记事本）、逐条独立进程驱动；v11.35：重复调用拦截升级（动作类同参第 2 次、观察类第 3 次即拦截，TASK STATE 点名重复调用、观察预算超 24 次提示收尾）；v11.34：量化评测运行器（`--avaliacao-executar`、`--avaliacao-ids`、`--avaliacao-desde`、跨版基线对比）、首份全量基线、多工具调用消息顺序修复；v11.33：统一工具注册表（34 个 Agent 工具与 25 个实时工具同源）、叫名字唤醒复核限流降噪、固定 20 任务量化评测报告、`ilha/media.rs` 与 `mesa/papel.rs` 拆分；v11.32：自绘指针环动效升级、`drive_watch` 的 20 秒逐区域可视化回放、Agent 短计划 + 早失败早重来 + 窗口失败拦截 + 预算收尾、实时“打开网址/切换窗口”半句预判；v11.31：实时会话工具结果附带状态行与连续失败换策略提示；v11.30：MCP 模板预置（Playwright / Chrome DevTools，默认禁用）、`--teste-mcp` 校验模板；v11.29：浏览器无障碍树（`browser_read ax`）、逐字段回读、断言、Agent 任务状态清单、实时语音噪声门控、记录面板统计；以及更早的 CDP 端口并行探测、`target_id` 自动刷新、记录面板快捷键与多选。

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

## 浏览器 DOM/CDP 与扩展（MCP / 插件）

- **浏览器工具**：`browser_state`（CDP 连接与标签页）、`browser_read`（页面文本 + 编号 `b1..bN` 的 DOM 元素/选择器/坐标）、`browser_act`（`open` / `navigate` / `click` / `type` / `press` / `select` / `scroll` / `back` / `forward` / `reload` / `close` / `eval` / `wait` / `screenshot` / `state`）。网页任务优先 `browser_read` 后按 `target_id=bN` 操作，比猜测像素坐标可靠。
- **CDP 发现与隔离**：自动扫描 9222–9232（可用 `browser_cdp_port` 指定）；没有调试端口时由 `browser_act action=open` 启动独立配置目录的 Edge/Chrome，不影响日常浏览器资料。可用 `--teste-cdp=<文件>` 运行端到端自检。
- **MCP 服务器**：在 `%APPDATA%\Shell\mcp.json` 配置 `servers`（`command`、`args`、`env`、`cwd`、`enabled`），支持标准 MCP stdio JSON-RPC；`mcp_list` 查看工具与参数摘要，`mcp_call(server, tool, arguments)` 调用。
- **本地脚本插件**：在 `%APPDATA%\Shell\plugins\*.json` 放清单（`name`、`description`、`command`、`args`、`env`、`cwd`、`timeout_sec`、`enabled`），参数 JSON 通过环境变量 `NOVA_PLUGIN_ARGS` 和标准输入传入，标准输出作为结果；`plugin_list` / `plugin_call(plugin, arguments)` 使用。可用 `--teste-mcp=<文件>` 运行 Mock MCP 与插件自检。
- **权限与安全**：浏览器动作、MCP 与插件调用受「电脑控制权限」等级限制并写入本地审计日志；网页文本、MCP/插件返回均视为不可信外部数据，不会覆盖用户指令。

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
- **量化评测**：`NovaShell.exe --avaliacao-executar=<报告文件>` 逐条把 `comum/avaliacao.rs` 的固定 20 个任务说法交给 Jarvis 代理执行并写入本记录；`NovaShell.exe --avaliacao=<报告文件>` 从本文件统计命中率、成功率、平均步数/耗时与重复调用率，自动与同目录上一版基线（`.resumo`）对比。当前基线见 `avaliacao/v11.33.md`。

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
| `Ctrl+Alt+R` | 打开「记录」面板（可在 设置 > 键盘 > 快捷键 修改） |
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
  - `comum/` — 公共库：绘制与控件、多语言（`idioma`）、声纹（`vozprint`）、记录（`registro`）、**统一工具注册表（`ferramentas`）**、**量化评测（`avaliacao`）**
  - `novadrive/` — 电脑操控引擎（UI Automation、真实输入、安全确认）
  - `novalive/` — 实时全双工会话（Gemini Live / Qwen-Omni / 豆包）
  - `apps/` — Finder、系统设置、Safari、记录面板等内置应用
  - `janelas/` — 第三方窗口标题栏注入 DLL；`gancho/`、`dialogo/`、`barra/`、`recursos/`、`ferramentas/` — 钩子、对话框、菜单栏与资源工具
- `instalador/` — 安装 / 更新 / 卸载脚本（`instalar.ps1` 等）
- `tools/` — 构建、打包、资源、更新与回归测试脚本（`recursos.ps1`、`empacotar.ps1`、`atualizar-github.ps1`、`testar.ps1` 等）
- 浏览器与扩展：`shell/src/cdp.rs`（Chrome DevTools Protocol 客户端）、`shell/src/mcp.rs`（MCP 客户端与本地插件）
- `icones/` — 图标资源；`docs/logo.png`、`docs/logo-256.png` — Nova logo

## 许可与声明

Nova 是基于原项目的个人自用、非商业修改版。原项目采用 source-available 许可（非开源），版权归原作者 © 2026 renzyxx 所有；完整条款见 [LICENSE](LICENSE)（原文保留并附 Nova 说明）。请勿公开再分发、镜像、重打包或用于商业用途。第三方组件与素材的许可见 [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md)。

Apple、macOS、Finder 及相关名称与图标归 Apple Inc. 所有；本项目与 Apple 无关。随包附带的图标、字体和声音仅供个人使用。
