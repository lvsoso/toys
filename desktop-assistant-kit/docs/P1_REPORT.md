# P1 双接入实施与验收报告

更新日期：2026-11-30。

## 结论

本机 Codex 和 Provider 两种文字接入已实现。Codex 与 DeepSeek 的真实问答、追问、流式显示和停止已通过。DeepSeek 的 Keychain 保存及重启读取、本机 HTTP 协议回归通过。**菜单退出及部分桌面用例尚未验齐，P1 尚未整体通过。** P0 未完成的桌面矩阵继续保留。

本轮按用户授权实施双接入。使用范围为本人本机，允许独立窗口验收。没有修改用户 Codex 配置，没有提取登录 token，没有提交或推送代码。

## 环境与版本

| 项目 | 实际值或边界 |
|---|---|
| 系统 | Intel x86_64，macOS 15.3 (24D60) |
| 工具链 | Rust/Cargo 1.99.1，Command Line Tools，SDK 15.2 |
| UI | gpui-kit 0.11.0，gpui-pre 0.3.14 |
| 网络 | reqwest 0.12.28，Tokio 1.54.1，tokio-util 0.7.20 |
| 凭据 | security-framework 3.7.0，macOS Keychain |
| 本机 Codex | CLI 0.172.0，公开 App Server stdio；其他版本主动拒绝 |
| Provider | Chat Completions SSE；DeepSeek 默认地址 https://api.deepseek.com，模型 deepseek-flash |
| 应用身份 | local.desktop-assistant.p0；包名沿用 Desktop Assistant P0.app |

## 实现范围

- `core.rs` 保留会话/请求 ID 和文字/图片内容块，增加等待和失败状态；终态拒绝晚到事件。
- `providers/mod.rs` 只将成功完成的历史轮次加入上下文。图片发送前明确拒绝并保留附件。输入上下文上限 128 KiB，输出上限 1 MiB。
- `providers/chat.rs` 解析 SSE 的跨块 UTF-8、换行和事件边界，要求正常 finish_reason 与 `[DONE]`。处理鉴权、限流、服务端错误、断流、非法 JSON 和工具调用；不回显原始错误正文。
- `providers/codex.rs` 通过公开 App Server 使用本人现有登录。每次请求新建 ephemeral thread，注入已完成历史。先读配置，再逐项禁用继承的 MCP，同时禁用 shell、插件、hooks、应用、浏览器和其他工具能力。
- `runtime.rs` 显式持有两线程 Tokio runtime，使用 32 项有界事件通道。停止和退出发取消信号；Codex 对准确的 thread/turn 发 interrupt，并回收自有子进程。
- `settings.rs` 保存非敏感 JSON；key 按完整端点进入 Keychain。远程地址必须 HTTPS，loopback 可以 HTTP；拒绝 URL 内嵌凭据、query、fragment，HTTP 不跟随重定向。
- `ui.rs` 提供两种接入设置、流式回答、追问、停止、复制、重试、展开和收起。切换目标服务前要求新建会话；请求期间禁止保存接入设置。设置、聊天、预览分别显示，保留原生圆角和统一纯色背景。

首段等待上限为 120 秒，流读取空闲上限为 60 秒，总时限为 300 秒。空闲指未收到新的网络块或 Codex 事件，不是“文本没有增长”；持续心跳仍受总时限限制。应用不自动重试。DeepSeek 的 reasoning_content 不显示，也不作为回答上下文回传。

P1 只做文字。图片模型请求、正常历史、语音和工具执行不在本轮范围。临时模式只约束客户端持久化，不承诺上游服务不保留请求。

## 自动验证

