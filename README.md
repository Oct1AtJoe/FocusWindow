<div align="center">

<img src="assets/focus-window.png" width="96" height="96" alt="Focus Window Logo" />

# Focus Window

Windows 11 x64 原生微信 & QQ 多账号窗口管理器 · Orbit 灵动悬浮布局 · 单 EXE 零依赖

<p>
  <a href="https://github.com/Oct1AtJoe/FocusWindow/releases/latest"><img src="https://img.shields.io/github/v/release/Oct1AtJoe/FocusWindow?style=flat-square&label=Release&color=2563eb" alt="Latest Release" /></a>
  <a href="https://github.com/Oct1AtJoe/FocusWindow/releases"><img src="https://img.shields.io/github/downloads/Oct1AtJoe/FocusWindow/total?style=flat-square&label=Downloads&color=059669" alt="Total Downloads" /></a>
  <img src="https://img.shields.io/badge/Platform-Windows%2011%20x64-0078D4?style=flat-square" alt="Platform: Windows 11 x64" />
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-Proprietary%20(v1.3.1%2B)-64748b?style=flat-square" alt="License: Proprietary (v1.3.1+)" /></a>
</p>

<p>
  <a href="https://oct1atjoe.github.io/FocusWindow/"><strong>官方网站</strong></a>
  &nbsp;·&nbsp;
  <a href="https://github.com/Oct1AtJoe/FocusWindow/releases/latest/download/FocusWindow.exe"><strong>直接下载 EXE</strong></a>
  &nbsp;·&nbsp;
  <a href="https://github.com/Oct1AtJoe/FocusWindow/releases">历史版本与更新日志</a>
  &nbsp;·&nbsp;
  <a href="https://github.com/Oct1AtJoe/FocusWindow/issues">问题反馈与建议</a>
</p>

</div>

---

## 界面预览

<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/preview-dark.png" />
    <source media="(prefers-color-scheme: light)" srcset="assets/preview-light.png" />
    <img src="assets/preview-light.png" alt="Focus Window 界面预览" width="900" />
  </picture>
  <br />
  <sub>Orbit 灵动悬浮布局效果预览（88 / 216 DIP 自由收展，支持浅色 / 深色 / 跟随系统；实际运行时右侧直接承载原生微信 / QQ 窗口）</sub>
</div>

## 核心特性

| 界面与窗口管理 | 消息提醒、更新与便携架构 |
| :--- | :--- |
| **Orbit 灵动悬浮与无标题栏沉浸承载**<br />左侧悬浮栏默认收起 88 DIP、展开 216 DIP；微信与 QQ 主窗口自顶部（`y = 0`）铺满右侧承载区，无重复标题栏。直接拖拽已接入窗口顶部标题栏即可整体移动主窗口；空态或未接入时，宿主右上角提供标准最小化 / 最大化 / 关闭按钮。 | **多账号未读路由与托盘浮层 / 任务栏提醒**<br />悬停管理器托盘图标弹出自绘未读浮层（逐账号展示头像/首字、平台标与未读数或「新消息」，支持单击/双击直达对应账号未读会话）；托盘右键同步按账号拆分未读项，点击图标按有效未读数降序路由；支持 <kbd>Alt</kbd>+<kbd>U</kbd> 只看未读、<kbd>Alt</kbd>+<kbd>↓</kbd> 跳过免打扰直达未读会话；任务栏仅叠加总未读数字（超过 9 显示 `9+`）。 |
| **启动默认不自动吸窗与空态一键接入**<br />默认关闭「启动时自动接入候选窗口」，左侧边栏只显示已接入窗口、零占位；当未接入任何窗口且后台发现独立微信 / QQ 窗口时，右侧主区直接提供 **「一键接入 (N)」** 与 **「添加账号」** 单选接入，也可在「设置」中开启启动自动接入。支持拖拽排序、右键账号菜单（弹出后立即从侧栏移除）及「窗口管理」（查看 PID、逐个弹出 / 接入 / 重试 / 定位与批量接入）。 | **原生 WinHTTP 静默检查与零脚本原地自更新**<br />启动延迟 30 秒及每 6 小时静默检查 GitHub Releases（发布页重定向优先防 API 限流）；内置流式下载（可取消），严格校验文件大小、SHA-256 摘要与 PE64（`x64`）文件头；纯原生 `MoveFileExW` + `CreateProcessW` 零脚本原地替换重启，并按 `(hwnd, pid, start_time)` 三元组精准恢复窗口。 |
| **三选一侧栏标识与跨重登记忆**<br />支持三种侧栏标识：账号头像（UIA 仅内存读取左上角自身头像小区域）、备注首字（6 色色盘，无备注时复用空闲最小正整数编号）及本地头像，支持显式恢复默认编号。新备注按 16 个 UTF-16 单元校验，旧配置长备注原值保留；借助稳定账号键，重登同一账号自动沿用偏好。 | **单 EXE 绿色便携与安全退出**<br />基于 Rust、Win32、Direct2D 与 DirectWrite 构建，静态 CRT 编译，零 .NET 与 WebView 运行时依赖。拷贝至任意可写目录即开即用，配置保存在 `%APPDATA%\FocusWindow\FocusWindow.json`（首次启动自动复制迁移旧版同目录配置并保留原文件）；退出时完整恢复所有独立窗口，托盘不可用时保持可见或安全释放。 |

