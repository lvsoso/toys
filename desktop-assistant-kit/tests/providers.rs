//! Local HTTP fixtures exercise the production adapter; no model account is used.

use std::time::Duration;

use desktop_assistant::{
    core::{RunKey, StreamEventKind},
    providers::{self, Limits, Message, Request, Role},
    settings::{ConnectionKind, Settings},
};
use serde_json::Value;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
    sync::oneshot,
};
use tokio_util::sync::CancellationToken;

/// Accept one actual HTTP request and return a controlled, possibly interrupted SSE response.
async fn server(
    prefix: &str,
    status: u16,
    chunks: Vec<Vec<u8>>,
    delay: Duration,
) -> (String, oneshot::Receiver<Value>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}{prefix}", listener.local_addr().unwrap());
    let expected_path = format!("POST {prefix}/chat/completions HTTP/1.1\r\n");
    let (sender, received) = oneshot::channel();
    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        reader.read_line(&mut line).await.unwrap();
        assert_eq!(line, expected_path);
        let mut authorization = None;
        let mut length = 0;
        loop {
            line.clear();
            reader.read_line(&mut line).await.unwrap();
            if line == "\r\n" {
                break;
            }
            if let Some(value) = line.to_lowercase().strip_prefix("authorization:") {
                authorization = Some(value.trim().to_owned());
            }
            if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
                length = value.trim().parse::<usize>().unwrap();
            }
        }
        assert_eq!(
            authorization.as_deref(),
            Some("bearer synthetic-test-secret")
        );
        let mut body = vec![0; length];
        reader.read_exact(&mut body).await.unwrap();
        let _ = sender.send(serde_json::from_slice(&body).unwrap());
        let mut stream = reader.into_inner();
        let headers = format!(
            "HTTP/1.1 {status} Test\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n"
        );
        if stream.write_all(headers.as_bytes()).await.is_err() {
            return;
        }
        for chunk in chunks {
            tokio::time::sleep(delay).await;
            if stream.write_all(&chunk).await.is_err() {
                return;
            }
        }
    });
    (url, received)
}

/// Use short explicit test deadlines without modifying production defaults.
fn limits() -> Limits {
    Limits {
        first: Duration::from_millis(150),
        idle: Duration::from_millis(150),
        total: Duration::from_secs(3),
    }
}

/// Construct a test-only credential; never read a user's real keychain or settings.
fn request(url: String) -> Request {
    Request {
        key: RunKey {
            session_id: 1,
            request_id: 7,
        },
        settings: Settings {
            connection: ConnectionKind::Provider,
            base_url: url,
            model: "test-model".into(),
            ..Settings::default()
        },
        messages: vec![Message {
            role: Role::User,
            content: "合成问题".into(),
        }],
        api_key: Some("synthetic-test-secret".into()),
    }
}

