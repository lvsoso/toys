# 技术来源与核对边界

核对日期：**2026-11-29**。下列均为项目官方文档、官方仓库或维护者发布的 API 文档。内容用于支持技术选型与 P0 计划，不构成本项目已经编译、运行或通过验收的证明。

## 使用方式

执行者首先读取所选依赖版本对应的文档，再参考官方主分支。链接中的 `main`、`latest` 和没有版本号的页面会变化；实际项目应在完成选型后记录依赖版本、commit、`Cargo.lock` 和文档核对日期。

文档明确区分三类内容：官方资料能够证明的能力、基于这些能力提出的工程设计、必须由真实机器验证的行为。GPUI 支持一个平台，不意味着该平台上的快捷键、托盘、Spaces 和所有输入法已经自动满足产品要求。

## S01 GPUI 官方架构与平台

- 页面：[GPUI Examples](https://gpui.rs/examples/)
- 补充入口：[GPUI 官网](https://gpui.rs/)
- 支持的事实：GPUI 使用 GPU 绘制自己的界面；官方列出 macOS、Windows、Linux 的渲染与窗口后端。
- 规划用途：Rust + GPUI 可以作为桌面面板的 UI 基础；不能再沿用早期“Windows 尚不支持”的说法。
- 适用边界：自绘控件不是系统原生控件的自动包装；桌面集成和输入体验仍需要应用负责。

## S02 GPUI 官方 README

- 页面：[zed/crates/gpui/README.md](https://github.com/zed-industries/zed/blob/main/crates/gpui/README.md)
- 支持的事实：官方说明仍处于 pre-1.0，会发生破坏性 API 变化；介绍 Entity、View、Action 和集成平台事件循环的异步机制。
- 规划用途：锁定依赖与工具链；将 GUI 和业务状态分开；显式处理与其他异步 runtime 的连接。
- 适用边界：该链接是 Zed 主分支。README 中独立 GPUI 应用的依赖和启动示例，不能直接混用于某个 Kit 发布版本。

## S03 GPUI Kit 安装与配套版本

- 页面：[Installation Guide](https://gpui-kit.com/docs/installation/)
- 仓库：[longbridge/gpui-kit](https://github.com/longbridge/gpui-kit)
- 旧入口：[longbridge/gpui-component](https://github.com/longbridge/gpui-component)，核对时重定向到上述 Kit 仓库。
- 核对时的页面观察：安装页使用 `gpui-kit 0.11.0`；列出 macOS 15 或以上；为其当前锁定依赖图建议 Rust 1.92 或以上；说明 Kit 引入配套 GPUI crates，页面记录的快照是 `gpui-pre 0.3.14`。
- 规划用途：先核对真实目标 Mac，再采用 Kit 配套依赖；优先通过 `gpui_kit` 重导出使用相关类型。
- 适用边界：这些是核对当天的版本观察，不是永久的最低版本，也不代表用户机器已经符合。Rust 版本说明中提到 Linux 平台 `oo7` 依赖，不能据此把所有旧 GPUI 发布版的要求统一说成 1.92。
- 特别说明：文档将 `gpui-pre` 描述为从特定 Zed commit 发布的快照与版本对齐路径；它不是另一套渲染实现。新快照不自动代表当前 Kit 版本已经兼容。

## S04 GPUI Kit 输入与粘贴

- 页面：[Input](https://gpui-kit.com/component/input/)
- 重点章节：Paste Hook、Handle Input Events、Context Menu。
- 支持的事实：`Input`、`Textarea`、`Editor` 提供 `on_paste`；可在默认文字插入之前处理图片与文件条目；应用可把图片存成附件状态。
- 规划用途：输入组件负责文本编辑，应用负责图片附件及发送结构；普通文字保留默认粘贴行为。
- 适用边界：文档 API 存在不等同于所有来源应用的剪贴板格式都已验证；Finder 文件、系统截图和网页复制应分别测试。

## S05 GPUI Kit 多行输入

- 页面：[Textarea](https://gpui-kit.com/component/textarea/)
- 支持的事实：提供普通多行文本输入，支持按内容自动增高，超过设定行数后滚动。
- 规划用途：聊天输入框复用现成编辑能力；避免首版自研 Unicode 光标、选区和撤销系统。
- 适用边界：中文候选确认、焦点切换、快捷键优先级需要在真实 IME 上验收。

## S06 GPUI Kit 窗口指南

- 页面：[Window Guide](https://gpui-kit.com/docs/window/)
- 支持的事实：Kit 的窗口入口与 Root 管理；窗口句柄与 Entity 的区别；Window 的焦点、激活与几何接口；全局坐标、窗口局部坐标和缩放的边界。
- 规划用途：保留窗口和应用状态的正确句柄；按需恢复焦点；多屏定位在平台边界做坐标转换。
- 适用边界：窗口激活和输入组件焦点是不同步骤。指南没有替应用验证完整的跨 Spaces、全屏面板行为。

## S07 已发布 GPUI 的窗口与剪贴板 API

- 页面：[WindowOptions](https://docs.rs/gpui/latest/gpui/struct.WindowOptions.html)
- 页面：[WindowBackgroundAppearance](https://docs.rs/gpui/latest/gpui/enum.WindowBackgroundAppearance.html)
- 页面：[ClipboardItem](https://docs.rs/gpui/latest/gpui/struct.ClipboardItem.html)
- 支持的事实：已发布 GPUI 有窗口范围、焦点、初始显示、显示器等设置；背景有透明与模糊选项；剪贴板有图片条目。
- 规划用途：证明框架具备相关基础设施；深色或透明面板可作为原型视觉方案。
- 适用边界：核对时这些页面对应独立发布的 `gpui 0.2.2`，不是所选 Kit 快照的 API 合同。模糊背景文档明确存在平台支持限制。写实现时以实际 Kit 对应 API 为准。

## S08 GPUI 本体许可与输入示例

- 页面：[GPUI Cargo.toml](https://github.com/zed-industries/zed/blob/main/crates/gpui/Cargo.toml)
- 页面：[GPUI input.rs 示例](https://github.com/zed-industries/zed/blob/main/crates/gpui/examples/input.rs)
- 支持的事实：GPUI crate manifest 标明 Apache-2.0；官方提供自行接入文本编辑与平台输入的示例。
- 规划用途：核对框架本体的许可；遇到输入问题时参考实际实现。
- 适用边界：不能将 GPUI 本体许可推广为 Zed 整个仓库所有文件的许可。复制或引入其他模块时需要检查对应文件与 package 信息。示例用于理解机制，首版仍优先复用组件。

## S09 global-hotkey

- 页面：[tauri-apps/global-hotkey](https://github.com/tauri-apps/global-hotkey)
- 支持的事实：提供桌面全局快捷键；核对时声明支持 Windows、macOS 和 Linux X11；macOS 要求主线程事件循环及在主线程创建 manager。
- 规划用途：macOS 全局呼出快捷键的候选实现；先验证与 GPUI 的主线程生命周期集成。
- 适用边界：此库来自 Tauri 维护生态，不意味着项目需要引入 Tauri 窗口或 WebView。其 X11 支持不能被写成 Wayland 全局快捷键已解决。README 不能证明所有快捷键组合都能注册。

## S10 tray-icon

- 页面：[tauri-apps/tray-icon](https://github.com/tauri-apps/tray-icon)
- 支持的事实：提供桌面托盘或菜单栏图标；macOS 创建和事件循环依赖主线程；不同平台有自己的后端要求。
- 规划用途：面板隐藏后的常驻入口，提供显示、设置、退出等操作。
- 适用边界：创建对象、对象生命周期、菜单回调与应用退出行为都需在所选版本上验证；不能只拷贝另一个 GUI 框架的事件循环示例。

## S11 Apple 窗口集合行为

- 页面：[NSWindow.CollectionBehavior](https://developer.apple.com/documentation/appkit/nswindow/collectionbehavior-swift.struct)
- 可读取版本：[Apple 官方 Markdown](https://developer.apple.com/documentation/appkit/nswindow/collectionbehavior-swift.struct.md)
- 支持的事实：窗口在 Spaces、Mission Control、全屏和 Stage Manager 中的行为由相关选项影响；选项作用范围不同，部分选项互斥。
- 规划用途：分别验证当前 Space、其他应用全屏以及多窗口管理环境；需要时由隔离的 macOS 适配层处理。
- 适用边界：这些是系统 API 语义，不是对当前 GPUI 封装能力或任意窗口组合行为的保证。选项组合及 API 可用版本要依据实际支持系统确定。

## S12 GPUI Kit 桌面打包

- 页面：[Packaging Desktop Apps](https://gpui-kit.com/docs/packaging/)
- 支持的事实：release 可执行文件与安装/分发包是不同交付物；应用负责包身份、资源、签名及发布验证；macOS `.app` 包含固定目录与身份信息。
- 规划用途：P0 即验证真实 `.app` 的 Finder 启动、资源定位和常驻行为；记录用于构建的依赖锁、目标系统和架构。
- 适用边界：本地应用包可启动不代表已完成对外分发签名、公证或干净机器验收；本资料包没有执行这些步骤。

## S13 Markdown 回答显示

- 页面：[GPUI Kit TextView](https://gpui-kit.com/component/text-view/)
- 用途：评估 Markdown、文本选择和代码块动作；最终仍需验证未完成流式文本的渲染表现。

## S14 Rust 异步任务与通道

- 页面：[Tokio Spawning](https://tokio.rs/tokio/tutorial/spawning)
- 页面：[Tokio Channels](https://tokio.rs/tokio/tutorial/channels)
- 用途：实现明确的网络任务所有权和消息通道；GPUI 主线程与 Tokio 的桥接方式由本项目验证。

## S15 Rust 音频采集候选

- 仓库：[RustAudio/cpal](https://github.com/RustAudio/cpal)
- 用途：后续语音阶段的音频输入/输出基础候选。音频采集、ASR 模型调用和完整实时对话分别实现。

## S16 麦克风权限

- 页面：[Apple 媒体采集授权](https://developer.apple.com/documentation/avfoundation/requesting-authorization-to-capture-and-save-media)
- 页面：[macOS 媒体采集授权](https://developer.apple.com/documentation/bundleresources/requesting-authorization-for-media-capture-on-macos)
- 用途：语音阶段核对麦克风用途描述、授权请求和拒绝后的行为，按真实签名与运行配置验证。

## S17 系统凭据与 macOS 分发

- 页面：[Apple Keychain services](https://developer.apple.com/documentation/security/keychain-services.md)
- 页面：[Apple 软件公证](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution.md)
- 用途：凭据使用系统安全存储；面向他人分发时核对 Developer ID、Hardened Runtime 和公证流程。当前实施包没有进行任何分发操作。

## S18 MCP Rust 工具接入

- 仓库：[modelcontextprotocol/rust-sdk](https://github.com/modelcontextprotocol/rust-sdk)
- 用途：P4 对接已有工具服务时评估官方 `rmcp`，按服务选择 stdio 或 Streamable HTTP。协议接入不替代应用的执行范围和取消规则。

## S19 Linux 后续适配

- 规范：[XDG GlobalShortcuts portal](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.GlobalShortcuts.html)
- 仓库：[1Password/arboard](https://github.com/1Password/arboard)
- 用途：后续分别核对 Wayland 全局快捷键和剪贴板后端。具体桌面环境支持由实测记录，不能从 GPUI 渲染支持推断。

## 已发现的版本漂移风险

| 风险 | 本次观察 | 实施规则 |
| --- | --- | --- |
| 仓库更名 | 原 `gpui-component` 仓库入口跳转为 `gpui-kit`，组件层仍存在 | 使用当前仓库和选定版本的文档；不要将旧教程的依赖写法默认视为当前 API |
| 发布版与主分支不同 | 独立 `gpui`、Zed Git main、Kit 的 `gpui-pre` 快照不是同一个版本来源 | 选定一条配套依赖路径，再核对类型和初始化方式 |
| 文档样例不同步 | 核对时 Kit 主分支 README 存在不同版本号示例，安装页使用 0.11.0 | 以实际发布包与锁定依赖图验证，避免机械复制多个页面的版本号 |
| 最低系统要求不同 | 当前 Kit 安装页明确 macOS 15+，不能自动推导所有 GPUI 版本相同 | 先读真实系统版本，确定支持范围后再编码 |
| 平台支持范围不同 | GPUI 有 Linux 后端；候选全局快捷键库只声明 Linux X11 | UI、快捷键、托盘、录音等分别记录平台支持，不合并为一个“跨平台已完成”结论 |
| 外观能力不是交互保证 | API 提供窗口透明、显示和焦点等设置 | 以真实输入法、系统窗口管理和 `.app` 启动验证闭环 |

## 本资料未声称已经完成的事项

- 尚未确认实际开发 Mac 的 OS、架构和输入法。
- 尚未创建或编译 Rust 项目，尚未产生应用 `Cargo.lock` 或 `.app`。
- 尚未验证快捷键、中文 IME、窗口焦点、图片粘贴、Spaces、全屏或多屏。
- 尚未测量性能、空闲占用、模型延迟或录音体验。
- 尚未完成发布签名、公证、更新与分发。

以上是资料包编制时的初始状态。2026-11-29 已开始本地实施；最新实际状态见 [P0_REPORT.md](P0_REPORT.md)。来源核对不代替运行验收，不根据文档或代码生成结果自动判定通过。
