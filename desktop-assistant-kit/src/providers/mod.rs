//! P1 transport adapters. Only normalized text events cross into the UI/core.

mod chat;
mod codex;

use std::time::Duration;

use async_channel::Sender;
use serde::Serialize;
use tokio_util::sync::CancellationToken;

use crate::{
    core::{ContentBlock, RunKey, RunStatus, SessionState, StreamEvent, StreamEventKind},
    settings::{ConnectionKind, Settings},
};

pub const MAX_INPUT_BYTES: usize = 128 * 1024;
pub const MAX_OUTPUT_BYTES: usize = 1024 * 1024;

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Assistant,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct Message {
    pub role: Role,
    pub content: String,
}

pub struct Request {
    pub key: RunKey,
    pub settings: Settings,
    pub messages: Vec<Message>,
    pub api_key: Option<String>,
}

#[derive(Clone, Copy)]
pub struct Limits {
    pub first: Duration,
    pub idle: Duration,
    pub total: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            first: Duration::from_secs(120),
            idle: Duration::from_secs(60),
            total: Duration::from_secs(300),
        }
    }
}

/// Snapshot completed conversation turns and the current prompt; omit failed/partial turns.
pub fn messages(session: &SessionState, input: &[ContentBlock]) -> Result<Vec<Message>, String> {
    let text = |blocks: &[ContentBlock]| -> Result<String, String> {
        if blocks
            .iter()
            .any(|block| matches!(block, ContentBlock::Image(_)))
        {
            return Err(
                "P1 暂仅支持文字问答。图片已保留，请移除附件后发送；图片请求将在 P2 接入。".into(),
            );
        }
        Ok(blocks
            .iter()
            .filter_map(|block| match block {
                ContentBlock::Text(text) => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n"))
    };
    let mut result = Vec::new();
    for run in session
        .runs()
        .iter()
        .filter(|run| run.status == RunStatus::Completed)
    {
        result.push(Message {
            role: Role::User,
            content: text(&run.input)?,
        });
        result.push(Message {
            role: Role::Assistant,
            content: run.answer.clone(),
        });
    }
    let prompt = text(input)?;
    if prompt.trim().is_empty() {
        return Err("请输入问题。".into());
    }
    result.push(Message {
        role: Role::User,
        content: prompt,
    });
    if result.iter().map(|m| m.content.len()).sum::<usize>() > MAX_INPUT_BYTES {
        return Err("当前会话内容过长，请新建会话后发送。".into());
    }
    Ok(result)
}

/// Execute exactly one request, with bounded lifetime and no automatic resubmission.
pub async fn run(
    request: Request,
    sender: Sender<StreamEvent>,
    cancel: CancellationToken,
    limits: Limits,
) {
    if cancel.is_cancelled() {
        return;
    }
    let key = request.key;
    let result = tokio::time::timeout(limits.total, async {
        request.settings.validate()?;
        match request.settings.connection {
            ConnectionKind::Provider => chat::run(&request, &sender, &cancel, limits).await,
            ConnectionKind::Codex => codex::run(&request, &sender, &cancel, limits).await,
        }
    })
    .await
    .unwrap_or_else(|_| Err("请求超过总时限，请重试或缩短问题。".into()));
    if !cancel.is_cancelled() {
        let kind = match result {
            Ok(()) => StreamEventKind::Completed,
            Err(error) => StreamEventKind::Failed(error),
        };
        tokio::select! {
            _ = cancel.cancelled() => {}
            _ = sender.send(StreamEvent { key, kind }) => {}
        }
    }
}

/// Apply backpressure without preventing cancellation while the UI is slow.
async fn emit(
    key: RunKey,
    text: String,
    sender: &Sender<StreamEvent>,
    cancel: &CancellationToken,
) -> Result<(), String> {
    tokio::select! {
        _ = cancel.cancelled() => Err("请求已停止。".into()),
        result = sender.send(StreamEvent { key, kind: StreamEventKind::Delta(text) }) => {
            result.map_err(|_| "会话已关闭。".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn context_excludes_cancelled_turns_and_rejects_images_before_sending() {
        let mut state = SessionState::new();
        let key = state
            .start(vec![ContentBlock::Text("first".into())])
            .unwrap();
        state.apply(StreamEvent {
            key,
            kind: StreamEventKind::Delta("answer".into()),
        });
        state.apply(StreamEvent {
            key,
            kind: StreamEventKind::Completed,
        });
        state.start(vec![ContentBlock::Text("cancelled".into())]);
        state.cancel();
        let result = messages(&state, &[ContentBlock::Text("followup".into())]).unwrap();
        assert_eq!(
            result
                .iter()
                .map(|m| m.content.as_str())
                .collect::<Vec<_>>(),
            ["first", "answer", "followup"]
        );
        assert!(messages(&state, &[ContentBlock::Image(1)]).is_err());
    }
}
