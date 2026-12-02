# 实施进度与续接记录

最后更新：2026-12-03

## 当前阶段

**P1 双接入已实现，验收未齐。本地 Codex、DeepSeek 和 Gemini 已完成真实请求验证；底部输入区、模型菜单、固定悬浮（Pin）与原生边角缩放 UI 已实现并通过自动化与原生冒烟测试。DeepSeek Keychain 保存和重启后读取通过；Gemini 保存后调用通过。P0 未完成的真实桌面验收及本轮手工拖拽／失焦真机验收继续保留。**

## 固定悬浮（Pin）、原生边角缩放与记住窗口位置（2026-12-03）

- **固定悬浮（Pin）**：顶栏右侧新增 Pin 切换按钮（快捷键 `Cmd+Shift+P`），固定时按钮高亮薄荷绿并在顶栏左侧显示“已固定 / Pinned”文字标记。开启后窗口失去焦点或对话态按 `Esc` 不再自动隐藏（图片预览、输入法组合和设置页仍可正常按 `Esc` 退出）；窗口已可见时再次呼出聚焦保持当前位置不跳回居中；聚焦态按全局快捷键仍可显式收起。
- **原生边角拖拽缩放与响应式 UI**：`WindowOptions` 启用 `is_resizable: true` 与 `window_min_size(420, 220)`，并在 `src/platform/macos.rs` 中对无标题栏 `NSPanel` 追加 `NSWindowStyleMask::Resizable`、设置 `setContentMinSize` 并隐藏三颗系统交通灯按钮，继续保留原生系统圆角与中文输入法路径。面板右下角增加低对比度缩放角标提示。
- **缩放布局适配**：在 `Panel::render` 中通过 `sync_user_resize` 记录用户手动拖拽后的宽度与分模式高度（紧凑输入、展开对话、设置页），避免 `window.bounds_changed` 重入实体借用，也不会在发送消息、贴图或切换设置时被重置。紧凑态输入框随窗口高度伸缩（长草稿仍固定在容器内滚动），展开态额外高度全部分配给对话区；顶栏、底部模型选择器与下拉浮层、附件行和设置页表单行均补充 `min_w_0`／换行／动态宽度限制，窄至 `420 × 220` 时按钮不裁切。
- **记住窗口位置（默认开启）**：`Settings` 新增 `remember_position: bool`（默认 `true`，兼容旧配置）和可选 `window_position: { x, top }`（按顶栏左上角逻辑点记录，避免紧凑／展开切换导致漂移）。设置页“通用”区域新增「记住窗口位置（开启 / 关闭）」分段切换，取消/Esc 丢弃未保存编辑。开启时在拖动后隐藏、再次呼出及重启应用均恢复最后位置；原显示器断开时自动回退到鼠标所在屏居中。关闭时每次从隐藏呼出恢复居中并清除已存位置。仅生产入口写盘，`native_smoke` 保持零配置 I/O。
- **验证结果**：`cargo test --locked --lib --bin desktop-assistant`（21 项库测试、1 项运行时测试与 1 项相邻屏幕边界测试，含 `remember_position`／`window_position` 默认升级与往返序列化测试）、`cargo test --locked --test native_smoke`（22 项原生窗口检查，新增 Pin 行为、原生 Resizable／缩放布局以及记住位置／断屏回退／关闭居中回归）、`cargo clippy --locked --all-targets --test native_smoke --test codex_smoke -- -D warnings`、`cargo fmt --all -- --check` 及 `rustfmt --edition 2024 --check src/smoke.rs` 全部通过。
- **审查修复**：位置写入与设置保存按顺序完成，配置读取失败时保留原文件。双屏共用边界只匹配一块屏幕。新增回归复现了 420 × 220 展开窗口粘贴图片后输入框下缘超过窗口的问题。缩短输入区并缩小缩略图后，带状态提示时输入区和底部操作栏也能同时显示。
- **尚未验证**：真实鼠标在桌面拖拽移动／缩放、跨应用悬浮、多显示器拔插与重启 `.app` 恢复位置仍需人工实机操作验证；尚未重新打包 `.app`。

## Stitch v2（2026-12-01）