| 实际执行命令 | 结果与覆盖 |
|---|---|
| `cargo test --locked --lib --bin desktop-assistant` | 16 个 lib 测试、1 个 runtime 测试通过；核心终态、晚到隔离、上下文、设置校验、SSE、生命周期 |
| `cargo test --locked --test providers --test codex_smoke` | 6 个 HTTP 集成测试通过；Codex 隔离测试通过 |
| `cargo test --locked --test codex_smoke -- --live` | 使用本人现有登录，收到合成问题的 P1_OK 回答 |
| `cargo test --locked --test native_smoke` | 15 项通过；真实 GPUI/AppKit 窗口、模拟流、附件和独立设置页 |
| `cargo clippy --locked --all-targets --test native_smoke --test codex_smoke -- -D warnings` | 通过；修正测试 imports 后无警告 |
| `cargo fmt --check` | 通过 |
| `bash scripts/package.sh debug` | 构建、plist 与 ad-hoc 签名校验通过；该包已完成下述真实交互 |
| `bash scripts/package.sh release` | 5 分 43 秒完成；plist 与签名校验通过，包与 release 产物的 Mach-O UUID 均为 61FDE79A-58EE-3D01-848E-31B99567B2B4 |

Provider 测试覆盖中文分片、请求角色和上下文、401/403/429/500、提前 EOF、非法 JSON、工具调用、首段超时、取消和背压。不使用真实 key。首次沙箱执行不能绑定 loopback，获准在沙箱外执行后通过；这是测试权限限制，不是产品失败。

打包后整文件 `cmp` 不相等；ad-hoc 重签名会改变 Mach-O 签名字节。随后用 `dwarfdump --uuid` 确认同一构建，并独立复核包签名通过。

Codex 隔离测试使用真实 CLI、独立临时 CODEX_HOME 和本机 Responses 模拟上游。实际捕获的上游 `tools` 为空，测试 MCP 未启动；已验证历史角色、完成、取消。扫描仅覆盖该测试目录，未发现测试提问或回答正文。**没有扫描真实用户 CODEX_HOME，不能把隔离测试等同于真实用户目录的全面隐私验收。** 测试临时目录保留，未自动删除。

原生测试通过内部方法和合成剪贴板内容驱动独立窗口，不能替代物理热键、系统 IME 候选、真实截图来源和多屏操作。两个显式 smoke 目标不会被普通 `cargo test` 自动执行。

## 真实界面验证

以下在本机 debug `.app` 中执行，使用合成测试文本：

1. 紧凑聊天页、Codex 设置和 Provider 设置均独立显示；560×590 设置页没有聊天叠层，圆角与纯色背景正常。
2. Provider 显示 DeepSeek 地址和 deepseek-flash，API key 为掩码输入。该轮 debug 验收没有填入或读取用户 key。
3. 中文提问“记住蓝桦42”得到对应回答；下一条只问记号，返回蓝桦42，确认同会话追问生效。
4. 点击复制后粘贴到输入框，内容与回答一致；展开/收起后回答保留。
5. 等待回答时可以编辑草稿并进入设置，接入保存按钮禁用；返回后草稿和任务保留。
6. 等待首段时停止，状态变为已停止，草稿保留。已有草稿时重试提示先处理草稿；清空后重试启动新请求。
7. 真实长回答观察到增量增长；流中停止后保留部分内容，长回答可滚动，输入和操作区保持可见。
8. 停止后的进程检查确认该应用的 Codex 子进程已退出；其他 Codex 会话未触碰。

桌面工具的 `typeText` 曾只输入中文测试串中的数字和标点。改用粘贴并在发送前核对输入后，中文问答正常。这一工具输入现象不记为应用中文丢字，也不替代真实 IME 验收。

最终 release `.app` 已重新启动，真实 Codex 请求得到 RELEASE_OK。紧凑、回答和 Provider 设置页截图正常。旧 debug 测试进程通过 SIGTERM 结束，不把这一过程记为菜单退出验收。之后由用户本人在 release 设置页填写并保存 DeepSeek key，再继续下述真实联调。

## DeepSeek release 真实联调（2026-11-30）

用户直接在应用设置中填写并保存 key。验收没有读取 key 原文，没有将凭据写入脚本、命令或聊天。

