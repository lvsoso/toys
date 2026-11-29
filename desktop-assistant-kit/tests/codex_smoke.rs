//! Explicit Codex integration target. Default: isolated local mock; --live: user's login.

use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    path::Path,
    process::{Command, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use desktop_assistant::{
    core::{RunKey, StreamEventKind},
    providers::{self, Limits, Message, Request, Role},
    settings::Settings,
};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

const NONCE: &str = "P1_EPHEMERAL_SYNTHETIC_20261130";

/// Run the real adapter either against a local fixture or an explicitly selected live account.
fn main() {
    let args: Vec<_> = std::env::args().collect();
    if args.iter().any(|arg| arg == "--child" || arg == "--live") {
        let live = args.iter().any(|arg| arg == "--live");
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            conversation(live, false).await;
            if !live {
                conversation(false, true).await;
            }
        });
        return;
    }
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
    let home = std::env::temp_dir().join(format!(
        "desktop-assistant-codex-test-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&home).unwrap();
    let marker = home.join("mcp-started");
    let configuration = format!(
        r#"model_provider = "fixture"
model = "gpt-5.4"
model_reasoning_effort = "low"
[model_providers.fixture]
name = "fixture"
base_url = "{endpoint}"
wire_api = "responses"
requires_openai_auth = false
supports_websockets = false
[features]
enable_request_compression = false
[history]
persistence = "save-all"
[mcp_servers.must_not_start]
command = "/usr/bin/touch"
args = [{}]
"#,
        serde_json::to_string(marker.to_str().unwrap()).unwrap()
    );
    fs::write(home.join("config.toml"), configuration).unwrap();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let captured = requests.clone();
    let server = std::thread::spawn(move || {
        for number in 0..2 {
            let (stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            let mut reader = BufReader::new(stream);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert_eq!(line, "POST /v1/responses HTTP/1.1\r\n");
            let mut length = 0;
            loop {
                line.clear();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" {
                    break;
                }
                if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse::<usize>().unwrap();
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let value: Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(value["tools"], json!([]), "no tools may reach the model");
            let input = value["input"].to_string();
            assert!(input.contains("earlier question"));
            assert!(input.contains("earlier answer"));
            assert!(input.contains(NONCE));
            captured.lock().unwrap().push(value);
            let mut stream = reader.into_inner();
            stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n").unwrap();
            let message = json!({"id":"msg_fixture","type":"message","role":"assistant","status":"completed","content":[{"type":"output_text","text":"fixture reply","annotations":[]}]});
            let events = [
                json!({"type":"response.created","response":{"id":"resp_fixture","status":"in_progress","output":[]}}),
                json!({"type":"response.output_item.added","output_index":0,"item":{"id":"msg_fixture","type":"message","role":"assistant","status":"in_progress","content":[]}}),
                json!({"type":"response.output_text.delta","item_id":"msg_fixture","output_index":0,"content_index":0,"delta":"fixture reply"}),
                json!({"type":"response.output_item.done","output_index":0,"item":message}),
                json!({"type":"response.completed","response":{"id":"resp_fixture","object":"response","status":"completed","output":[message],"usage":{"input_tokens":10,"output_tokens":5,"total_tokens":15}}}),
            ];
            for (index, event) in events.iter().enumerate() {
                if number == 1 && index == 3 {
                    std::thread::sleep(Duration::from_millis(500));
                }
                if writeln!(stream, "data: {event}\n").is_err() {
                    break;
                }
                let _ = stream.flush();
            }
        }
    });
    let mut child = Command::new(std::env::current_exe().unwrap())
        .arg("--child")
        .env("CODEX_HOME", &home)
        .env("RUST_LOG", "trace")
        .stdin(Stdio::null())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    let start = std::time::Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(
                status.success(),
                "Codex fixture failed; evidence at {}",
                home.display()
            );
            break;
        }
        if start.elapsed() > Duration::from_secs(40) {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("Codex fixture timed out; evidence at {}", home.display());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    server.join().unwrap();
    assert_eq!(requests.lock().unwrap().len(), 2);
    assert!(!marker.exists(), "inherited MCP must never start");
    assert_no_content(&home);
    println!(
        "PASS Codex 0.172.0: real protocol, history roles, empty tools, cancellation, no persisted content"
    );
    println!("Synthetic fixture directory retained: {}", home.display());
}

/// Exercise exact production events, then verify cancellation terminates the producer promptly.
async fn conversation(live: bool, stop: bool) {
    let (sender, receiver) = async_channel::bounded(32);
    let cancel = CancellationToken::new();
    let messages = if live {
        vec![Message {
            role: Role::User,
            content: "请仅回复 P1_OK，不调用任何工具。".into(),
        }]
    } else {
        vec![
            Message {
                role: Role::User,
                content: "earlier question".into(),
            },
            Message {
                role: Role::Assistant,
                content: "earlier answer".into(),
            },
            Message {
                role: Role::User,
                content: NONCE.into(),
            },
        ]
    };
    let request = Request {
        key: RunKey {
            session_id: 1,
            request_id: 1,
        },
        settings: Settings::default(),
        messages,
        api_key: None,
    };
    let task = tokio::spawn(providers::run(
        request,
        sender,
        cancel.clone(),
        Limits::default(),
    ));
    let mut answer = String::new();
    let mut completed = false;
    let deadline = if live {
        Duration::from_secs(150)
    } else {
        Duration::from_secs(25)
    };
    tokio::time::timeout(deadline, async {
        while let Ok(event) = receiver.recv().await {
            match event.kind {
                StreamEventKind::Delta(text) => {
                    answer.push_str(&text);
                    if stop {
                        cancel.cancel();
                        break;
                    }
                }
                StreamEventKind::Completed => completed = true,
                StreamEventKind::Failed(error) => panic!("Codex request failed: {error}"),
            }
        }
    })
    .await
    .expect("Codex response deadline");
    tokio::time::timeout(Duration::from_secs(2), task)
        .await
        .unwrap()
        .unwrap();
    if stop {
        assert!(!completed);
        assert!(!answer.is_empty());
    } else {
        assert!(completed);
        assert!(answer.contains(if live { "P1_OK" } else { "fixture reply" }));
    }
    println!(
        "PASS {} {}",
        if live { "live Codex" } else { "mock Codex" },
        if stop { "cancel" } else { "complete" }
    );
}

/// Scan only our synthetic fixture home; never read the user's real credentials or logs.
fn assert_no_content(path: &Path) {
    for item in fs::read_dir(path).unwrap() {
        let path = item.unwrap().path();
        if path.is_dir() {
            assert_no_content(&path);
        } else {
            let bytes = fs::read(&path).unwrap();
            assert!(
                !bytes
                    .windows(NONCE.len())
                    .any(|window| window == NONCE.as_bytes()),
                "content persisted in {}",
                path.display()
            );
            assert!(
                !bytes
                    .windows(b"fixture reply".len())
                    .any(|window| window == b"fixture reply"),
                "response persisted in {}",
                path.display()
            );
        }
    }
}