- 紧凑输入、展开对话、设置和模型菜单已按 v2 调整。品牌为 lvsoso，菜单栏使用单色模板图标。macOS 应用标识、钥匙串服务和现有包路径沿用原值。
- 模型浮层使用当前服务的型号与实际选中项。常用列表直接展示，长列表可滚动。菜单在面板内向上弹出，空输入窗口高 250 点，顶栏与常用选项可以同时显示。设置的“通用”区域提供快捷键和语言，跟随系统时以 macOS 首选语言决定中文或英文。保存后更新现有输入框、错误提示与菜单，保留当前会话原文。
- 单元测试 20 项、运行时测试 1 项、HTTP 集成测试 7 项、隔离 Codex 测试及原生窗口测试 18 项全部通过。使用 `cargo test --locked --lib --bin desktop-assistant`、`cargo test --locked --test providers --test codex_smoke`、`cargo test --locked --test native_smoke`。Clippy、Cargo fmt 和 smoke 文件独立 rustfmt 检查通过。
- 双语实机验证使用独立进程、临时配置和模拟回答。已核对旧配置兼容、显式保存英语后进入第二进程恢复、取消语言编辑、系统菜单的图像模板和双语标题。原生键盘事件验证模型菜单的方向键、Enter 保存、Esc 返回输入和进入自定义设置；较长列表可滚动到自定义入口。共保留 11 张原生截图，覆盖两种语言和保存后状态。对话通过正常发送入口与模拟流生成。截图见[紧凑输入](evidence/stitch-v2-zh-02-attachment.png)、[展开对话](evidence/stitch-v2-zh-03-chat.png)、[中文设置](evidence/stitch-v2-zh-04-settings.png)、[英文设置](evidence/stitch-v2-en-04-settings.png)与[模型菜单](evidence/stitch-v2-en-05-models.png)。
- 首次中文截图驱动在完成六项检查后于 AppKit 的 Touch Bar 观察器清理时异常退出。最终双语流程分别通过六项检查，两个进程均正常退出；补拍对话的两个进程也正常退出。首次异常的根因尚未确认。没有更改系统语言或使用真实账户发起请求，多屏及真实系统输入法候选仍沿用现有验收边界。
- `bash scripts/package.sh release` 完成本机 x86_64 应用包构建。plist、签名和包内可执行文件已核验，release 与包内 Mach-O UUID 均为 `3002CA4E-805A-3099-95DA-385DBE0404E1`。已运行的实例保留其临时会话。

## 原生界面改版（2026-12-01）

- 用 `.stitch/designs` 中的三张原稿更新紧凑输入、展开对话与设置页。面板宽 580 点，紧凑态高 218 点，带草稿图片时高 278 点，展开对话高 620 点，设置页高 548 点。原生窗口仍按显示器可用区域限制实际尺寸。
- 新输入卡包括当前模型、主动粘贴图片、禁用的麦克风和发送／停止。每条回答及其中的代码块都可以复制。停止或失败的最后一次回答可以重试。长草稿在输入框内滚动。
- 设置统一保存接入参数和快捷键。取消、返回、Esc 丢弃本轮编辑和待保存的密钥。冲突保留原热键。写入失败时应用尝试恢复旧配置和注册状态，回滚失败会显示提示。普通配置文件与系统钥匙串分别写入，强制终止进程仍可能打断保存。
- 在 Intel macOS 15.3 上，`cargo test --locked --lib --bin desktop-assistant` 通过 18 项库测试及 1 项运行时测试。`cargo test --locked --test providers --test codex_smoke` 通过 7 项 HTTP 用例及隔离 Codex 测试。`cargo test --locked --test native_smoke` 通过 18 项原生窗口检查，包含 Esc 丢弃设置编辑、热键保存冲突、附件预览、长草稿和流式停止／重试。
- 额外用临时原生窗口执行两项保存检查。仅将设置目录指向测试目录，验证统一保存后返回会话并能回读配置，以及阻止普通文件写入时恢复原热键且旧配置可读。
- `cargo clippy --locked --all-targets --test native_smoke --test codex_smoke -- -D warnings`、`cargo fmt --all -- --check` 与 include 文件的独立 rustfmt 均通过。`bash scripts/package.sh release` 构建成功，应用包的 plist 和本地签名通过验证，包内与 release 可执行文件 UUID 均为 `00A49FD6-C6FB-3B86-B1CD-CA7E524623FC`。
- 已核对十张本机窗口截图，包括[带附件输入](evidence/stitch-02-attachment.png)、[展开对话](evidence/stitch-05-expanded-chat.png)、[Provider 设置](evidence/stitch-08-settings-provider.png)、[Codex 设置](evidence/stitch-09-settings-codex.png)与[模型菜单](evidence/stitch-10-model-menu.png)。实际点击验证了缩略图预览、关闭、移除，以及设置和模型菜单入口。
- 本轮截图使用模拟回答。真实账户、系统输入法候选交互、真实密钥写入和多显示器场景未重新验收。生成新包时保留了已运行的旧实例与其临时会话。

