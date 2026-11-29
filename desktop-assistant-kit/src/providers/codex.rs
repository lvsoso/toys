//! Official Codex App Server stdio integration, scoped to local text-only use.

use std::process::Stdio;

use async_channel::Sender;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{ChildStdin, ChildStdout, Command},
};
use tokio_util::sync::CancellationToken;

use super::{Limits, MAX_OUTPUT_BYTES, Request, Role, emit};
use crate::core::StreamEvent;

// Each version must pass the real tool-catalog and retention checks before enabling it.
const SUPPORTED_VERSION: &str = "codex-cli 0.172.0";
const DISABLED_FEATURES: &[&str] = &[
    "shell_tool",
    "unified_exec",
    "apply_patch_freeform",
    "apps",
    "connectors",
    "plugins",
    "remote_plugin",
    "plugin_hooks",
    "hooks",
    "codex_hooks",
    "memories",
    "memory_tool",
    "multi_agent",
    "collab",
    "multi_agent_v2",
    "enable_fanout",
    "browser_use",
    "computer_use",
    "in_app_browser",
    "image_generation",
    "view_image",
    "code_mode",
    "code_mode_host",
    "code_mode_only",
    "js_repl",
    "shell_snapshot",
    "sqlite",
    "goals",
    "tool_search",
    "tool_suggest",
    "skill_search",
    "request_permissions_tool",
    "background_paginated_rollout_migration",
    "daemon_auto_start",
    "default_mode_request_user_input",
];
const OVERRIDES: &[&str] = &[
    "notify=[]",
    "web_search=\"disabled\"",
    "skills.include_instructions=false",
    "skills.bundled.enabled=false",
    "project_doc_max_bytes=0",
    "history.persistence=\"none\"",
    "include_environment_context=false",
    "analytics.enabled=false",
    "otel.exporter=\"none\"",
    "otel.trace_exporter=\"none\"",
    "otel.metrics_exporter=\"none\"",
    "otel.log_user_prompt=false",
    "otel.log_agent_responses=false",
    "otel.log_sse_deltas=false",
    "tools.experimental_request_user_input.enabled=false",
    "tools.update_plan.enabled=false",
];

struct Connection {
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    thread_id: Option<String>,
    turn_id: Option<String>,
}

/// Start a fresh in-memory Codex thread; the application's completed messages are canonical.
pub(super) async fn run(
    request: &Request,
    sender: &Sender<StreamEvent>,
    cancel: &CancellationToken,
    limits: Limits,
) -> Result<(), String> {
    let version = tokio::select! {
        _ = cancel.cancelled() => return Ok(()),
        result = Command::new(&request.settings.codex_path).arg("--version")
            .env("RUST_LOG", "off").stderr(Stdio::null()).kill_on_drop(true).output() => {
            result.map_err(|_| "无法启动 Codex，请检查可执行文件路径。")?
        }
    };
    if !version.status.success()
        || String::from_utf8_lossy(&version.stdout).trim() != SUPPORTED_VERSION
    {
        return Err("当前仅验证 Codex CLI 0.172.0。请使用该版本，或切换 Provider。".into());
    }
    let cwd = std::env::temp_dir();
    let mut command = Command::new(&request.settings.codex_path);
    command
        .args(["app-server", "--listen", "stdio://"])
        .current_dir(&cwd)
        .env("RUST_LOG", "off")
        .env("RUST_BACKTRACE", "0")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    for feature in DISABLED_FEATURES {
        command.args(["-c", &format!("features.{feature}=false")]);
    }
    for value in OVERRIDES {
        command.args(["-c", value]);
    }
    let mut child = command.spawn().map_err(|_| "无法启动 Codex App Server。")?;
    let mut connection = Connection {
        input: child.stdin.take().ok_or("无法打开 Codex 输入通道。")?,
        output: BufReader::new(child.stdout.take().ok_or("无法打开 Codex 输出通道。")?),
        thread_id: None,
        turn_id: None,
    };
    let result = tokio::select! {
        biased;
        _ = cancel.cancelled() => Ok(()),
        result = conversation(request, sender, cancel, limits, &mut connection) => result,
    };
    // The app owns this process. Interrupt the exact turn, then reap it on every exit path.
    if let (Some(thread), Some(turn)) = (&connection.thread_id, &connection.turn_id) {
        let _ = tokio::time::timeout(std::time::Duration::from_millis(25), write(
            &mut connection.input, json!({"id": 90, "method": "turn/interrupt", "params": {"threadId":thread,"turnId":turn}}),
        )).await;
    }
    drop(connection);
    if cancel.is_cancelled() || result.is_err() {
        let _ = child.kill().await;
        return result;
    }
    if tokio::time::timeout(std::time::Duration::from_millis(500), child.wait())
        .await
        .is_err()
    {
        let _ = child.kill().await;
    }
    result
}

