//! Explicit Tokio ownership; GPUI consumes bounded events without entering Tokio.

use async_channel::{Receiver, bounded};
use desktop_assistant::{
    core::{StreamEvent, StreamEventKind},
    providers::{self, Limits, Request},
    settings::{self, ConnectionKind},
};
use tokio_util::{sync::CancellationToken, task::TaskTracker};

pub struct Runtime {
    executor: Option<tokio::runtime::Runtime>,
    tasks: TaskTracker,
    cancel: CancellationToken,
    #[cfg(test)]
    simulated: bool,
}

pub struct Running {
    cancel: CancellationToken,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

impl Runtime {
    /// Create the only network/process runtime, independently of GPUI callbacks.
    pub fn new() -> Result<Self, String> {
        let executor = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .thread_name("assistant-io")
            .build()
            .map_err(|_| "无法创建后台请求运行时。")?;
        Ok(Self {
            executor: Some(executor),
            tasks: TaskTracker::new(),
            cancel: CancellationToken::new(),
            #[cfg(test)]
            simulated: false,
        })
    }

    /// Inject the existing slow text source only for the native UI fixture.
    #[cfg(test)]
    pub fn simulated() -> Result<Self, String> {
        let mut runtime = Self::new()?;
        runtime.simulated = true;
        Ok(runtime)
    }

    /// Start one snapshot; the returned guard cancels it when the UI stops or releases it.
    pub fn start(&self, mut request: Request) -> (Running, Receiver<StreamEvent>) {
        let (sender, receiver) = bounded(32);
        let cancel = self.cancel.child_token();
        let worker_cancel = cancel.clone();
        #[cfg(test)]
        let simulated = self.simulated;
        self.tasks.spawn_on(async move {
            #[cfg(test)]
            if simulated {
                let text = "这是原生 UI 回归使用的模拟回答。隐藏窗口后仍然继续生成；停止后保留已收到的内容。";
                for ch in text.chars() {
                    tokio::select! {
                        _ = worker_cancel.cancelled() => return,
                        _ = tokio::time::sleep(std::time::Duration::from_millis(65)) => {}
                    }
                    tokio::select! {
                        _ = worker_cancel.cancelled() => return,
                        result = sender.send(StreamEvent { key: request.key, kind: StreamEventKind::Delta(ch.to_string()) }) => { if result.is_err() { return; } }
                    }
                }
                let _ = sender.send(StreamEvent { key: request.key, kind: StreamEventKind::Completed }).await;
                return;
            }
            if request.settings.connection == ConnectionKind::Provider {
                let settings = request.settings.clone();
                let secret = tokio::select! {
                    _ = worker_cancel.cancelled() => return,
                    result = tokio::task::spawn_blocking(move || settings::load_key(&settings)) => result,
                };
                match secret {
                    Ok(Ok(value)) => request.api_key = value,
                    _ => {
                        let _ = sender.send(StreamEvent { key: request.key, kind: StreamEventKind::Failed("无法读取系统钥匙串中的 API key。".into()) }).await;
                        return;
                    }
                }
            }
            providers::run(request, sender, worker_cancel, Limits::default()).await;
        }, self.executor.as_ref().expect("runtime is live").handle());
        (Running { cancel }, receiver)
    }

    /// Let the GPUI quit hook wait for every cancelled process and stream to finish cleanup.
    pub fn shutdown(&self) -> impl Future<Output = ()> + use<> {
        self.cancel.cancel();
        self.tasks.close();
        let tasks = self.tasks.clone();
        async move { tasks.wait().await }
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        self.cancel.cancel();
        if let Some(runtime) = self.executor.take() {
            runtime.shutdown_background();
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn stopping_a_producer_and_quitting_drains_runtime_tasks() {
        use super::*;
        use desktop_assistant::{core::RunKey, settings::Settings};
        let runtime = Runtime::simulated().unwrap();
        let (running, events) = runtime.start(Request {
            key: RunKey {
                session_id: 1,
                request_id: 1,
            },
            settings: Settings::default(),
            messages: vec![],
            api_key: None,
        });
        runtime.executor.as_ref().unwrap().block_on(async {
            assert!(events.recv().await.is_ok());
            drop(running);
            tokio::time::timeout(std::time::Duration::from_secs(1), runtime.shutdown())
                .await
                .unwrap();
            while events.try_recv().is_ok() {}
            assert!(events.recv().await.is_err());
        });
    }
}
