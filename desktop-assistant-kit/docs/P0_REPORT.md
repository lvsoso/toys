# P0 实施与验证报告

执行日期：2026-11-29；记录更新：2026-11-30。当前结论：**复审修复已实施，部分真实交互已验证，完整 P0 验收尚未通过**。

本报告以实际运行结果为准。原规划中的 NOT RUN 表格不是通过记录；自动状态测试不能替代真实输入法、系统焦点、全屏和多屏操作。

## 环境与依赖

| 项目 | 实际结果 |
| --- | --- |
| 机器 | MacBookPro16,1，Intel Core i9 2.4 GHz / 8 核，64 GB |
| 系统 | macOS 15.3，build 24D60，x86_64 |
| 图形 | Intel UHD 630 / AMD Radeon Pro 5500M，Metal 3 |
| 显示器 | 内屏 3072×1920 与 TJ3401 3440×1440；当前为镜像，外屏主显示器 |
| 输入法 | 系统简体拼音；本轮实际按 n/i/Space 得到“你”，组合 Enter 确认字母且未发送，随后 Enter 才发送 |
| Rust | rustc 1.99.1 (58cf8f9c3 2026-10-13)，stable-x86_64-apple-darwin |
| Cargo | 1.99.1 (5f94df478 2026-08-27) |
| SDK | Command Line Tools；`/Library/Developer/CommandLineTools`；macOS SDK 15.2；Apple clang 16.0.0 |
| Xcode / Metal 编译器 | 未安装完整 Xcode；`xcrun -f metal` 失败。Kit 平台启用了 runtime_shaders，debug 构建成功，无需伪造 Metal 编译工具 |
| 最低系统 | 应用声明 macOS 15.0；仅 15.3 实际启动过，不宣称已测 15.0 |
| 输入控制权限 | 首轮 System Events 不可用；本轮原生桌面工具已可读取界面、点击、输入。不能据此推断所有调用方的系统权限已改变 |
| 截图权限 | 首轮预检为 false；本轮桌面工具可获取应用窗口截图，已用于检查圆角、尺寸和预览。不修改系统权限 |

锁定组合为 GPUI Kit / Component / Base / Assets **0.11.0**，唯一 GPUI 实现 **gpui-pre 0.3.14**（发布描述对应 Zed f126950）。`cargo tree -i gpui-pre` 已检查，没有并存 gpui-fast 或独立 gpui 版本。上述组件 Apache-2.0；global-hotkey 0.10.0 为 MIT OR Apache-2.0，tray-icon 0.27.0 为 MIT OR Apache-2.0。完整解析结果保存在 Cargo.lock；未创建 git commit，当前项目本身是父仓库中的未跟踪目录。

## 已实现

| 任务 | 对应实现 | 验证边界 |
| --- | --- | --- |
| P0-01 | Cargo.toml、Cargo.lock、.cargo/config.toml；Kit 资产嵌入可执行文件 | debug/release 构建和签名通过；修复后 release 应用包已启动并完成预览与独立设置页截图复验 |
| P0-02 | src/platform：主线程 Carbon 热键、菜单栏、AppKit 窗口；src/ui.rs：同面板显隐；src/main.rs：单实例文件锁 | 真正跨应用连续呼出、焦点恢复、全屏/Spaces/异缩放双屏仍待人工 |
| P0-03 | Kit TextareaState，Enter 提交，Shift+Enter 换行；组件动作 capture 组合态保护，Esc 弹层优先 | 依赖 macOS 后端先将组合键交给输入法；真实拼音选词及组合 Enter 已执行；候选窗位置和组合 Esc 全链路尚未完整验收 |
| P0-04 | 主动 on_paste；后台内存解码、BGRA 缩略图、移除/预览；4 张/20 MiB/2400 万像素上限 | 合成解码和 Preview 复制图片粘贴通过；Finder 路径明确拒绝；系统截图来源仍待验证 |
| P0-05 | src/core.rs：会话/请求 ID 和不可逆终态；src/runtime.rs：GPUI 后台执行器 + 32 项有界通道 | 取消、旧事件、多轮、重复提交测试通过；原生窗口慢流冒烟通过；实际界面中编辑草稿和 Cmd+. 停止已执行 |
| P0-06 | assets/Info.plist、scripts/package.sh、dist/Desktop Assistant P0.app | debug/release 包 ad-hoc 签名验证通过；LaunchServices 启动已执行；Finder 双击已执行；菜单退出仍待完整验收 |

P0 只使用模拟回答，无真实模型、网络协议、语音、工具或历史持久化。临时文本和图片只在进程内存；落盘仅有单实例锁和可选热键设置，位于 `~/Library/Application Support/local.desktop-assistant.p0/`。日志只记录显示回调计时与非内容错误，不写草稿或图片。

## 运行与复现

在项目目录执行：