/// Initialize, restrict inherited capabilities, inject prior turns, then consume one turn.
async fn conversation(
    request: &Request,
    sender: &Sender<StreamEvent>,
    cancel: &CancellationToken,
    limits: Limits,
    connection: &mut Connection,
) -> Result<(), String> {
    let Connection {
        input,
        output,
        thread_id,
        turn_id,
    } = connection;
    let first_deadline = tokio::time::Instant::now() + limits.first;
    write(input, json!({"id":1,"method":"initialize","params":{
        "clientInfo":{"name":"desktop_assistant","title":"Desktop Assistant","version":env!("CARGO_PKG_VERSION")},
        "capabilities":{"experimentalApi":true}
    }})).await?;
    reply(output, 1, first_deadline).await?;
    write(input, json!({"method":"initialized","params":{}})).await?;
    write(
        input,
        json!({"id":2,"method":"config/read","params":{"includeLayers":false}}),
    )
    .await?;
    let config = reply(output, 2, first_deadline).await?;
    for feature in DISABLED_FEATURES {
        if config["config"]["features"][feature] != false {
            return Err("当前 Codex 配置不能应用 P1 的工具限制，请改用 Provider。".into());
        }
    }
    // Empty tables merge with user settings, so disable each inherited MCP explicitly.
    let mut servers = serde_json::Map::new();
    if let Some(configured) = config["config"]["mcp_servers"].as_object() {
        for name in configured.keys() {
            servers.insert(name.clone(), json!({"enabled":false}));
        }
    }
    drop(config);
    let mut params = json!({
        "ephemeral":true,"cwd":std::env::temp_dir(),"environments":[],
        "sandbox":"read-only","approvalPolicy":"never",
        "config":{"mcp_servers":servers},
        "developerInstructions":"You are a desktop question-answering assistant. Answer the user's question directly. Only use the conversation supplied by the client. No tools are available."
    });
    if !request.settings.codex_model.trim().is_empty() {
        params["model"] = request.settings.codex_model.trim().into();
    }
    write(
        input,
        json!({"id":3,"method":"thread/start","params":params}),
    )
    .await?;
    let started = reply(output, 3, first_deadline).await?;
    if started["thread"]["ephemeral"] != true || !started["thread"]["path"].is_null() {
        return Err("Codex 未确认临时会话，已停止发送。".into());
    }
    let thread = started["thread"]["id"]
        .as_str()
        .ok_or("Codex 未返回会话 ID。")?
        .to_owned();
    *thread_id = Some(thread.clone());
    let (prompt, history) = request.messages.split_last().ok_or("问题不能为空。")?;
    if !history.is_empty() {
        let items: Vec<_> = history.iter().map(|message| {
            let (role, kind) = match message.role {
                Role::User => ("user", "input_text"),
                Role::Assistant => ("assistant", "output_text"),
            };
            json!({"type":"message","role":role,"content":[{"type":kind,"text":message.content}]})
        }).collect();
        write(input, json!({"id":4,"method":"thread/inject_items","params":{"threadId":thread,"items":items}})).await?;
        reply(output, 4, first_deadline).await?;
    }
    write(
        input,
        json!({"id":5,"method":"turn/start","params":{
            "threadId":thread,"environments":[],"input":[{"type":"text","text":prompt.content}]
        }}),
    )
    .await?;
    let mut output_bytes = 0;
    loop {
        let deadline = if output_bytes == 0 {
            first_deadline
        } else {
            tokio::time::Instant::now() + limits.idle
        };
        let event = read(output, deadline).await?;
        if event.get("error").is_some() {
            return Err("Codex 请求失败，请检查登录状态、模型、网络和额度。".into());
        }
        if event.get("id").is_some() && event.get("method").is_some() {
            return Err("Codex 请求了 P1 不支持的工具或授权，已停止本次请求。".into());
        }
        if event["id"] == 5 {
            *turn_id = event["result"]["turn"]["id"].as_str().map(str::to_owned);
            continue;
        }
        let params = &event["params"];
        if params["threadId"].as_str() != Some(&thread) {
            continue;
        }
        if event["method"] == "turn/started" {
            *turn_id = params["turn"]["id"].as_str().map(str::to_owned);
        }
        let event_turn = params["turnId"]
            .as_str()
            .or_else(|| params["turn"]["id"].as_str());
        if turn_id.as_deref().is_none() || event_turn != turn_id.as_deref() {
            continue;
        }
        match event["method"].as_str() {
            Some("item/agentMessage/delta") => {
                let text = params["delta"]
                    .as_str()
                    .ok_or("Codex 返回了无效文本增量。")?;
                output_bytes += text.len();
                if output_bytes > MAX_OUTPUT_BYTES {
                    return Err("回答超过大小限制，已停止接收。".into());
                }
                emit(request.key, text.into(), sender, cancel).await?;
            }
            Some("item/started") => {
                if !matches!(
                    params["item"]["type"].as_str(),
                    Some("userMessage" | "agentMessage" | "reasoning" | "contextCompaction")
                ) {
                    return Err("Codex 返回了 P1 不支持的工具任务，已停止本次请求。".into());
                }
            }
            Some("turn/completed") => {
                let status = params["turn"]["status"].as_str();
                *turn_id = None;
                return match status {
                    Some("completed") if output_bytes > 0 => Ok(()),
                    Some("completed") => Err("Codex 未返回文字回答，请重试。".into()),
                    Some("interrupted") => Err("Codex 已中断回答，请重试。".into()),
                    _ => Err("Codex 生成失败，请检查登录状态、模型、网络和额度后重试。".into()),
                };
            }
            _ => {}
        }
    }
}

