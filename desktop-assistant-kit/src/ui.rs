use std::{sync::Arc, time::Instant};

use async_channel::Receiver;
use desktop_assistant::{
    attachments::{self, MAX_ATTACHMENTS, PreparedImage},
    core::{ContentBlock, RunStatus, SessionState},
    providers::{self, Request},
    settings::{self, ConnectionKind, Settings},
};
use gpui_kit::{
    component::{
        Disableable, IconName, Sizable,
        button::{Button, ButtonVariants},
        input::{Enter, Escape, Input, InputEvent, InputState, Textarea, TextareaState},
        menu::{DropdownMenu, PopupMenuItem},
        text::TextView,
    },
    prelude::*,
    *,
};

use crate::{
    platform::{Desktop, PanelWindow, PlatformEvent},
    runtime,
};

actions!(assistant, [Dismiss, NewSession, Stop]);

struct Attachment {
    id: u64,
    prepared: Option<PreparedImage>,
    preview: Option<Arc<RenderImage>>,
    task: Option<Task<()>>,
}

pub struct Panel {
    input: Entity<TextareaState>,
    hotkey_input: Entity<InputState>,
    provider_url: Entity<InputState>,
    provider_model: Entity<InputState>,
    provider_key: Entity<InputState>,
    codex_path_input: Entity<InputState>,
    codex_model_input: Entity<InputState>,
    settings: Settings,
    connection: ConnectionKind,
    saving: bool,
    answers_expanded: bool,
    runtime: runtime::Runtime,
    session: SessionState,
    desktop: Desktop,
    native: PanelWindow,
    draft_images: Vec<Attachment>,
    sent_images: Vec<Attachment>,
    next_image: u64,
    settings_open: bool,
    preview: Option<u64>,
    notice: String,
    stream_task: Option<runtime::Running>,
    subscriptions: Vec<Subscription>,
}