/// Collect bounded events, asserting all identity tags match the submitted request.
async fn collect(request: Request, limits: Limits) -> Vec<StreamEventKind> {
    let (sender, receiver) = async_channel::bounded(32);
    tokio::spawn(providers::run(
        request,
        sender,
        CancellationToken::new(),
        limits,
    ));
    tokio::time::timeout(Duration::from_secs(4), async {
        let mut events = Vec::new();
        while let Ok(event) = receiver.recv().await {
            assert_eq!(
                event.key,
                RunKey {
                    session_id: 1,
                    request_id: 7
                }
            );
            events.push(event.kind);
        }
        events
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn streamed_chinese_reaches_ui_events_and_request_has_expected_context() {
    let body = concat!(
        "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"你好\"},\"finish_reason\":null}]}\r\n\r\n",
        "data: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
        "data: [DONE]\n\n"
    );
    let (url, received) = server(
        "/v1",
        200,
        body.as_bytes().chunks(7).map(<[u8]>::to_vec).collect(),
        Duration::ZERO,
    )
    .await;
    let events = collect(request(url), Limits::default()).await;
    assert_eq!(
        events,
        [
            StreamEventKind::Delta("你好".into()),
            StreamEventKind::Completed
        ]
    );
    let sent = received.await.unwrap();
    assert_eq!(sent["model"], "test-model");
    assert_eq!(sent["messages"][0]["content"], "合成问题");
    assert_eq!(sent["messages"][0]["role"], "user");
    assert_eq!(sent["stream"], true);
    assert!(sent.get("tools").is_none());
}

#[tokio::test]
async fn gemini_compatible_prefix_stream_and_terminal_content_are_supported() {
    // Synthetic protocol fixture; it does not claim a live Gemini request succeeded.
    let body = concat!(
        "data: {\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"你好\"},\"finish_reason\":null}]}\n\n",
        "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"，Gemini\"},\"finish_reason\":\"stop\"}]}\n\n",
        "data: {\"choices\":[],\"usage\":{\"total_tokens\":12}}\n\n",
        "data: [DONE]\n\n"
    );
    let (url, received) = server(
        "/v1beta/openai",
        200,
        body.as_bytes().chunks(13).map(<[u8]>::to_vec).collect(),
        Duration::ZERO,
    )
    .await;
    let mut request = request(url);
    request.settings.model = desktop_assistant::settings::GEMINI_MODELS[0].into();
    let events = collect(request, Limits::default()).await;
    assert_eq!(
        events,
        [
            StreamEventKind::Delta("你好".into()),
            StreamEventKind::Delta("，Gemini".into()),
            StreamEventKind::Completed
        ]
    );
    let sent = received.await.unwrap();
    assert_eq!(sent["model"], desktop_assistant::settings::GEMINI_MODELS[0]);
    assert_eq!(sent["max_tokens"], 8192);
    assert_eq!(sent["stream"], true);
}

#[tokio::test]
async fn authentication_rate_limit_and_service_errors_are_redacted() {
    for (status, expected) in [
        (401, "凭据"),
        (403, "凭据"),
        (404, "不存在"),
        (429, "限流"),
        (503, "暂时出错"),
    ] {
        let (url, _) = server(
            "/v1",
            status,
            vec![b"synthetic-test-secret Authorization: private prompt".to_vec()],
            Duration::ZERO,
        )
        .await;
        let events = collect(request(url), limits()).await;
        let [StreamEventKind::Failed(message)] = events.as_slice() else {
            panic!("expected one failure");
        };
        assert!(message.contains(expected));
        assert!(!message.contains("synthetic-test-secret"));
        assert!(!message.contains("private prompt"));
    }
}

#[tokio::test]
async fn early_eof_preserves_partial_answer_and_never_reports_completed() {
    let body = b"data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"partial\"}}]}\n\n";
    let (url, _) = server("/v1", 200, vec![body.to_vec()], Duration::ZERO).await;
    let events = collect(request(url), limits()).await;
    assert_eq!(events[0], StreamEventKind::Delta("partial".into()));
    assert!(matches!(events[1], StreamEventKind::Failed(_)));
    assert_eq!(events.len(), 2);
}

#[tokio::test]
async fn malformed_json_and_tool_calls_fail_without_execution() {
    for body in [
        "data: {broken}\n\n",
        "data: {\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[]}}]}\n\n",
    ] {
        let (url, _) = server("/v1", 200, vec![body.as_bytes().to_vec()], Duration::ZERO).await;
        assert!(matches!(
            collect(request(url), limits()).await.as_slice(),
            [StreamEventKind::Failed(_)]
        ));
    }
}

#[tokio::test]
async fn first_token_timeout_does_not_treat_heartbeats_as_an_answer() {
    let chunks = (0..15).map(|_| b": heartbeat\n\n".to_vec()).collect();
    let (url, _) = server("/v1", 200, chunks, Duration::from_millis(25)).await;
    let events = collect(request(url), limits()).await;
    assert!(
        matches!(events.as_slice(), [StreamEventKind::Failed(message)] if message.contains("首段回答超时"))
    );
}

#[tokio::test]
async fn cancellation_while_waiting_and_under_backpressure_closes_the_producer() {
    for capacity in [1, 32] {
        let body = b"data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"part\"}}]}\n\n";
        let (url, received) = server(
            "/v1",
            200,
            vec![body.to_vec(); 100],
            Duration::from_millis(2),
        )
        .await;
        let (sender, receiver) = async_channel::bounded(capacity);
        let cancel = CancellationToken::new();
        let task = tokio::spawn(providers::run(
            request(url),
            sender,
            cancel.clone(),
            Limits::default(),
        ));
        received.await.unwrap();
        tokio::time::sleep(Duration::from_millis(25)).await;
        cancel.cancel();
        tokio::time::timeout(Duration::from_millis(300), task)
            .await
            .unwrap()
            .unwrap();
        while let Ok(event) = receiver.try_recv() {
            assert!(matches!(event.kind, StreamEventKind::Delta(_)));
        }
        assert!(receiver.recv().await.is_err());
    }
}