/// Send JSON through stdin; prompts never appear in process arguments or temp files.
async fn write(input: &mut ChildStdin, value: Value) -> Result<(), String> {
    let mut bytes = serde_json::to_vec(&value).map_err(|_| "无法构建 Codex 请求。")?;
    bytes.push(b'\n');
    input
        .write_all(&bytes)
        .await
        .map_err(|_| "Codex 输入通道已关闭。".into())
}

/// Read a bounded JSONL record without assuming an OS read contains a whole event.
async fn read(
    output: &mut BufReader<ChildStdout>,
    deadline: tokio::time::Instant,
) -> Result<Value, String> {
    tokio::time::timeout_at(deadline, async {
        let mut line = Vec::new();
        loop {
            let buffer = output
                .fill_buf()
                .await
                .map_err(|_| "无法读取 Codex 输出。")?;
            if buffer.is_empty() {
                return Err("Codex 进程已退出，请检查登录状态与本机配置。".into());
            }
            let length = buffer
                .iter()
                .position(|&b| b == b'\n')
                .map_or(buffer.len(), |n| n + 1);
            if line.len() + length > 4 * 1024 * 1024 {
                return Err("Codex 单个事件超过大小限制。".into());
            }
            let complete = buffer[length - 1] == b'\n';
            line.extend_from_slice(&buffer[..length]);
            output.consume(length);
            if complete {
                return serde_json::from_slice(&line)
                    .map_err(|_| "Codex 返回了无法解析的协议数据。".into());
            }
        }
    })
    .await
    .map_err(|_| "等待 Codex 回答超时，请重试。")?
}

/// Await a matching RPC response; reject server-initiated actions in text-only mode.
async fn reply(
    output: &mut BufReader<ChildStdout>,
    id: u64,
    deadline: tokio::time::Instant,
) -> Result<Value, String> {
    loop {
        let event = read(output, deadline).await?;
        if event.get("id").is_some() && event.get("method").is_some() {
            return Err("Codex 请求了 P1 不支持的授权或工具，已停止初始化。".into());
        }
        if event["id"] == id {
            if event.get("error").is_some() {
                return Err("Codex 初始化失败，请检查登录、版本和本机配置。".into());
            }
            return event
                .get("result")
                .cloned()
                .ok_or_else(|| "Codex 协议响应缺少结果。".into());
        }
    }
}
