# lvsoso 桌面智能助手

版本：v0.1 开发中，当前 P1 · 更新日期：2026-12-01

## 项目目标

该项目面向开发者工作中的临时提问：按一次全局快捷键，出现可以立即输入的浮窗；提交文字或粘贴图片，得到流式回答；使用后收起，继续原来的工作。后续逐步增加语音输入、受限工具调用、可管理的长期记忆与任务。

客户端采用 **Rust + GPUI**。推荐复用 GPUI Kit 的输入与显示组件。首发系统为 **macOS**；当前实际验证环境是 Intel macOS 15.3。

首个正式自用版本 v0.1 包含 **文字问答 + 图片粘贴**。当前 P1 是文字问答内部版；图片可粘贴和预览，图片模型请求留在 P2。性能和工期数字仍是规划目标，不是实测结论。

## 本包的当前状态

- 已实现本机 Codex 和 Provider 两种文字接入，共用流式回答、追问、停止、重试和独立设置页。
- 本机 Codex CLI 0.172.0、DeepSeek 与 Gemini 的真实请求已验证。Gemini 中文问答、追问、流式停止和模型切换通过；DeepSeek 钥匙串保存及重启读取通过。菜单退出和部分桌面验收仍待补。
- 会话区域在上方独立滚动，输入框与模型菜单固定在底部；长草稿在输入框内滚动。模型菜单提供当前服务的常用型号，并保留自定义入口。
- 原生圆角和统一纯色背景已复验。聊天、设置、图片预览分别显示，没有背景图片。
- P0 的全局热键循环、焦点归还、系统截图和全屏/多屏等仍未完整验收。P1 也未标记为全部通过。证据见 [docs/P0_REPORT.md](docs/P0_REPORT.md)、[docs/P1_REPORT.md](docs/P1_REPORT.md) 和 [docs/PROGRESS.md](docs/PROGRESS.md)。

### 本机运行

已验证环境：Intel macOS 15.3，Rust 1.99.1，Command Line Tools + SDK 15.2。

```sh
cargo run --locked
cargo test --locked --lib --bin desktop-assistant
# 本机 HTTP 模拟服务，不使用真实 API key
cargo test --locked --test providers
# 真实 Codex CLI + 隔离配置 + 本机模拟上游
cargo test --locked --test codex_smoke
# 使用本人现有 Codex 登录，发送一条合成问题
cargo test --locked --test codex_smoke -- --live
# 显式运行原生窗口测试，需要真实 macOS GUI 会话
cargo test --locked --test native_smoke
bash scripts/package.sh debug
# release 构建（耗时较长）
bash scripts/package.sh release
open "dist/Desktop Assistant P0.app"
```

Option+Space 呼出/收起；冲突时点击菜单栏的 lvsoso 火花图标打开并更换热键。Enter 发送，Shift+Enter 换行，Esc 收起，Cmd+N 新问题，Cmd+. 停止。顶栏图钉或 Cmd+Shift+P 可固定面板。拖动窗口边角可以缩放，设置中的「记住窗口位置」默认开启。当前只有临时模式，退出后不恢复聊天。非敏感配置位于 `~/Library/Application Support/local.desktop-assistant.p0/settings.json`。本地包沿用 P0 名称，只有 ad-hoc 签名，未公证。

### 配置两种接入

- **本地 Codex**：默认接入。使用本机已登录的 Codex CLI 0.172.0；应用自动定位常见安装路径，也可填写可执行文件绝对路径。模型留空沿用 Codex 当前默认值。应用只提供文字问答，禁用工具，不提供网络转发服务。
- **Provider**：打开设置并选择 Provider，可点击 DeepSeek 或 Gemini 预设填入官方地址和推荐模型，也可手动填写。DeepSeek 为 `https://api.deepseek.com` 与 `deepseek-flash`；Gemini 为 `https://generativelanguage.googleapis.com/v1beta/openai/` 与 `gemini-3.5-flash-lite`。将 API key 直接填入掩码输入框，点击“保存”后生效。key 仅保存到 macOS Keychain；留空保留该地址已有 key。无需把 key 写入仓库或发到聊天中。

设置页的“保存”同时应用接入配置、全局快捷键和界面语言。“通用”提供跟随系统、中文和 English。旧配置跟随系统，保存后面板和菜单栏立即切换语言。自己输入的问题和已有回答保留原文。“取消”、返回和 Esc 均丢弃本次设置编辑。设置保存成功后返回会话。若当前已有问答，切换接入方式或地址前需先点击“新问题”，避免把原服务的上下文发送到其他服务。当前模型上下文包含成功完成的历史轮次；失败和停止轮次不会再次发送。