## 已实现

- Rust + GPUI Kit 0.11.0 / gpui-pre 0.3.14，锁定 Cargo.lock；macOS 最低版本声明 15.0。
- 同一常驻面板、全局热键、菜单栏、中文文字输入、图片附件预览、真实文字流、停止、复制、重试和新问题。
- 独立核心状态携带会话/请求 ID；有界异步通道；临时会话与图片仅驻留内存。
- 单实例锁、热键设置与实际 .app 打包及 ad-hoc 签名。
- P1 双接入：Codex CLI 0.172.0 公开 App Server 与 Chat Completions Provider；提供 DeepSeek 和 Gemini 官方地址预设。新安装默认 Codex；当前机器已由用户保存 Gemini key，当前模型为 gemini-3.5-flash-lite。
- 显式 Tokio runtime、有界事件通道、请求取消与子进程回收；仅成功轮次进入追问上下文。Keychain 凭据实现与非敏感设置分离。
- Codex 工具隔离、ephemeral 会话和隔离目录正文不落盘检查通过；不提取 token，不改用户 Codex 配置。

## P0 审查修复

1. 原生测试入口调用错误，导致测试无法编译；改为实际的 `ui::smoke::run`。
2. 热键测试重复创建 Carbon handler 导致失败；测试改为复用已有 manager，真实验证注册冲突和旧键释放。
3. 原生外框改变后 GPUI 仍按旧高度绘制；原生尺寸更新后同步 GPUI bounds，消除展开后的空白。回归断言先失败再通过。
4. Kit 根背景、自绘圆角与系统外框不一致；最终使用系统原生圆角，根节点和内容区统一为纯色 #101315，去掉重复自绘圆角和边线。没有背景图片。
5. 图片预览和聊天层重叠；预览只渲染图片与关闭入口，返回后恢复会话。
6. 设置混入聊天；改为面板内独立设置页，提供“返回会话”，保留草稿、图片、回答和任务。

## P0 验证记录

- 当前系统复核：macOS 15.3 (24D60)，x86_64；Rust/Cargo 1.99.1，Command Line Tools。
- `cargo test --locked --lib`：10 项通过。
- 原生冒烟测试：15 项通过，包含设置页焦点与会话保留检查。使用 `cargo test --locked --test native_smoke` 显式运行；普通 `cargo test` 不执行此 GUI 目标。
- `cargo clippy --locked --all-targets --test native_smoke -- -D warnings`、Cargo fmt 和单独 smoke 文件 rustfmt 检查通过。
- debug/release 构建、plist 和签名校验通过；设置页修复后的最终 release 包已启动并截图复验。
- 已从 Finder 双击实际 release .app 启动；不依赖开发终端。
- 实际界面已验证：正常圆角、设置/回答展开尺寸、系统拼音选词、组合 Enter 不误发、换行、粘贴撤销、流中编辑和停止、Preview 图片粘贴、Finder 文件路径拒绝。
- 预览页只剩关闭按钮，设置和回答不再叠在图片上；关闭预览可恢复原内容。独立设置页实际仅显示返回按钮、快捷键输入和应用按钮；返回后原草稿保持不变。最终原生圆角、拼音 n/i/Space 输入“你”和设置页 Cmd+N 返回新会话均已实测。
- 详细证据、SP/AC 映射见 [P0_REPORT.md](P0_REPORT.md)。

## P1 验证记录