impl Panel {
    pub fn new(
        desktop: Desktop,
        events: Receiver<PlatformEvent>,
        settings: Settings,
        runtime: runtime::Runtime,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("输入问题，或粘贴一张截图…")
                .rows(3)
                .submit_on_enter(true)
        });
        let hotkey_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(desktop.binding().to_owned())
                .placeholder("例如 Alt+Space 或 Control+Shift+Space")
        });
        let provider_url =
            cx.new(|cx| InputState::new(window, cx).default_value(settings.base_url.clone()));
        let provider_model = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(settings.model.clone())
                .placeholder("服务商提供的模型名称")
        });
        let provider_key = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder("留空保留该地址的现有 key；新地址可不使用 key")
        });
        let codex_path_input =
            cx.new(|cx| InputState::new(window, cx).default_value(settings.codex_path.clone()));
        let codex_model_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(settings.codex_model.clone())
                .placeholder("留空使用 Codex 当前默认模型")
        });
        let native = PanelWindow::new(window).expect("无法取得原生面板句柄");
        window.defer(cx, |window, cx| {
            // Use the native window's corner shape; keep its full content surface one color.
            gpui_kit::base::Root::update(window, cx, |root, _, cx| {
                root.style().background = Some(rgb(0x101315).into());
                cx.notify();
            });
        });
        let mut panel = Self {
            input: input.clone(),
            hotkey_input,
            provider_url,
            provider_model,
            provider_key,
            codex_path_input,
            codex_model_input,
            connection: settings.connection,
            settings,
            saving: false,
            answers_expanded: true,
            runtime,
            session: SessionState::new(),
            notice: desktop.status.clone(),
            desktop,
            native,
            draft_images: Vec::new(),
            sent_images: Vec::new(),
            next_image: 1,
            settings_open: false,
            preview: None,
            stream_task: None,
            subscriptions: Vec::new(),
        };
        panel.subscriptions.push(cx.on_app_quit(|this, cx| {
            this.stop(cx);
            this.runtime.shutdown()
        }));
        panel.subscriptions.push(
            cx.subscribe_in(&input, window, |this, _, event, window, cx| {
                if matches!(event, InputEvent::PressEnter { shift: false, .. }) {
                    this.send(window, cx);
                }
            }),
        );
        panel
            .subscriptions
            .push(cx.observe_window_activation(window, |this, window, _| {
                if !window.is_window_active() && !this.native.is_app_active() {
                    this.native.hide(false);
                }
            }));
        let weak = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            let _ = weak.update(cx, |this, cx| this.dismiss(window, cx));
            false
        });
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = events.recv().await {
                if this
                    .update_in(cx, |this, window, cx| match event {
                        PlatformEvent::Toggle(id) if this.desktop.matches_hotkey(id) => {
                            if this.native.is_visible() && this.native.is_app_active() {
                                this.native.hide(true);
                            } else {
                                this.show(window, cx);
                            }
                        }
                        PlatformEvent::Open => this.show(window, cx),
                        PlatformEvent::Settings => {
                            this.preview = None;
                            this.settings_open = true;
                            this.show(window, cx);
                        }
                        PlatformEvent::Quit => {
                            this.stop(cx);
                            cx.quit();
                        }
                        _ => {}
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        panel
    }

    pub fn show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let start = Instant::now();
        self.resize(window, cx);
        self.native.show();
        window.bounds_changed(cx);
        window.activate_window();
        if self.settings_open && self.preview.is_none() {
            self.hotkey_input
                .update(cx, |input, cx| input.focus(window, cx));
        } else {
            self.input.update(cx, |input, cx| input.focus(window, cx));
        }
        cx.notify();
        window.on_next_frame(move |_, _| {
            eprintln!("p0 show_next_frame_us={}", start.elapsed().as_micros());
        });
    }

    fn resize(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let height = if (self.settings_open && self.preview.is_none())
            || (self.answers_expanded && self.session.current_run().is_some())
        {
            590.
        } else if !self.draft_images.is_empty() {
            350.
        } else {
            245.
        };
        // Native resize callbacks cannot re-enter this GPUI window update.
        self.native.set_size(560., height);
        window.bounds_changed(cx);
    }

    fn composing(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.input.update(cx, |input, cx| {
            input.marked_text_range(window, cx).is_some()
        }) || [
            &self.hotkey_input,
            &self.provider_url,
            &self.provider_model,
            &self.provider_key,
            &self.codex_path_input,
            &self.codex_model_input,
        ]
        .iter()
        .any(|entity| {
            entity.update(cx, |input, cx| {
                input.marked_text_range(window, cx).is_some()
            })
        })
    }

    fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.preview.take().is_some() {
            self.resize(window, cx);
            if self.settings_open {
                self.hotkey_input
                    .update(cx, |input, cx| input.focus(window, cx));
            }
            cx.notify();
            return;
        }
        if self.composing(window, cx) {
            return;
        }
        if self.settings_open {
            self.settings_open = false;
            self.resize(window, cx);
            self.input.update(cx, |input, cx| input.focus(window, cx));
            cx.notify();
        } else {
            self.native.hide(true);
        }
    }

    fn stop(&mut self, cx: &mut Context<Self>) {
        self.session.cancel();
        // Dropping the guard cancels HTTP reads or interrupts and reaps Codex.
        self.stream_task.take();
        cx.notify();
    }

    fn new_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stop(cx);
        self.session.new_session();
        self.draft_images.clear();
        self.sent_images.clear();
        self.preview = None;
        self.settings_open = false;
        self.notice.clear();
        self.input
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.resize(window, cx);
        self.input.update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut content = vec![ContentBlock::Text(self.input.read(cx).value().to_string())];
        content.extend(
            self.draft_images
                .iter()
                .map(|image| ContentBlock::Image(image.id)),
        );
        self.submit(content, false, window, cx);
    }

    /// Share validation and transport startup while keeping retries attached to their question.
    fn submit(
        &mut self,
        content: Vec<ContentBlock>,
        retry: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.composing(window, cx) {
            return;
        }
        if self
            .draft_images
            .iter()
            .any(|image| image.prepared.is_none())
        {
            self.notice = "图片仍在处理，请稍候。".into();
            cx.notify();
            return;
        }
        if self.session.active_key().is_some() {
            self.notice = "请先停止当前回答，或等待完成；新草稿已保留。".into();
            cx.notify();
            return;
        }
        if self.saving {
            self.notice = "设置正在保存，请稍候。".into();
            cx.notify();
            return;
        }
        let messages = match self
            .settings
            .validate()
            .and_then(|()| providers::messages(&self.session, &content))
        {
            Ok(messages) => messages,
            Err(error) => {
                self.notice = error;
                cx.notify();
                return;
            }
        };
        let key = if retry {
            self.session.retry()
        } else {
            self.session.start(content)
        };
        let Some(key) = key else {
            return;
        };
        self.sent_images.append(&mut self.draft_images);
        self.input
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.notice.clear();
        self.answers_expanded = true;
        let (task, events) = self.runtime.start(Request {
            key,
            settings: self.settings.clone(),
            messages,
            api_key: None,
        });
        self.stream_task = Some(task);
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = events.recv().await {
                if this
                    .update_in(cx, |this, _, cx| {
                        if this.session.apply(event) {
                            if this.session.active_key().is_none() {
                                this.stream_task.take();
                            }
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        self.resize(window, cx);
        cx.notify();
    }

    fn paste(&mut self, item: &ClipboardItem, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let mut handled = false;
        for entry in item.entries() {
            match entry {
                ClipboardEntry::Image(image) => {
                    handled = true;
                    if self.draft_images.len() >= MAX_ATTACHMENTS {
                        self.notice = "每条消息最多 4 张图片。".into();
                        continue;
                    }
                    if image.bytes.len() > attachments::MAX_BYTES {
                        self.notice = "图片超过 20 MiB，请缩小后重试。".into();
                        continue;
                    }
                    let id = self.next_image;
                    self.next_image += 1;
                    let session_id = self.session.session_id();
                    let bytes = image.bytes.clone();
                    let preparation = cx
                        .background_executor()
                        .spawn(async move { attachments::prepare(bytes) });
                    let task = cx.spawn_in(window, async move |this, cx| {
                        let result = preparation.await;
                        let _ = this.update_in(cx, |this, window, cx| {
                            if this.session.session_id() != session_id {
                                return;
                            }
                            let Some(index) =
                                this.draft_images.iter().position(|image| image.id == id)
                            else {
                                return;
                            };
                            match result {
                                Ok(prepared) => {
                                    let preview =
                                        Arc::new(RenderImage::new(vec![image::Frame::new(
                                            prepared.thumbnail.clone(),
                                        )]));
                                    this.draft_images[index].prepared = Some(prepared);
                                    this.draft_images[index].preview = Some(preview);
                                    this.draft_images[index].task = None;
                                }
                                Err(error) => {
                                    this.draft_images.remove(index);
                                    this.notice = error;
                                }
                            }
                            this.resize(window, cx);
                            cx.notify();
                        });
                    });
                    self.draft_images.push(Attachment {
                        id,
                        prepared: None,
                        preview: None,
                        task: Some(task),
                    });
                }
                ClipboardEntry::ExternalPaths(_) => {
                    handled = true;
                    self.notice = "暂不读取文件路径；请打开图片后复制图片，或粘贴系统截图。".into();
                }
                ClipboardEntry::String(_) => {}
            }
        }
        if handled {
            self.resize(window, cx);
            cx.notify();
        }
        handled
    }

    /// Persist only explicitly saved preferences; blank credentials retain the existing key.
    fn save_connection(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving || self.session.active_key().is_some() {
            self.notice = "请等待设置保存或当前回答结束后，再修改接入设置。".into();
            cx.notify();
            return;
        }
        let settings = Settings {
            hotkey: self.desktop.binding().to_owned(),
            connection: self.connection,
            base_url: self.provider_url.read(cx).value().trim().to_owned(),
            model: self.provider_model.read(cx).value().trim().to_owned(),
            codex_path: self.codex_path_input.read(cx).value().trim().to_owned(),
            codex_model: self.codex_model_input.read(cx).value().trim().to_owned(),
        };
        if !self.session.runs().is_empty() && !self.settings.same_destination(&settings) {
            self.notice =
                "请先返回并新建会话，再切换接入方式或地址，避免把原会话发送到其他服务。".into();
            cx.notify();
            return;
        }
        if let Err(error) = settings.validate() {
            self.notice = error;
            cx.notify();
            return;
        }
        let secret = self.provider_key.read(cx).value().trim().to_owned();
        self.provider_key
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.persist_connection(settings, secret, window, cx);
    }

    /// Save a model selection without touching unsaved form fields or credentials.
    fn select_model(&mut self, model: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving || self.session.active_key().is_some() {
            self.notice = "请等待当前回答或设置保存结束后，再切换模型。".into();
            cx.notify();
            return;
        }
        let mut settings = self.settings.clone();
        match settings.connection {
            ConnectionKind::Codex => settings.codex_model = model.into(),
            ConnectionKind::Provider => settings.model = model.into(),
        }
        if settings == self.settings {
            return;
        }
        if let Err(error) = settings.validate() {
            self.notice = error;
            cx.notify();
            return;
        }
        self.persist_connection(settings, String::new(), window, cx);
    }

    /// Prefill a provider without sending content or reusing another service's typed key.
    fn preset_provider(
        &mut self,
        base_url: &str,
        model: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.saving || self.session.active_key().is_some() {
            return;
        }
        if self.provider_url.read(cx).value().trim() != base_url {
            self.provider_key
                .update(cx, |input, cx| input.set_value("", window, cx));
        }
        self.provider_url.update(cx, |input, cx| {
            input.set_value(base_url.to_owned(), window, cx)
        });
        self.provider_model.update(cx, |input, cx| {
            input.set_value(model.to_owned(), window, cx)
        });
        self.notice = "预设已填入，请填写对应服务的 key，然后保存接入设置。".into();
        cx.notify();
    }

    /// Commit the validated snapshot only after persistence succeeds.
    fn persist_connection(
        &mut self,
        settings: Settings,
        secret: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.saving = true;
        let saved = settings.clone();
        let task = cx.background_executor().spawn(async move {
            if saved.connection == ConnectionKind::Provider && !secret.is_empty() {
                settings::save_key(&saved, &secret)?;
            }
            settings::save(&saved)
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.saving = false;
                match result {
                    Ok(()) => {
                        if settings.model != this.settings.model {
                            this.provider_model.update(cx, |input, cx| {
                                input.set_value(settings.model.clone(), window, cx)
                            });
                        }
                        if settings.codex_model != this.settings.codex_model {
                            this.codex_model_input.update(cx, |input, cx| {
                                input.set_value(settings.codex_model.clone(), window, cx)
                            });
                        }
                        this.settings = settings;
                        this.notice = "接入设置已保存。".into();
                    }
                    Err(error) => this.notice = error,
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Retry is an explicit new request and never overwrites a user's in-progress draft.
    fn retry(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.input.read(cx).value().is_empty() || !self.draft_images.is_empty() {
            self.notice = "请先处理当前草稿，再重试原问题。".into();
            cx.notify();
            return;
        }
        let Some(run) = self
            .session
            .current_run()
            .filter(|run| matches!(run.status, RunStatus::Failed | RunStatus::Cancelled))
        else {
            return;
        };
        self.submit(run.input.clone(), true, window, cx);
    }

    fn apply_hotkey(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        let binding = self.hotkey_input.read(cx).value().trim().to_owned();
        self.notice = match self.desktop.set_hotkey(&binding) {
            Ok(()) => {
                self.settings.hotkey = binding.clone();
                match settings::save(&self.settings) {
                    Ok(()) => format!("快捷键已更新为 {binding}。"),
                    Err(error) => format!("本次进程已生效；{error}"),
                }
            }
            Err(error) => error,
        };
        cx.notify();
    }
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let running = self.session.active_key().is_some();
        let pending = self
            .draft_images
            .iter()
            .any(|image| image.prepared.is_none());
        let status = match self.session.current_run().map(|run| run.status) {
            Some(RunStatus::Starting) => "正在等待回答",
            Some(RunStatus::Streaming) => "正在回答",
            Some(RunStatus::Failed) => "请求失败",
            Some(RunStatus::Cancelled) => "已停止",
            Some(RunStatus::Completed) => "已完成",
            None => "就绪",
        };
        let weak = cx.weak_entity();
        let mut root = div()
            .id("panel")
            .key_context("AssistantPanel")
            .size_full()
            .flex()
            .flex_col()
            .gap_3()
            .p_5()
            .bg(rgb(0x101315))
            .text_color(rgb(0xeeeeef))
            .capture_action(cx.listener(|this, _: &Enter, window, cx| {
                if this.composing(window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                if this.composing(window, cx) {
                    cx.stop_propagation();
                }
            }))
            .on_action(cx.listener(|this, _: &Escape, window, cx| this.dismiss(window, cx)))
            .on_action(cx.listener(|this, _: &Dismiss, window, cx| this.dismiss(window, cx)))
            .on_action(cx.listener(|this, _: &NewSession, window, cx| this.new_session(window, cx)))
            .on_action(cx.listener(|this, _: &Stop, _, cx| this.stop(cx)));

        // Render one surface so chat controls cannot paint or receive clicks over the preview.
        if let Some(id) = self.preview
            && let Some(image) = self
                .draft_images
                .iter()
                .find(|image| image.id == id)
                .and_then(|image| image.preview.clone())
        {
            return root
                .track_focus(&self.input.read(cx).focus_handle(cx))
                .child(
                    Button::new("close-preview")
                        .label("关闭预览 · Esc")
                        .on_click(cx.listener(|this, _, window, cx| this.dismiss(window, cx))),
                )
                .child(
                    img(image)
                        .w_full()
                        .flex_1()
                        .min_h_0()
                        .object_fit(ObjectFit::Contain),
                );
        }
        if self.settings_open {
            let fields = if self.connection == ConnectionKind::Codex {
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(div().text_sm().child("Codex 可执行文件 · 已验证 0.172.0"))
                    .child(Input::new(&self.codex_path_input))
                    .child(div().text_sm().child("模型（可选）"))
                    .child(Input::new(&self.codex_model_input))
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(0x9aa6ab))
                            .child("使用本机 Codex 登录；仅文字问答，工具执行未开启。"),
                    )
            } else {
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                Button::new("preset-deepseek")
                                    .small()
                                    .label("DeepSeek")
                                    .disabled(self.saving || running)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.preset_provider(
                                            settings::DEEPSEEK_BASE_URL,
                                            settings::DEEPSEEK_MODELS[0],
                                            window,
                                            cx,
                                        );
                                    })),
                            )
                            .child(
                                Button::new("preset-gemini")
                                    .small()
                                    .label("Gemini")
                                    .disabled(self.saving || running)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.preset_provider(
                                            settings::GEMINI_BASE_URL,
                                            settings::GEMINI_MODELS[0],
                                            window,
                                            cx,
                                        );
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .text_sm()
                            .child("API 基础地址 · 例如 https://api.openai.com/v1"),
                    )
                    .child(Input::new(&self.provider_url))
                    .child(div().text_sm().child("模型名称 · Chat Completions 协议"))
                    .child(Input::new(&self.provider_model))
                    .child(div().text_sm().child("API key · 系统钥匙串保存"))
                    .child(Input::new(&self.provider_key))
            };
            return root
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .items_center()
                        .child("设置")
                        .child(
                            Button::new("close-settings")
                                .ghost()
                                .small()
                                .label("返回会话")
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.dismiss(window, cx)),
                                ),
                        ),
                )
                .child(
                    div()
                        .id("settings-form")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(
                            div()
                                .flex()
                                .gap_2()
                                .child(
                                    Button::new("connection-codex")
                                        .small()
                                        .label("本地 Codex")
                                        .when(self.connection == ConnectionKind::Codex, |button| {
                                            button.primary()
                                        })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.connection = ConnectionKind::Codex;
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    Button::new("connection-provider")
                                        .small()
                                        .label("Provider")
                                        .when(
                                            self.connection == ConnectionKind::Provider,
                                            |button| button.primary(),
                                        )
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.connection = ConnectionKind::Provider;
                                            cx.notify();
                                        })),
                                ),
                        )
                        .child(fields)
                        .child(
                            Button::new("save-connection")
                                .small()
                                .label(if self.saving {
                                    "正在保存…"
                                } else {
                                    "保存接入设置"
                                })
                                .disabled(self.saving || running)
                                .on_click(cx.listener(Self::save_connection)),
                        )
                        .child(div().text_sm().child("全局快捷键 · 冲突时保留原绑定"))
                        .child(Input::new(&self.hotkey_input))
                        .child(
                            Button::new("apply-hotkey")
                                .small()
                                .label("应用快捷键")
                                .disabled(self.saving)
                                .on_click(cx.listener(Self::apply_hotkey)),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(0xf4c385))
                        .child(self.notice.clone()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(0x778489))
                        .child("Esc 返回会话 · 草稿和回答保持不变"),
                );
        }
        let menu_owner = cx.weak_entity();
        let current_model = match self.settings.connection {
            ConnectionKind::Codex => self.settings.codex_model.clone(),
            ConnectionKind::Provider => self.settings.model.clone(),
        };
        let choices = self.settings.model_choices();
        let picker = Button::new("model-picker")
            .ghost()
            .small()
            .max_w(px(320.))
            .label(if current_model.is_empty() {
                "Codex 默认模型".into()
            } else {
                current_model.clone()
            })
            .icon(IconName::ChevronDown)
            .accessibility_label("选择模型")
            .disabled(running || self.saving)
            .dropdown_menu_with_anchor(Anchor::BottomLeft, move |mut menu, _, _| {
                menu = menu.label("当前服务 · 常用模型");
                for model in &choices {
                    let owner = menu_owner.clone();
                    let selected = model.clone();
                    menu = menu.item(
                        PopupMenuItem::new(if model.is_empty() {
                            "Codex 默认模型".into()
                        } else {
                            model.clone()
                        })
                        .checked(model == &current_model)
                        .on_click(move |_, window, cx| {
                            let _ = owner
                                .update(cx, |this, cx| this.select_model(&selected, window, cx));
                        }),
                    );
                }
                let owner = menu_owner.clone();
                menu.separator()
                    .item(PopupMenuItem::new("自定义模型 / 接入设置…").on_click(
                        move |_, window, cx| {
                            let _ = owner.update(cx, |this, cx| {
                                this.connection = this.settings.connection;
                                this.settings_open = true;
                                this.resize(window, cx);
                                let field = if this.connection == ConnectionKind::Codex {
                                    &this.codex_model_input
                                } else {
                                    &this.provider_model
                                };
                                field.update(cx, |input, cx| input.focus(window, cx));
                                cx.notify();
                            });
                        },
                    ))
            });
        root = root.child(
            div()
                .flex()
                .flex_shrink_0()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .id("drag-handle")
                        .cursor_move()
                        .flex()
                        .gap_2()
                        .on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
                        .child(div().text_color(rgb(0x5adfd0)).child("Assistant"))
                        .child(div().text_xs().text_color(rgb(0x9aa6ab)).child("临时会话")),
                )
                .child(
                    div()
                        .flex()
                        .gap_1()
                        .when(!self.session.runs().is_empty(), |row| {
                            row.child(
                                Button::new("toggle-answers")
                                    .ghost()
                                    .small()
                                    .label(if self.answers_expanded {
                                        "收起回答"
                                    } else {
                                        "展开回答"
                                    })
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.answers_expanded = !this.answers_expanded;
                                        this.resize(window, cx);
                                        cx.notify();
                                    })),
                            )
                        })
                        .when(
                            self.session.current_run().is_some_and(|run| {
                                matches!(run.status, RunStatus::Failed | RunStatus::Cancelled)
                            }),
                            |row| {
                                row.child(
                                    Button::new("retry").ghost().small().label("重试").on_click(
                                        cx.listener(|this, _, window, cx| this.retry(window, cx)),
                                    ),
                                )
                            },
                        )
                        .child(
                            Button::new("copy")
                                .ghost()
                                .small()
                                .label("复制")
                                .disabled(self.session.current_run().is_none())
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(run) = this.session.current_run() {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            run.answer.clone(),
                                        ));
                                    }
                                })),
                        )
                        .child(
                            Button::new("settings")
                                .ghost()
                                .small()
                                .label("设置")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.settings_open = true;
                                    this.hotkey_input
                                        .update(cx, |input, cx| input.focus(window, cx));
                                    this.resize(window, cx);
                                    cx.notify();
                                })),
                        ),
                ),
        );
        if self.answers_expanded && !self.session.runs().is_empty() {
            root = root.child(
                div()
                    .id("responses")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .children(self.session.runs().iter().map(|run| {
                        let question = run
                            .input
                            .iter()
                            .filter_map(|block| match block {
                                ContentBlock::Text(text) => Some(text.as_str()),
                                _ => None,
                            })
                            .collect::<Vec<_>>()
                            .join("\n");
                        let images = run
                            .input
                            .iter()
                            .filter(|block| matches!(block, ContentBlock::Image(_)))
                            .count();
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .when(run.retry_of.is_none(), |element| {
                                element.child(div().text_sm().text_color(rgb(0x9ca9ad)).child(
                                    format!(
                                        "{}{}",
                                        question,
                                        if images > 0 {
                                            format!("  [{images} 张图片]")
                                        } else {
                                            String::new()
                                        }
                                    ),
                                ))
                            })
                            .when(run.retry_of.is_some(), |element| {
                                element.child(
                                    div().text_xs().text_color(rgb(0x9ca9ad)).child("重新回答"),
                                )
                            })
                            .when(run.status == RunStatus::Cancelled, |element| {
                                element.child(
                                    div().text_xs().text_color(rgb(0xf4c385)).child("已停止"),
                                )
                            })
                            .when_some(run.error.clone(), |element, error| {
                                element.child(
                                    div()
                                        .text_sm()
                                        .text_color(rgb(0xf4c385))
                                        .child(format!("请求失败：{error}")),
                                )
                            })
                            .child(
                                TextView::markdown(
                                    ("answer", run.key.request_id),
                                    run.answer.clone(),
                                )
                                .selectable(true),
                            )
                    })),
            );
        }
        let mut composer = div()
            .id("composer")
            .mt_auto()
            .flex()
            .flex_col()
            .gap_3()
            .flex_shrink_0();
        if !self.draft_images.is_empty() {
            composer = composer.child(div().flex().gap_2().children(self.draft_images.iter().map(
                |attachment| {
                    let id = attachment.id;
                    let mut tile = div()
                        .id(("image", id))
                        .flex()
                        .flex_col()
                        .gap_1()
                        .w(px(118.));
                    if let Some(preview) = &attachment.preview {
                        tile = tile.child(
                            div()
                                .id(("preview", id))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.preview = Some(id);
                                    this.input.update(cx, |input, cx| input.focus(window, cx));
                                    cx.notify();
                                }))
                                .child(
                                    img(preview.clone())
                                        .w(px(112.))
                                        .h(px(62.))
                                        .object_fit(ObjectFit::Contain),
                                ),
                        );
                    } else {
                        tile = tile.child(div().h(px(62.)).text_xs().child("正在读取图片…"));
                    }
                    if let Some(image) = &attachment.prepared {
                        tile = tile.child(div().text_xs().child(format!(
                            "{}×{} · {} KB",
                            image.width,
                            image.height,
                            image.bytes.len() / 1024
                        )));
                    }
                    tile.child(
                        Button::new(("remove", id))
                            .ghost()
                            .xsmall()
                            .label("移除")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.draft_images.retain(|image| image.id != id);
                                this.resize(window, cx);
                                cx.notify();
                            })),
                    )
                },
            )));
        }
        if !self.notice.is_empty() {
            composer = composer.child(
                div()
                    .text_xs()
                    .text_color(rgb(0xf4c385))
                    .child(self.notice.clone()),
            );
        }
        root.child(
            composer
                .child(
                    Textarea::new(&self.input).on_paste(move |item, window, cx| {
                        weak.update(cx, |this, cx| this.paste(item, window, cx))
                            .unwrap_or(false)
                    }),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(picker)
                        .child(
                            div()
                                .flex()
                                .gap_2()
                                .child(
                                    Button::new("new-session")
                                        .ghost()
                                        .small()
                                        .label("新问题")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.new_session(window, cx)
                                        })),
                                )
                                .child(if running {
                                    Button::new("stop")
                                        .small()
                                        .label("停止")
                                        .on_click(cx.listener(|this, _, _, cx| this.stop(cx)))
                                } else {
                                    Button::new("send")
                                        .primary()
                                        .small()
                                        .label("发送")
                                        .disabled(pending || self.saving)
                                        .on_click(
                                            cx.listener(|this, _, window, cx| {
                                                this.send(window, cx)
                                            }),
                                        )
                                }),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .gap_2()
                        .text_xs()
                        .text_color(rgb(0x778489))
                        .child(status)
                        .child("Enter 发送 · Shift+Enter 换行 · Esc 收起"),
                ),
        )
    }
}