| 检查 | 实际结果 |
|---|---|
| 配置保存 | 设置页显示保存成功，key 输入框已清空；当前目标为 api.deepseek.com / deepseek-flash |
| 中文问答与追问 | 第一次回答“已记住青杉73”，只问上一条记号时回答“青杉73” |
| 复制及展开/收起 | 复制后粘贴内容一致，回答收起后可重新展开 |
| 首段前停止及重试 | 等待阶段停止后显示已停止；点击重试重新发送并完成 |
| 流式代码块与停止 | 连续整数代码块观察到正文增长和“正在回答”；点击停止后保留部分正文与已编辑草稿 |
| 请求期间设置页 | 设置不与聊天叠加；保存接入设置禁用，返回后请求仍在进行 |
| 真实输出上限 | 120 个术语的长回答触发“回答达到模型输出上限，已保留部分内容”；输入与新问题仍可用，没有无限重试 |
| Keychain 重启读取 | SIGTERM 结束测试进程后重启 release 包，没有重新输入 key，请求成功返回 DEEPSEEK_RESTART_OK |
| 临时会话重启行为 | 旧问答和测试草稿没有在重启后恢复 |
| 普通持久化 | 应用目录只有 instance.lock 和 settings.json；JSON 只有六个预期非敏感字段，目标地址与模型正确 |

停止只承诺客户端停止接收和显示，不据此推断 DeepSeek 立即停止生成或计费。SIGTERM 重启用于验证凭据独立于进程内存，不替代菜单栏正常退出及退出清理验收。

尝试 Esc/Alt+Space 时，桌面工具仍能返回窗口树，未取得可靠的隐藏与跨应用焦点证据。因此未将该尝试记为完整热键/焦点通过。

## 重试重复提问修复（2026-11-30）

用户截图指出：停止首个请求后点击重试，界面连续展示两条相同提问。根因是 UI 重试复用普通发送，新增请求后仍逐条显示每个 Run 的输入。此前的重试验收遗漏了展示数量。

现在通过 `Run.retry_of` 关联上一个停止/失败请求。原提问只显示一次，后续尝试显示“重新回答”；已停止或失败的状态和部分正文保留。普通发送相同文字不自动合并，后台继续生成独立请求 ID 并拒绝旧事件。

- 新增 `Panel::retry` 原生回归在修复前失败：15 通过、1 失败，重试被识别为独立提问。修复后 16 项通过，覆盖连续重试、部分回答、草稿保护和晚到事件。
- `cargo test --locked --lib --bin desktop-assistant`：17 个 lib 测试和 1 个 runtime 测试通过；包含失败/停止重试、新请求 ID、普通相同文本不合并。
- `cargo clippy --locked --all-targets --test native_smoke --test codex_smoke -- -D warnings`、`cargo fmt --check` 通过。
- `bash scripts/package.sh release`：48.86 秒完成，plist 与签名校验通过。新版真实 DeepSeek 发送→停止→重试截图确认只有一条提问，停止与重新回答标记可见，随后回答正常完成。包与 release 产物的 Mach-O UUID 均为 016CDE08-5A81-3FEE-80F9-B0D911F4466E。
- 本次只修改核心请求关联与 UI 提交/渲染，不改变网络协议或凭据设置；未重复执行全套远端错误矩阵。

## 后续复测与待验项

### DeepSeek 和 Keychain 复测步骤

1. 返回会话并点击“新问题”，再打开设置、选择 Provider。
2. 使用基础地址 `https://api.deepseek.com` 和模型 `deepseek-flash`。用户本人直接填入 API key 并保存，不在聊天中发送 key。如果出现系统钥匙串提示，由用户处理。
3. 确认保存成功，返回会话，发送简短合成问题；验证中文增量、完成、复制和追问。
4. 对较长问题在等待首段和流中分别停止，再发送新问题；确认无晚到污染。
5. 从菜单栏退出并重启 `.app`，不再填写 key，再次请求成功才记为凭据恢复通过。
6. 检查应用普通设置和错误提示没有 key；拒绝系统钥匙串访问时应显示可恢复错误。不要在诊断输出中打印 key。

### 其他待验项

