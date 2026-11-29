# 实施进度与续接记录

最后更新：2026-11-30

## 当前阶段

**P1 双接入已实现，验收未齐。本地 Codex、DeepSeek 和 Gemini 已完成真实请求验证；底部输入区和模型菜单已实现并实机验收。DeepSeek Keychain 保存和重启后读取通过；Gemini 保存后调用通过。P0 未完成的真实桌面验收继续保留。**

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