```sh
cargo build --locked
cargo run --locked
cargo test --locked --lib
# 需要真实 macOS GUI 会话；会显示测试窗口，不保存设置或剪贴板内容。
cargo test --locked --test native_smoke
cargo clippy --locked --all-targets --test native_smoke -- -D warnings
cargo fmt --all -- --check
rustfmt --edition 2024 --check src/smoke.rs
bash scripts/package.sh debug
bash scripts/package.sh release
open "dist/Desktop Assistant P0.app"
```

默认候选热键为 Option+Space（设置中写作 `Alt+Space`）；冲突时不会覆盖其它应用，菜单栏“助手 → 快捷键设置”仍可用。Enter 发送，Shift+Enter 换行，Esc 收起，Cmd+N 新问题，Cmd+. 停止。新问题明确取消旧任务；隐藏保留当前任务。

本地包身份：`local.desktop-assistant.p0`；可执行文件 `Contents/MacOS/desktop-assistant`；LSUIElement=true。资源来自 Kit 编译期资产，不依赖当前工作目录。仅本机 ad-hoc 签名，未做 Developer ID、公证或公开分发。

## 本轮审查发现与修复

| 优先级 | 触发条件与影响 | 根因与修复 | 验证 |
| --- | --- | --- | --- |
| 必须修复 | 打开设置或发送后，外框增高但内容停留在旧高度，下方空白 | AppKit 在 GPUI 当前更新中同步回调，无法重新进入窗口更新。原生设置尺寸后显式调用 `bounds_changed`，呼出时也同步 | 新增原生断言先得到 245≠410，修复后通过；实际设置态 410 点、回答态 590 点均完整绘制 |
| 必须修复 | 面板四角有异色与透明边角残留 | Kit 根背景、自绘 22 点圆角与系统外框不一致。最终保留系统原生圆角，将根节点与内容区统一为 #101315，去掉第二套圆角和边线 | 最终实际紧凑态/设置态截图及中文选词复验通过；没有使用背景图片 |
| 必须修复 | 预览图片时，设置和回答文字盖到图片上，底层按钮仍存在 | 原预览是插入在回答之前的绝对定位子元素。改为预览与聊天内容互斥渲染，关闭后恢复原状态 | 原生回归通过；实际预览 AX 树仅剩关闭按钮，图片不再叠字，关闭后恢复设置和会话 |
| 必须修复 | 打开设置后，快捷键表单混入附件和回答中 | 根据用户截图反馈改为独立设置页，设置与聊天互斥渲染；返回不清空会话 | 新增原生焦点/草稿/回答保留回归；实际页面和返回草稿截图复验通过 |
| 必须修复 | 原生测试无法编译，随后热键测试在创建第二个 manager 时失败 | 入口误写成 `ui::run`；同一进程重复安装 Carbon handler 不被支持。改为 `ui::smoke::run`，测试复用现有 manager 预占另一热键 | 显式运行原生目标，验证原绑定保留、新绑定替换和旧绑定释放 |

用户桌面截图补充暴露了应用内截图未完整覆盖的系统外框。曾测试移除原生窗口边框，但普通拼音按键无正常输入，因此已撤回；最终保留原生窗口样式，真实 n/i/Space 再次得到“你”。不能用合成 marked text 测试代替此检查。

上述修复仅覆盖 P0，没有引入真实模型或独立预览窗口。预览期间只显示图片与关闭入口；草稿、设置和回答仍保留在内存中。

## 实际执行结果

- `cargo test --locked --lib`：10 项通过，覆盖会话/请求身份、终态、重复提交、多轮、Unicode 空白、图片校验与色彩通道。
- `cargo test --locked --test native_smoke`：15 项原生检查全部通过，包含尺寸同步、预览优先关闭、独立设置页返回与焦点恢复。此目标是 `test=false` 的显式 GUI 测试，普通 `cargo test` 不会自动执行。
- `cargo clippy --locked --all-targets --test native_smoke -- -D warnings`：通过。没有用 allow、跳过断言或屏蔽错误来通过检查。
- `cargo fmt --all -- --check` 和独立 include 文件 `rustfmt --edition 2024 --check src/smoke.rs`：通过。
- `bash scripts/package.sh release`：首次完整 release 构建 5 分 34 秒，plist 与 ad-hoc 签名校验通过。这个时间是构建耗时，不是启动性能。
- 本轮从 Finder 双击 release `.app` 启动；最终修改后又重新启动实际包，检查了紧凑、独立设置、回答与图片预览状态。实际按键确认：拼音选词、组合 Enter 不误发、Shift+Enter 换行、文本粘贴/撤销、流中编辑和 Cmd+. 停止。
- 从 Preview 打开项目 `assets/reference.png`，全选复制后粘贴，出现 392×204 图片缩略图。Finder 复制同一文件时，明确提示不读取文件路径。
- 尝试通过桌面工具发送系统截图快捷键后，剪贴板仍是原文字，未得到截图样本；该项不能记为 PASS。也不能据此认定应用无法接受系统截图。
- 桌面工具可能主动激活目标应用，不能用它观察到的窗口重新出现证明全局热键送达或 Esc 后系统焦点归还。

## SP 验证矩阵与 AC 映射