- 菜单栏退出全链路和请求期间退出后的子进程回收；当前已验证停止回收，不能替代退出验收。
- 超长 URL、完整键盘流程、长模型名称布局和钥匙串访问拒绝分支尚未实机验证。长代码块的基础展示与停止已验证。
- 保留 P0 待验项：全局热键循环、跨应用焦点、组合 Esc、候选位置、真实系统截图、全屏/Spaces/独立双屏/缩放/拔插、休眠与性能采样。
- release 已完成真实 Codex 短问答、DeepSeek 问答/停止/重试/凭据恢复和设置布局验证；完整 P0 桌面矩阵仍未覆盖。

## 底部输入与 Gemini 增量验收（2026-11-30）

- 代码范围：`src/ui.rs`（底部布局、模型菜单、预设与保存入口）、`src/settings.rs`（官方预设和模型选项）、`tests/providers.rs`（实际 HTTP 路径与鉴权断言）、`src/smoke.rs`（预设隔离、忙碌限制、长草稿尺寸）。没有新增依赖或设置字段，协议适配器保持复用。
- 回答区域独立滚动；输入固定三行并内部滚动；模型选择、新问题、发送／停止位于底部。长草稿初版的自动增高与固定外框冲突已通过实际截图定位并修正，最终包可滚动看到第 8–10 行且不遮挡按钮。
- 常用模型菜单按当前端点提供选项；保留自定义入口。选择后模型字段保存到原设置文件；已有 key 不读、不写，未保存的服务地址不被顺带提交。Codex 只提供默认值与已配置型号。菜单列表不代表该账户全部可用模型。
- 设置页提供 DeepSeek / Gemini 预设；点击只填表，保存后生效。跨服务保存遇到旧会话时被明确拒绝，已实际验证。切换预设清空未保存 key 的行为由原生测试使用合成凭据覆盖。
- 自动验证：18 个 lib、1 个 runtime、7 个 HTTP 集成测试通过；18 个原生窗口测试通过。HTTP 测试因沙箱端口权限失败一次，获得权限后原样重跑通过。Clippy、fmt、独立 smoke rustfmt 通过。
- 最终 release 构建耗时 20.41 秒，plist 与 ad-hoc 签名验证通过；UUID 为 `A906DF57-9526-3489-94BC-C2048266E32F`。最终包已真实运行。
- DeepSeek 中文问答、长回答滚动、模型切换时草稿保留与设置字段同步均通过。菜单 Esc 只关闭菜单，生成时模型按钮禁用；设置页与会话保持隔离。
- 用户自行保存 Gemini key 后，`gemini-3.5-flash-lite` 返回中文索引解释；追问只返回 `G42`。80 条索引建议请求观察到流式正文；按停止后保留部分正文，状态变为已停止，按钮恢复可用。
- 切换到 `gemini-4-hydrogen` 后真实追问同样返回 `G42`。最终恢复 `gemini-3.5-flash-lite` 并新建空会话。没有读取或显示 key 原文。
- 本轮未验证 Gemini key 的跨进程重启读取、账户计费层级和剩余额度。沿用之前列出的 P0 系统矩阵和菜单退出待验项；不把本轮增量通过当成整个 P0/P1 通过。

## 资料与适用边界

- [Codex App Server 认证](https://learn.chatgpt.com/docs/app-server#auth-endpoints)：当前方案用于本人本机。商业或托管服务需要重新评估认证方式。
- [DeepSeek 模型与价格](https://api-docs.deepseek.com/quick_start/pricing/)：本轮核对基础地址和模型名称，并完成上述真实请求。
- [DeepSeek 思考模式](https://api-docs.deepseek.com/guides/thinking_mode/)：本轮普通多轮问答不启用工具，只显示最终 content。
- [Gemini 官方 OpenAI 兼容接口](https://aistudio.google.com/docs/openai)：使用其基础地址和 Bearer 鉴权，真实文字请求已通过。
- [Gemini 价格](https://aistudio.google.com/docs/pricing)：2026-11-30 核对两种预设的免费层；实际账户层级和剩余额度没有查询。

依赖锁定和版本拒绝用于限制当前已验证范围。Codex CLI 升级后，必须重跑工具隔离和临时内容检查，再更新允许版本。
