//! OpenAI-compatible Chat Completions over SSE; network chunks are not events.

use async_channel::Sender;
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use super::{Limits, MAX_OUTPUT_BYTES, Request, emit};
use crate::core::StreamEvent;

const MAX_EVENT_BYTES: usize = 1024 * 1024;

/// Consume one streaming response; cancellation drops the pending HTTP operation.
pub(super) async fn run(
    request: &Request,
    sender: &Sender<StreamEvent>,
    cancel: &CancellationToken,
    limits: Limits,
) -> Result<(), String> {
    tokio::select! {
        _ = cancel.cancelled() => Ok(()),
        result = stream(request, sender, cancel, limits) => result,
    }
}

/// Parse and deliver a response without exposing raw server errors or request secrets.
async fn stream(
    request: &Request,
    sender: &Sender<StreamEvent>,
    cancel: &CancellationToken,
    limits: Limits,
) -> Result<(), String> {
    let client = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| "无法初始化模型连接。")?;
    let mut builder = client
        .post(request.settings.endpoint()?)
        .header("Accept", "text/event-stream")
        .json(&serde_json::json!({
            "model": request.settings.model.trim(),
            "messages": request.messages,
            "stream": true,
            "max_tokens": 8192,
        }));
    if let Some(key) = request.api_key.as_deref().filter(|key| !key.is_empty()) {
        builder = builder.bearer_auth(key);
    }
    let first_deadline = tokio::time::Instant::now() + limits.first;
    let mut response = tokio::time::timeout_at(first_deadline, builder.send())
        .await
        .map_err(|_| "等待模型响应超时，请重试。")?
        .map_err(|error| {
            if error.is_timeout() {
                "模型连接超时。"
            } else {
                "无法连接模型服务，请检查地址和网络。"
            }
        })?;
    match response.status().as_u16() {
        200 => {}
        401 | 403 => return Err("模型服务拒绝了凭据或访问权限，请检查 API key。".into()),
        404 => return Err("模型或 API 地址不存在，请检查基础地址和模型名称。".into()),
        429 => return Err("模型服务限流或额度不足，请稍后重试。".into()),
        500..=599 => return Err("模型服务暂时出错，请稍后重试。".into()),
        code => {
            return Err(format!(
                "模型请求被拒绝（HTTP {code}），请检查地址、模型和请求配置。"
            ));
        }
    }
    if !response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| {
            v.split(';')
                .next()
                .unwrap_or("")
                .trim()
                .eq_ignore_ascii_case("text/event-stream")
        })
    {
        return Err("模型服务未返回 SSE 流，请检查是否支持 Chat Completions 流式协议。".into());
    }
    let mut parser = Sse::default();
    let mut got_text = false;
    let mut stopped = false;
    let mut output_bytes = 0;
    loop {
        let deadline = if got_text {
            tokio::time::Instant::now() + limits.idle
        } else {
            first_deadline
        };
        let chunk = tokio::time::timeout_at(deadline, response.chunk())
            .await
            .map_err(|_| {
                if got_text {
                    "回答流等待超时，已保留收到的内容。"
                } else {
                    "等待首段回答超时，请重试。"
                }
            })?
            .map_err(|_| "回答连接中断，已保留收到的内容。")?;
        let Some(chunk) = chunk else {
            return Err("回答流提前结束，未收到完整结束标志，请重试。".into());
        };
        for data in parser.push(&chunk)? {
            if data == "[DONE]" {
                return if stopped && got_text {
                    Ok(())
                } else {
                    Err("回答缺少正常结束状态，请重试。".into())
                };
            }
            let value: Value =
                serde_json::from_str(&data).map_err(|_| "模型返回了无法解析的流式数据。")?;
            if value.get("error").is_some() {
                return Err("模型在生成过程中返回错误，请检查模型与额度后重试。".into());
            }
            let choices = value
                .get("choices")
                .and_then(Value::as_array)
                .ok_or("模型返回的流式格式不受支持。")?;
            for choice in choices {
                if choice.get("index").and_then(Value::as_u64) != Some(0) {
                    continue;
                }
                let delta = &choice["delta"];
                if delta.get("tool_calls").is_some() || delta.get("function_call").is_some() {
                    return Err("P1 仅支持文字回答，模型返回了工具调用。".into());
                }
                if let Some(text) = delta
                    .get("content")
                    .and_then(Value::as_str)
                    .filter(|t| !t.is_empty())
                {
                    if stopped {
                        return Err("模型在结束状态后继续返回正文，协议异常。".into());
                    }
                    output_bytes += text.len();
                    if output_bytes > MAX_OUTPUT_BYTES {
                        return Err("回答超过大小限制，已停止接收。".into());
                    }
                    emit(request.key, text.into(), sender, cancel).await?;
                    got_text = true;
                }
                if let Some(reason) = choice.get("finish_reason").and_then(Value::as_str) {
                    match reason {
                        "stop" => stopped = true,
                        "length" => return Err("回答达到模型输出上限，已保留部分内容。".into()),
                        "content_filter" => {
                            return Err("模型服务停止了这次回答，请调整问题。".into());
                        }
                        _ => return Err("模型未以正常文字回答结束，请检查模型配置。".into()),
                    }
                }
            }
        }
    }
}

#[derive(Default)]
struct Sse {
    line: Vec<u8>,
    data: Vec<String>,
    event_bytes: usize,
    after_cr: bool,
}

impl Sse {
    /// Split lines at protocol boundaries, including CRLF and UTF-8 split across chunks.
    fn push(&mut self, bytes: &[u8]) -> Result<Vec<String>, String> {
        let mut events = Vec::new();
        for &byte in bytes {
            if self.after_cr && byte == b'\n' {
                self.after_cr = false;
                continue;
            }
            self.after_cr = byte == b'\r';
            if matches!(byte, b'\r' | b'\n') {
                let line =
                    std::str::from_utf8(&self.line).map_err(|_| "模型流包含无效 UTF-8 文本。")?;
                if line.is_empty() {
                    if !self.data.is_empty() {
                        events.push(self.data.join("\n"));
                        self.data.clear();
                    }
                    self.event_bytes = 0;
                } else if let Some(data) = line.strip_prefix("data:") {
                    self.data
                        .push(data.strip_prefix(' ').unwrap_or(data).to_owned());
                } else if line == "data" {
                    self.data.push(String::new());
                }
                self.line.clear();
            } else {
                self.event_bytes += 1;
                if self.event_bytes > MAX_EVENT_BYTES {
                    return Err("单个流式事件超过大小限制。".into());
                }
                self.line.push(byte);
            }
        }
        Ok(events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sse_handles_every_byte_boundary_and_multiline_data() {
        let text = ": heartbeat\r\ndata: 你好\r\ndata: 世界\r\n\r\ndata: [DONE]\n\n";
        for boundary in 0..=text.len() {
            let mut parser = Sse::default();
            let mut events = parser.push(&text.as_bytes()[..boundary]).unwrap();
            events.extend(parser.push(&text.as_bytes()[boundary..]).unwrap());
            assert_eq!(events, ["你好\n世界", "[DONE]"]);
        }
    }

    #[test]
    fn invalid_utf8_and_oversized_unterminated_events_fail() {
        assert!(Sse::default().push(b"data: \xff\n\n").is_err());
        assert!(
            Sse::default()
                .push(&vec![b'x'; MAX_EVENT_BYTES + 1])
                .is_err()
        );
    }
}