- `cargo test --locked --lib --bin desktop-assistant`：16 个 lib 测试、1 个 runtime 测试通过。
- `cargo test --locked --test providers --test codex_smoke`：6 个 HTTP 集成测试和真实 Codex CLI 的隔离测试通过。工具列表为空、继承 MCP 未启动、测试正文未落盘。
- `cargo test --locked --test codex_smoke -- --live`：真实登录请求通过，收到 P1_OK。
- `cargo test --locked --test native_smoke`：15 项通过。`cargo clippy --locked --all-targets --test native_smoke --test codex_smoke -- -D warnings`、`cargo fmt --check` 通过。
- debug 包已验证中文问答、追问、复制、展开/收起、等待阶段停止、流中停止、草稿保留、重试和设置隔离。停止后进程树确认自有 Codex 子进程退出。
- `bash scripts/package.sh release`：5 分 43 秒完成，plist 与 ad-hoc 签名校验通过；包内可执行文件与 release 产物的 Mach-O UUID 一致。签名会改变整文件字节，未以字节相等作为通过条件。当前应用身份和包名沿用 P0，避免改变设置与单实例入口。
- 最终 release `.app` 已重新启动，真实 Codex 问答返回 RELEASE_OK；紧凑、回答、独立 Provider 设置的圆角和布局复验正常。旧 debug 测试进程通过 SIGTERM 结束，仅含合成内容；不把该重启过程记为菜单退出验收。
- 用户已自行保存 DeepSeek key。release 包已通过真实中文问答、追问、复制、首段前停止、重试、流中停止与草稿保留。长回答触发输出上限时显示原因并保留部分正文。
- 重启 release 应用后未重新填写 key，直接请求返回 DEEPSEEK_RESTART_OK；临时聊天和草稿没有恢复。此次为 SIGTERM 后重启，不替代菜单退出验收。
- 应用普通目录仅有 instance.lock 与 settings.json；JSON 只有六个预期非敏感字段。没有读取 key 原文或打印凭据。
- 具体文件、测试边界和可复制手测步骤见 [P1_REPORT.md](P1_REPORT.md)。

## 重试重复提问修复（2026-11-30）

- 用户截图确认旧实现把停止后的重试展示为第二条相同提问；前次“重试通过”只覆盖请求重发，没有覆盖提问展示数量。
- `Run.retry_of` 明确关联重试请求；界面只展示一次原提问，后续标为“重新回答”，旧部分回答及停止/失败状态保留。相同文本的普通发送仍是独立提问。
- 修改范围：`src/core.rs`、`src/ui.rs`、`src/smoke.rs` 与相关文档；没有修改 Provider 协议、设置或 key。
- 新增原生回归先失败（15 通过、1 失败，重试关联为 None），修复后 16 项通过；核心/协议单测 17 项与 runtime 单测 1 项通过。Clippy 和 fmt 检查通过。
- release 重新打包完成（48.86 秒），plist、签名校验通过。已启动新版，用真实 DeepSeek 执行发送→停止→重试；截图中只有一次提问，旧请求标明已停止，新请求显示重新回答并正常完成。新版包与 release 产物的 Mach-O UUID 均为 016CDE08-5A81-3FEE-80F9-B0D911F4466E。

## 底部输入、模型菜单与 Gemini（2026-11-30）