| 场景 | 对应 AC | 状态与证据/缺口 |
| --- | --- | --- |
| SP-01 锁定构建启动 | P0-01 | PASS（本机）：debug/release 构建、签名、实际应用启动和基本视觉检查；干净检出与 macOS 15.0 尚未测试 |
| SP-02 三种前台应用各 10 次 | AC-01 | NOT RUN：未完成浏览器/终端/IDE 的真实全局按键循环 |
| SP-03 热键冲突及换键 | AC-14 | 部分 PASS：真实系统注册冲突、旧键保留及替换释放通过；实体按键触发和设置跨重启未验 |
| SP-04 输入与焦点归还 | AC-01/02 | 部分 PASS：原生窗口焦点与草稿恢复通过；跨应用真实焦点归还未完整验收 |
| SP-05 中文候选 Enter/Esc | AC-03/04 | 部分 PASS：系统拼音选词与组合 Enter 不误发；组合 Esc/候选窗定位未完整验收 |
| SP-06 混排、选区、撤销 | AC-03/04 | 部分 PASS：中英文/emoji 粘贴、Shift+Enter、Cmd+Z 已执行；长草稿选区与候选位置待补 |
| SP-07 系统截图粘贴 | AC-07 | NOT RUN：未获得真实系统截图来源样本 |
| SP-08 Finder/其他应用复制 | AC-07 | PASS（限定来源）：Preview 图片像素成功；Finder 图片文件路径明确拒绝。浏览器复制图片未验 |
| SP-09 大图、损坏、删除 | AC-08 | 部分 PASS：损坏/20 MiB 拒绝、正常解码与删除后迟到回调通过；真实大图压力未验 |
| SP-10 草稿附件恢复 | AC-02 | 部分 PASS：原生草稿恢复与附件状态测试通过；真实热键循环待补 |
| SP-11 另一个 Space | AC-05 | NOT RUN：未执行工作空间切换 |
| SP-12 全屏浏览器/IDE | AC-05 | NOT RUN：属性设置不等于实际通过 |
| SP-13 双屏/缩放/拔屏 | AC-06 | BLOCKED：首轮记录为镜像显示，本轮未改变显示设置或物理插拔 |
| SP-14 Stage Manager | AC-05 | NOT RUN：未改变用户工作环境 |
| SP-15 睡眠/锁屏恢复 | AC-01/05 | NOT RUN：未中断用户当前桌面会话 |
| SP-16 慢流同时交互 | AC-08 | 部分 PASS：原生窗口模拟流、隐藏继续、取消隔离通过；实际编辑/停止通过，大图压力待补 |
| SP-17 菜单栏、设置、退出 | P0-02/06 | 部分 PASS：设置打开/关闭已验证；菜单栏点击、正常退出与热键注销尚需端到端验证 |
| SP-18 Finder 启动并关闭终端 | P0-06 | PASS（启动路径）：从 Finder 双击实际 release bundle 成功，进程不依赖开发终端；未做正式分发验证 |
| SP-19 性能 | AC-29 后续 | NOT RUN：未进行 100 次采样、空闲 5 分钟或冷启动计时 |

## 测量边界与已知限制

- `show_next_frame_us` 仅是显示调用到 GPUI 下一帧回调的近似时间，不是系统呈现完成或真实键盘可输入延迟；不能拿它判定 p95≤200ms。
- AppKit 对象在主线程创建、使用与释放；桥接持有 NSWindow 的 retained 引用，不替换 GPUI 管理的窗口类型或 delegate。
- 坐标全部在 AppKit 逻辑点内计算，鼠标所在屏幕上方居中，使用 visibleFrame 避开菜单栏/Dock；屏幕变化时下次呼出重算。显示器行为仍未实测。
- 图片解码在 GPUI 后台执行器，模拟流同样使用显式后台执行器；当前没有 reqwest/Tokio，不隐含任何 Tokio 上下文。P1 真实网络需另行明确运行时。
- Image、ExternalPaths、String 分流；P0 支持 PNG/JPEG/GIF 首帧/WebP/TIFF 解码，尚未逐一验证外部应用的剪贴板格式。
- 保存热键设置是小型同步文件写入，P0 不包含通用设置数据库。
- 重复运行的第二实例不会创建第二面板；无包身份的 cargo run 实例不能承诺被系统 bundle 激活接口重新显示，可通过原有热键/菜单栏打开。

## 剩余门槛与下一步

1. 已完成最终 release 包与预览/设置 GUI 复验。
2. 在真实桌面补齐全局热键循环、Esc 焦点归还、组合 Esc、系统截图粘贴、菜单退出与 Finder 启动。
3. 全屏、Spaces、独立双屏、混合缩放与拔屏仍需真实环境操作。Stage Manager、睡眠和锁屏测试需要安排不影响用户工作的时间。
4. AC-01/02/03/04/07/08 仍有未验证部分，**不进入 P1，不宣称 P0 完成**。本轮未改权限、系统设置，也未提交或推送代码。