## 快速上手

1. **前置准备（单实例运行）**：先从其他窗口管理器弹出需要接入的微信或 QQ 窗口；切换 Focus Window 版本时请先从托盘或设置中退出旧版，同一时间仅运行一个实例。
2. **下载并运行**：前往 [Focus Window 官网](https://oct1atjoe.github.io/FocusWindow/#download) 或 [GitHub Releases](https://github.com/Oct1AtJoe/FocusWindow/releases/latest) 下载 `FocusWindow.exe`，放入任意可写目录直接启动，并登录你的微信或 QQ 账号。
3. **空态一键接入与「添加账号」单选接入**：程序默认不自动吸窗，左侧边栏仅显示已接入窗口（零占位）。当尚未接入任何窗口且后台发现已打开的微信或 QQ 主窗口时，右侧空态会直接显示 **「一键接入 (N)」**（一键收纳全部）与 **「添加账号」**（弹窗支持滚轮滚动，可单独挑选要接入的窗口、重试接入失败项，或直接启动客户端；未检测到安装路径时可手动指定主程序，能否多开由客户端自身决定）。如需启动时自动收纳，可在「设置」中开启「启动时自动接入候选窗口」。
4. **弹出即移除、收起至托盘与悬停未读浮层**：已接入账号弹出后会恢复独立窗口并立即从左侧边栏移除（不留灰态占位；全部弹出后回到右侧空态）。点击右上角关闭按钮可将管理器收至系统托盘。有未读时悬停托盘图标会弹出自绘未读浮层，按有效未读数降序分开展示各账号未读数（未知条数显示「新消息」，超过 99 显示 `99+`），单击或双击任意账号直接切换并定位其未读会话；托盘右键同样清晰区分 **「恢复窗口」**（保留当前账号与会话）与按账号列出的 **「未读消息」** 快捷项，也可切换主题或 **「退出并恢复所有窗口」**。
5. **自定义备注与侧栏标识**：已接入账号支持拖拽排序与右键菜单（切换、修改备注与标识、移到首位、弹出窗口）。按 <kbd>F2</kbd> 或右键打开 **「修改备注与标识」**，可在 **使用头像 / 备注首字（6 色色盘）/ 本地头像** 间三选一，并可随时恢复默认编号。

## 隐私与安全边界

| 授权范围内仅做什么 | 绝对不做什么 |
| :--- | :--- |
| 仅通过 Windows UIA 读取微信 / QQ 左上角头像按钮的公开昵称，用于生成跨平台隔离的稳定账号键（无法识别时仅临时绑定）。 | 绝不读取右侧聊天正文内容。 |
| 仅在选用「使用头像」时，通过 UIA 采集窗口左上角账号自身头像小区域，**仅存内存、绝不落盘**。 | 绝不读取或注入客户端进程内存，绝不读取本地聊天数据库。 |
| 仅对已接入窗口检测侧栏角标小区域、标题数字、窗口闪烁与唯一可归属托盘信号；仅在响应新消息直达或主动触发「下一个未读」时，通过 UIA 定位左侧非免打扰可见会话未读项（微信 UIA 未标出单条未读时，仅采样非免打扰可见行头像右上角小块角标兜底）。 | 绝不保存任何聊天或头像截图；普通恢复、侧栏筛选、手动切换或仅收到新消息时绝不代点会话。 |
| 版本检查与更新走 Windows 原生 WinHTTP（跟随系统代理与系统 TLS），`User-Agent` 仅包含 `FocusWindow/<version>`。 | 绝不收集或上传任何账号信息、备注配置或使用数据。 |

## 快捷键速查

| 快捷键 | 作用 |
| :--- | :--- |
| <kbd>Tab</kbd> / <kbd>Shift</kbd> + <kbd>Tab</kbd> | 在左侧悬浮栏按钮与账号间移动焦点 |
| <kbd>↑</kbd> / <kbd>↓</kbd> | 移动账号列表键盘焦点（不立即切换会话） |
| <kbd>Enter</kbd> / <kbd>Space</kbd> | 确认切换、接入或激活当前焦点项 |
| <kbd>Alt</kbd> + <kbd>B</kbd> | 收起 / 展开左侧悬浮栏 |
| <kbd>Alt</kbd> + <kbd>U</kbd> | 切换「只看未读」筛选（仅过滤侧栏，右侧保留当前会话） |
| <kbd>Alt</kbd> + <kbd>↓</kbd> | 跳到下一个有未读的普通会话 / 账号（跳过免打扰，无目标时提示并停留） |
| <kbd>Shift</kbd> + <kbd>F10</kbd> | 打开当前焦点账号的右键菜单 |
| <kbd>F2</kbd> | 修改当前焦点账号备注与标识 |
| <kbd>Ctrl</kbd> + <kbd>↑</kbd> / <kbd>↓</kbd> | 调整账号顺序（未读筛选激活时禁用） |
| <kbd>F5</kbd> | 刷新发现独立窗口（仅发现，不强接） |
| <kbd>Esc</kbd> | 关闭弹窗 / 菜单或取消焦点环 |

> **生效范围**：以上快捷键仅在焦点位于宿主侧栏（非输入区）时生效；当输入焦点进入微信或 QQ 内部后，按键交由对应客户端自行处理。

## 技术与使用细节

<details>
<summary><strong>托盘、设置、开机自启与配置存储</strong></summary>

- **托盘与安全退出**：点击右上角关闭按钮将管理器收至托盘。托盘图标启用 `NOTIFYICON_VERSION_4`，有未读时悬停弹出自绘未读浮层（支持移入光标保活、单击/双击直达对应账号未读会话、按 `Esc` 或离开自动关闭，无未读或浮层不可用时退回原生多账号汇总 Tooltip）；托盘右键菜单提供「恢复窗口」、按账号拆分的「未读消息」快捷项、主题切换及「退出并恢复所有窗口」。若系统托盘不可用，程序会保持窗口可见或安全退出以恢复全部子窗口；请勿强制结束进程，否则无法保证子窗口完整恢复。
- **设置弹窗**：支持切换跟随系统 / 浅色 / 深色主题（微信与 QQ 各自保留自身主题），控制侧栏收展，打开「窗口管理」（查看 PID、逐个弹出 / 接入 / 重试 / 定位或批量确认接入）与「快捷键」面板，管理版本更新，以及带二次确认的退出应用。
- **开机自启**：默认关闭。启用时写入当前用户注册表 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\FocusWindow`（附带 `--startup` 参数）。移动或删除 `FocusWindow.exe` 前，请先关闭开机自启。
- **启动自动接入（`auto_attach_authorized`）**：默认关闭（缺省或旧版未配置该项时均关闭；仅在「设置」中显式开启为 `true` 时生效）。开启后在手动打开程序或开机自启时一次性接入当前已有的微信与 QQ 窗口；运行中再新开或手动弹出的窗口保持独立不自动吸回，原地自更新重启时仍按 `(hwnd, pid, start_time)` 三元组精准恢复更新前已接入窗口，不受该开关关闭影响。
- **配置文件（`FocusWindow.json`）**：保存在 `%APPDATA%\FocusWindow\FocusWindow.json`；首次启动若新路径不存在且 EXE 同目录存在旧版 `FocusWindow.json`，会自动复制迁移到新路径并保留旧文件不动（新路径已存在时直接使用新路径，不覆盖）。持久化主题、侧栏收展、窗口位置与尺寸、账号顺序、手动备注、本地头像与标识色偏好（向下兼容旧版配置）。新备注按 16 个 UTF-16 单元校验，旧配置中的长备注原值保留、不静默截断；未设备注时默认编号自动复用空闲最小正整数。借助 UIA 读取左上角头像按钮公开昵称生成的跨平台隔离稳定账号键，重登同一账号可自动沿用偏好，无法识别时仅临时绑定。

</details>

<details>
<summary><strong>版本检查与原地自更新机制</strong></summary>

- **自动检查策略（`auto_check_update`）**：默认开启（旧版配置缺省为 `true`）。启动后延迟 30 秒静默检查一次，之后每 6 小时静默检查 GitHub Releases；网络异常静默忽略，检测到正式新版本时仅在左侧悬浮栏「设置」按钮右上角显示低打扰提示点。
- **重定向防限流与降级**：优先通过 GitHub 发布页重定向校验最新版本，规避共享出口 IP 的 GitHub API 速率限制；仅在确认有新版本时查询资产信息，并在 API 受限时自动降级。
- **流式下载与完整性校验**：可在「设置」弹窗随时点击「检查更新」，发现新版本后可浏览器打开「发布页」或点击「立即更新」在程序内流式下载（支持中途取消）。下载完成后严格校验文件大小、SHA-256（若 Release 资产提供摘要）与 PE64（`x64`）文件头。
- **零脚本原地替换与精准恢复**：校验通过后安全保存配置并弹出恢复全部已嵌入窗口，纯原生调用 `MoveFileExW` 与 `CreateProcessW` 完成 EXE 原地替换与无缝重启（零脚本、无 `cmd` / `powershell`）。新版启动后等待旧进程退出并自动清理 `.old` 残留，且仅按 `(hwnd, pid, start_time)` 三元组严格重新接入更新前已嵌入的窗口。
- **只读目录与网络栈**：若程序位于只读目录（如 `Program Files`），将直接提示前往发布页手动下载。所有更新请求均走 Windows 原生 WinHTTP，自动跟随系统代理与系统 TLS，`User-Agent` 仅包含 `FocusWindow/<version>`。

</details>

<details>
<summary><strong>未读识别、QQ NT / 微信适配与兼容性说明</strong></summary>

- **统计范围与托盘 / 任务栏提醒**：仅已接入的微信与 QQ 窗口参与未读统计，弹出后立即清除对应提醒并校验采样代次与 PID。检测到新消息时 Focus Window 托盘图标闪烁，客户端各自控制原生托盘图标；任务栏图标仅叠加总未读数字，超过 9 条显示 `9+`。
- **多账号路由规则**：点击管理器托盘图标时按有效未读数降序选择目标账号，同数按侧栏顺序优先（纯红点或闪烁保底计 1）；悬停托盘未读浮层或右键「未读消息」分组可直接选择指定账号并定位其未读会话；从其他软件切回窗口或最小化后点击任务栏恢复，均保持当前账号与会话不变。点击微信或 QQ 自身原生托盘图标时优先对应账号，并收纳已接入 QQ 的独立任务栏按钮（弹出后恢复）。
- **QQ NT 与微信识别适配**：QQ 适配 Windows QQ NT 独立主窗口（PMv1 混合 DPI 容器与 4 DIP 边缘适配），**需使用「效率模式」**（经典模式受限于窄面板宽度与独立聊天窗暂不支持嵌入）；结合左侧「消息」角标小区域、标题数字、窗口闪烁及唯一可归属的可见托盘图标判定未读；同一线程多 QQ 窗口忽略公共托盘歧义信号。微信结合标题、侧栏角标小区域、系统提醒与托盘明暗变化。
- **防串帧、权限与 DPI 兼容**：硬件渲染及最小化后台窗口使用独立离屏容器绘制，防止角标串帧。请以相同权限级别运行管理器和客户端；若客户端与容器 DPI 模式不匹配，将保持独立窗口并提示原因，可随时定位或重试接入。

</details>

## 反馈与安全

- **问题反馈**：请通过 [GitHub Issues](https://github.com/Oct1AtJoe/FocusWindow/issues) 提交，尽量附上 Windows 版本、微信 / QQ 版本、复现步骤与预期 / 实际表现（请勿提交聊天内容、账号等隐私信息）。
- **下载校验**：每个 Release 页面会标注 `FocusWindow.exe` 的 SHA-256，可自行核对下载文件。

## macOS 版本

当前专注 Windows 11 版本，macOS 版本暂缓适配，敬请期待。如有 macOS 使用需求，欢迎在 [GitHub Issues](https://github.com/Oct1AtJoe/FocusWindow/issues) 中反馈。

## 致谢与许可

- 项目发布与交流认可 [LINUX DO](https://linux.do) 社区。
- v1.3.0 及更早版本曾按 MIT License 公开发布（历史记录保留于本仓库 git 历史）；自 v1.3.1 起为专有软件，保留所有权利，详见 [LICENSE](LICENSE) 说明。