聊天底部的模型菜单只切换当前服务的模型，成功保存后用于下一次请求；生成期间不能切换。常用型号预设不代表账户权限或剩余额度。当前安装包仍采用 ad-hoc 签名，首次读取 key 或重新构建后可能出现钥匙串授权提示；固定本机签名方案尚未实施。

`native_smoke` 和 `codex_smoke` 需要显式运行，普通 `cargo test` 不会启动这两个目标。原生测试使用独立窗口和模拟回答；Codex 隔离测试使用真实 CLI。两者均不能替代 DeepSeek 真实联调或完整桌面验收。
- 当前紧凑输入、展开对话、设置和模型菜单的 Stitch v2 设计稿见 [.stitch](.stitch/designs)。聊天输入卡的回形针用于粘贴剪贴板图片，麦克风为禁用的语音入口。

## 建议阅读顺序

| 文件 | 用途 |
| --- | --- |
| [ROADMAP.md](ROADMAP.md) | 目标、阶段、工作量、各阶段交付门槛 |
| [WORK_START.md](WORK_START.md) | 可直接交给本地 Work 的首轮与续接任务说明 |
| [AGENTS.md](AGENTS.md) | 项目实施约束，防止后续任务偏离范围 |
| [docs/UX_SPEC.md](docs/UX_SPEC.md) | 浮窗、快捷键、输入法、附件、回答区的行为约定 |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | 进程模型、模块边界、数据与事件契约 |
| [docs/PLATFORM_SPIKE.md](docs/PLATFORM_SPIKE.md) | 第一阶段系统验证步骤与报告模板 |
| [docs/BACKLOG.md](docs/BACKLOG.md) | 按依赖排序的实施任务 |
| [docs/ACCEPTANCE.md](docs/ACCEPTANCE.md) | 可在目标机器执行的验收用例 |
| [docs/DECISIONS.md](docs/DECISIONS.md) | 已采用的规划决策、待核实事项与后续决策记录 |
| [docs/PROGRESS.md](docs/PROGRESS.md) | 本地实施时持续更新的进度交接点 |
| [docs/SOURCES.md](docs/SOURCES.md) | 一手资料、核对日期与适用边界 |

## 如何用于本地实施

1. 将整个 `desktop-assistant-kit` 目录解压到本地准备开发的位置，目录名可以调整。
2. 将该目录作为项目工作目录。若材料被合入已有仓库，应合并已有 `AGENTS.md` 与这些项目约束，保留原有有效指令和工作成果。
3. 将 [WORK_START.md](WORK_START.md) 中“首轮任务”一节的完整提示词交给本地 Work。
4. 首轮只实施 P0：证明全局快捷键、窗口焦点、中文输入、图片粘贴和实际 `.app` 打包可行。
5. P0 的结果记录到 `docs/P0_REPORT.md`，同时更新 `docs/PROGRESS.md`。该报告已包含本机执行结果与未验证项目。
6. 后续按 BACKLOG 中的依赖顺序实施 P1、P2，并逐项执行 ACCEPTANCE 中的验收。

后续会话可从 `docs/PROGRESS.md` 恢复工作，无需依赖本次聊天是否仍可见。材料可以离线阅读；开发依赖和模型服务由本地环境提供。

## 首版产品约定

- 一个常驻应用进程；快捷键显示或隐藏同一个面板。
- 面板出现后输入框立即获得焦点；中文候选词确认不触发提问发送。
- 收起后保留当前草稿与会话；新问题通过明确操作创建。
- 隐藏窗口、取消请求、结束会话、退出应用是不同动作。
- 首版接收用户主动提交的文字和图片。
- P1 提供本机 Codex 与 Chat Completions Provider；模型服务地址、模型名称、API key 可配置。
- 当前上下文、聊天历史与长期记忆分别管理；临时模式不得通过附件缓存或日志留下完整会话内容。
- 当前只有临时会话；显式保存历史和默认保留模式属于 P2 计划。
- 后续每项能力由实际日常场景驱动，并以验收结果决定是否继续扩展。

## 参考图

![用户提供的桌面助手界面参考](assets/reference.png)

参考图的紧凑外形用于“呼出与输入”。长回答、代码和图片应能展开查看；顶部状态位可以在首版展示就绪、请求中、接收中或失败状态。语音阶段再增加明确的录音状态。