- 用户确认实施：会话在上方独立滚动，输入框、附件、模型选择与发送／停止固定在底部；复制、重试和展开／收起放在顶栏。设置和预览仍使用独立页面。
- 模型菜单复用 GPUI Kit DropdownMenu，按当前官方端点提供常用型号并保留自定义入口。切换只保存模型字段，不保存表单其他未提交字段或修改 key；生成中和保存中禁止切换。菜单 Esc 关闭而不隐藏面板已实测。
- Gemini 复用 Chat Completions Provider，提供官方地址和 gemini-3.5-flash-lite 预设。旧会话切换服务仍被拒绝；新建会话后才能保存新服务。预设不自动保存，更换预设会清空尚未保存的 key 输入。
- 初次截图验收发现自动增高的长草稿越过固定外框，盖住模型按钮；改用组件的固定三行模式，由组件处理内部滚动。新增 30 行草稿尺寸回归通过；最终安装包已截图验证第 8–10 行能在输入框内滚动，按钮没有被遮挡。
- `cargo test --locked --lib --bin desktop-assistant --test providers` 的 18 个 lib 测试、1 个 runtime 测试通过。HTTP 测试首次因沙箱禁止监听 loopback 失败，使用获准的 `cargo test --locked --test providers` 在沙箱外重跑，7 项通过；新覆盖 Gemini 路径前缀、Bearer、中文分片、结束块携带正文与 usage 块。
- `cargo test --locked --test native_smoke` 最终 18 项通过；新增预设隔离、切换忙碌限制和长草稿区域尺寸回归。Clippy（all-targets 加显式 native_smoke/codex_smoke，-D warnings）、Cargo fmt 与独立 smoke rustfmt 检查通过。
- `bash scripts/package.sh release` 最终构建 20.41 秒；plist 与 ad-hoc 签名校验通过，包内可执行文件与 release 产物 UUID 均为 A906DF57-9526-3489-94BC-C2048266E32F。最终版本已启动。重启使用 SIGTERM 结束仅含合成内容的旧实例，不作为菜单退出验收。
- DeepSeek 真实问答、长回答滚动、模型选择与草稿保留、设置页同步通过；DeepSeek 模型选择测试后恢复原 flash 型号。
- 用户自行填写并保存 Gemini key；未读取或显示 key 原文。gemini-3.5-flash-lite 中文问答成功，追问正确返回 G42；长回答观察到流式正文，停止后保留部分回答并结束忙碌状态。菜单切换到 gemini-4-hydrogen 后真实追问也返回 G42。最后恢复 gemini-3.5-flash-lite，并清空合成验收会话以便直接输入。
- 无新增依赖、协议或普通设置字段。没有改用户 Codex 配置，没有提交或推送。

## 尚未验证

- Gemini Keychain 跨进程重启读取、账户实际计费层级和剩余额度未验证；模型菜单是常用型号预设，不是账户模型列表查询。
- 用户反馈读取模型 key 时出现密码授权，随后说明可能是首次读取。只读检查确认当前每次 Provider 请求调用 Keychain，安装包使用绑定构建哈希的 ad-hoc 签名；是否同一版本每次重复提示尚未复现。固定本机签名和运行期凭据缓存均未实施，未修改钥匙串权限或证书。

- 真实用户 CODEX_HOME 未做全面正文扫描；系统钥匙串访问拒绝分支未做实机验证。
- 浏览器/终端/IDE 的全局热键循环、Esc 后原应用焦点、组合 Esc 与候选框位置。
- 真实系统截图来源的粘贴；桌面工具的截图快捷键尝试没有产生图片，不能记为应用失败或通过。
- 全屏、Spaces、独立双屏、混合缩放、拔插；首轮报告为镜像屏幕，本轮未更改显示设置。
- 菜单栏退出全链路、休眠/锁屏、Stage Manager、正式性能采样。
- 本轮桌面工具可操作和截图，不能继续以首轮 Qoder 权限状态概括所有 GUI 验收。

## 下一步

1. 在真实桌面补齐上述全局热键、焦点、系统截图与多屏交互矩阵；未验证项不标 PASS。
2. 补菜单栏正常退出、请求中退出的完整链路，并继续 P0 桌面验收。图片模型请求仍属 P2，工具执行仍属 P4。

## 本地版本归档（2026-11-30）

- 用户要求先提交当前版本。本轮仅归档父仓库 `toys` 下的 `desktop-assistant-kit`，包含 38 份源码、锁文件、构建设置、测试、资源和文档；相邻 `voice-agent` 不在范围内。
- 提交前暂存区为空，构建产物 `target/`、`dist/` 和验收截图按既有规则忽略。真实设置与 key 位于应用目录和系统钥匙串，不在项目内。候选文件的常见凭据模式检查未发现命中；未读取真实凭据。
- 本轮同步 README 的 Gemini 使用说明，并按既有条目刷新 `MANIFEST.sha256`。代码验证沿用上节最终结果，提交准备不修改程序逻辑。
- 仅本地提交，不推送。提交结果以 `git log` 为准。P0/P1 未验证项和钥匙串授权体验边界继续保留。

未改系统权限或用户 Codex 配置。已经接入真实本机 Codex、DeepSeek 和 Gemini；尚未实现正常历史、语音或工具执行。
