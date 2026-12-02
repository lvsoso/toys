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

actions!(assistant, [Dismiss, NewSession, Stop, TogglePin]);

pub(crate) const PANEL_WIDTH: f32 = 580.;
pub(crate) const COMPACT_HEIGHT: f32 = 250.;
pub(crate) const ATTACHMENT_HEIGHT: f32 = 278.;
pub(crate) const EXPANDED_HEIGHT: f32 = 620.;
pub(crate) const SETTINGS_HEIGHT: f32 = 548.;
pub(crate) const MIN_PANEL_WIDTH: f32 = 420.;
pub(crate) const MIN_PANEL_HEIGHT: f32 = 220.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SizeMode {
    Preview,
    Settings,
    Expanded,
    Compact,
}

struct Attachment {
    id: u64,
    prepared: Option<PreparedImage>,
    preview: Option<Arc<RenderImage>>,
    task: Option<Task<()>>,
}

pub struct Panel {
    brand: Arc<Image>,
    input: Entity<TextareaState>,
    hotkey_input: Entity<InputState>,
    provider_url: Entity<InputState>,
    provider_model: Entity<InputState>,
    provider_key: Entity<InputState>,
    codex_path_input: Entity<InputState>,
    codex_model_input: Entity<InputState>,
    settings: Settings,
    connection: ConnectionKind,
    language: settings::Language,
    remember_position: bool,
    position_directory: Option<std::path::PathBuf>,
    last_persisted_position: Option<settings::WindowPosition>,
    locale: settings::Locale,
    saving: bool,
    quit_after_save: bool,
    answers_expanded: bool,
    pinned: bool,
    custom_width: Option<f32>,
    custom_compact_height: Option<f32>,
    custom_expanded_height: Option<f32>,
    custom_settings_height: Option<f32>,
    last_viewport_size: Size<Pixels>,
    short_input: bool,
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
        let input = cx.new(|cx| TextareaState::new(window, cx).rows(3).submit_on_enter(true));
        let hotkey_input =
            cx.new(|cx| InputState::new(window, cx).default_value(settings.hotkey.clone()));
        let provider_url =
            cx.new(|cx| InputState::new(window, cx).default_value(settings.base_url.clone()));
        let provider_model =
            cx.new(|cx| InputState::new(window, cx).default_value(settings.model.clone()));
        let provider_key = cx.new(|cx| InputState::new(window, cx).masked(true));
        let codex_path_input =
            cx.new(|cx| InputState::new(window, cx).default_value(settings.codex_path.clone()));
        let codex_model_input =
            cx.new(|cx| InputState::new(window, cx).default_value(settings.codex_model.clone()));
        let theme = gpui_kit::component::Theme::global_mut(cx);
        theme.radius = px(12.);
        theme.colors.popover = rgb(0x1a1d22).into();
        theme.colors.popover_foreground = rgb(0xf0f2f5).into();
        let mut native = PanelWindow::new(window, MIN_PANEL_WIDTH.into(), MIN_PANEL_HEIGHT.into())
            .expect("无法取得原生面板句柄");
        if settings.remember_position
            && let Some(position) = settings.window_position
        {
            native.set_remembered_position(Some((position.x as f64, position.top as f64)));
        }
        let initial_viewport = window.viewport_size();
        window.defer(cx, |window, cx| {
            // Use the native window's corner shape; keep its full content surface one color.
            gpui_kit::base::Root::update(window, cx, |root, _, cx| {
                root.style().background = Some(rgb(0x121417).into());
                cx.notify();
            });
        });
        let mut panel = Self {
            brand: Arc::new(Image::from_bytes(
                ImageFormat::Png,
                include_bytes!("../assets/spark.png").to_vec(),
            )),
            input: input.clone(),
            hotkey_input,
            provider_url,
            provider_model,
            provider_key,
            codex_path_input,
            codex_model_input,
            connection: settings.connection,
            language: settings.language,
            remember_position: settings.remember_position,
            position_directory: None,
            last_persisted_position: settings.window_position,
            locale: crate::platform::interface_locale(settings.language),
            settings,
            saving: false,
            quit_after_save: false,
            answers_expanded: true,
            pinned: false,
            custom_width: None,
            custom_compact_height: None,
            custom_expanded_height: None,
            custom_settings_height: None,
            last_viewport_size: initial_viewport,
            short_input: false,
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
        panel.refresh_language(window, cx);
        panel.subscriptions.push(cx.on_app_quit(|this, cx| {
            this.sync_saved_position(cx);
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
        let url = panel.provider_url.clone();
        panel
            .subscriptions
            .push(cx.subscribe_in(&url, window, |this, _, event, window, cx| {
                if matches!(event, InputEvent::Change) {
                    // A typed secret belongs only to the endpoint where it was entered.
                    this.provider_key
                        .update(cx, |input, cx| input.set_value("", window, cx));
                    cx.notify();
                }
            }));
        panel
            .subscriptions
            .push(cx.observe_window_activation(window, |this, window, cx| {
                this.handle_deactivation(
                    window.is_window_active() || this.native.is_app_active(),
                    cx,
                );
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
                                this.hide_panel(true, cx);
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
                            if this.saving {
                                this.quit_after_save = true;
                            } else {
                                cx.quit();
                            }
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

    /// Production entry enables persisting the last moved window position into settings.json.
    /// Native smoke tests leave this disabled so they never touch user settings on disk.
    #[allow(dead_code)]
    pub fn enable_position_persistence(&mut self, directory: std::path::PathBuf) {
        self.position_directory = Some(directory);
    }

    pub fn show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let start = Instant::now();
        self.resize(window, cx);
        self.native.show(self.settings.remember_position);
        window.bounds_changed(cx);
        self.last_viewport_size = window.viewport_size();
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

    fn size_mode(&self) -> SizeMode {
        if self.preview.is_some() {
            SizeMode::Preview
        } else if self.settings_open {
            SizeMode::Settings
        } else if self.answers_expanded && self.session.current_run().is_some() {
            SizeMode::Expanded
        } else {
            SizeMode::Compact
        }
    }

    fn toggle_pin(&mut self, cx: &mut Context<Self>) {
        self.pinned = !self.pinned;
        cx.notify();
    }

    fn handle_deactivation(&mut self, active: bool, cx: &mut Context<Self>) {
        if !self.pinned && !active {
            self.hide_panel(false, cx);
        }
    }

    fn captured_window_position(&mut self) -> Option<settings::WindowPosition> {
        self.native
            .capture_moved_position()
            .map(|(x, top)| settings::WindowPosition {
                x: x.round() as i32,
                top: top.round() as i32,
            })
    }

    fn hide_panel(&mut self, restore_focus: bool, cx: &mut Context<Self>) {
        self.native.hide(restore_focus);
        self.sync_saved_position(cx);
    }

    fn sync_saved_position(&mut self, cx: &mut Context<Self>) {
        if !self.settings.remember_position {
            return;
        }
        let position = self.captured_window_position();
        self.settings.window_position = position;
        let Some(directory) = &self.position_directory else {
            return;
        };
        if self.saving || position == self.last_persisted_position {
            return;
        }
        // Finish this small write before another settings transaction or process exit.
        match settings::save_window_position(directory, position) {
            Ok(()) => self.last_persisted_position = position,
            Err(error) => {
                eprintln!("保存窗口位置失败：{error}");
                self.notice = error;
                cx.notify();
            }
        }
    }

    /// Record manual user drag-resizes without subscribing to re-entrant bounds callbacks.
    fn sync_user_resize(&mut self, window: &Window) {
        self.native.capture_moved_position();
        let current = window.viewport_size();
        let width = f32::from(current.width);
        let height = f32::from(current.height);
        if width < MIN_PANEL_WIDTH * 0.5 || height < MIN_PANEL_HEIGHT * 0.5 {
            return;
        }
        let prev_w = f32::from(self.last_viewport_size.width);
        let prev_h = f32::from(self.last_viewport_size.height);
        if (width - prev_w).abs() > 0.5 {
            self.custom_width = Some(width);
        }
        if (height - prev_h).abs() > 0.5 {
            match self.size_mode() {
                SizeMode::Settings => self.custom_settings_height = Some(height),
                SizeMode::Expanded => self.custom_expanded_height = Some(height),
                SizeMode::Compact => self.custom_compact_height = Some(height),
                SizeMode::Preview => {}
            }
        }
        self.last_viewport_size = current;
    }

    fn resize(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mode = self.size_mode();
        if mode == SizeMode::Preview {
            return;
        }
        let width = self.custom_width.unwrap_or(PANEL_WIDTH);
        let (height, custom_height) = match mode {
            SizeMode::Settings => (
                self.custom_settings_height.unwrap_or(SETTINGS_HEIGHT),
                self.custom_settings_height.is_some(),
            ),
            SizeMode::Expanded => (
                self.custom_expanded_height.unwrap_or_else(|| {
                    EXPANDED_HEIGHT.max(self.custom_compact_height.unwrap_or(COMPACT_HEIGHT))
                }),
                self.custom_expanded_height.is_some(),
            ),
            SizeMode::Compact => {
                let height = match self.custom_compact_height {
                    Some(custom) if !self.draft_images.is_empty() => custom.max(ATTACHMENT_HEIGHT),
                    Some(custom) => custom,
                    None if !self.draft_images.is_empty() => ATTACHMENT_HEIGHT,
                    None => COMPACT_HEIGHT,
                };
                (height, self.custom_compact_height.is_some())
            }
            SizeMode::Preview => unreachable!(),
        };
        // Native resize callbacks cannot re-enter this GPUI window update.
        self.native.set_size(
            width.into(),
            height.into(),
            if self.custom_width.is_some() {
                1.0
            } else {
                0.8
            },
            if custom_height { 1.0 } else { 0.8 },
        );
        window.bounds_changed(cx);
        self.last_viewport_size = window.viewport_size();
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
            if self.saving {
                return;
            }
            self.restore_settings_form(window, cx);
            self.settings_open = false;
            self.resize(window, cx);
            self.input.update(cx, |input, cx| input.focus(window, cx));
            cx.notify();
        } else if !self.pinned {
            self.hide_panel(true, cx);
        }
    }

    fn stop(&mut self, cx: &mut Context<Self>) {
        self.session.cancel();
        // Dropping the guard cancels HTTP reads or interrupts and reaps Codex.
        self.stream_task.take();
        cx.notify();
    }

    fn new_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_open {
            if self.saving || self.composing(window, cx) {
                return;
            }
            self.restore_settings_form(window, cx);
        }
        self.stop(cx);
        self.session.new_session();
        self.draft_images.clear();
        self.sent_images.clear();
        self.preview = None;
        self.settings_open = false;
        self.notice.clear();
        let placeholder = self.question_placeholder();
        self.input.update(cx, |input, cx| {
            input.set_value("", window, cx);
            input.set_placeholder(placeholder, window, cx);
        });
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
        let placeholder = self.question_placeholder();
        self.input.update(cx, |input, cx| {
            input.set_value("", window, cx);
            input.set_placeholder(placeholder, window, cx);
        });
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

    fn question_placeholder(&self) -> &'static str {
        if self.session.runs().is_empty() {
            self.locale.text(
                "输入问题，或粘贴截图…",
                "Ask a question or paste a screenshot…",
            )
        } else {
            self.locale.text("继续追问…", "Ask a follow-up…")
        }
    }

    /// GPUI input entities outlive each render; update their placeholders in place.
    fn refresh_language(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let locale = self.locale;
        gpui_kit::component::set_locale(locale.text("zh-CN", "en"));
        self.desktop.set_locale(locale);
        let placeholder = self.question_placeholder();
        self.input.update(cx, |input, cx| {
            input.set_placeholder(placeholder, window, cx)
        });
        for (field, zh, en) in [
            (
                &self.hotkey_input,
                "例如 Alt+Space 或 Control+Shift+Space",
                "e.g. Alt+Space or Control+Shift+Space",
            ),
            (
                &self.provider_model,
                "服务商提供的模型名称",
                "Provider model ID",
            ),
            (
                &self.provider_key,
                "留空保留当前地址的密钥",
                "Leave blank to keep this endpoint’s key",
            ),
            (
                &self.codex_model_input,
                "留空使用 Codex 当前默认模型",
                "Leave blank to use the Codex default",
            ),
        ] {
            field.update(cx, |input, cx| {
                input.set_placeholder(locale.text(zh, en), window, cx)
            });
        }
    }

    /// Drop pending form edits, including any typed secret, when leaving settings.
    fn restore_settings_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.connection = self.settings.connection;
        self.language = self.settings.language;
        self.remember_position = self.settings.remember_position;
        for (field, value) in [
            (&self.hotkey_input, self.settings.hotkey.as_str()),
            (&self.provider_url, self.settings.base_url.as_str()),
            (&self.provider_model, self.settings.model.as_str()),
            (&self.provider_key, ""),
            (&self.codex_path_input, self.settings.codex_path.as_str()),
            (&self.codex_model_input, self.settings.codex_model.as_str()),
        ] {
            field.update(cx, |input, cx| {
                input.set_value(value.to_owned(), window, cx)
            });
        }
        self.notice = if self.desktop.active_binding() == Some(self.settings.hotkey.as_str()) {
            String::new()
        } else {
            self.desktop.status.clone()
        };
    }

    /// Persist only explicitly saved preferences; blank credentials retain the existing key.
    fn save_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving || self.session.active_key().is_some() {
            self.notice = "请等待设置保存或当前回答结束后，再修改接入设置。".into();
            cx.notify();
            return;
        }
        let window_position = if self.remember_position {
            self.captured_window_position()
                .or(self.settings.window_position)
        } else {
            None
        };
        let settings = Settings {
            language: self.language,
            hotkey: self.hotkey_input.read(cx).value().trim().to_owned(),
            remember_position: self.remember_position,
            window_position,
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
        let previous_binding = self.desktop.active_binding().map(str::to_owned);
        if let Err(error) = self.desktop.set_hotkey(&settings.hotkey) {
            self.notice = error;
            cx.notify();
            return;
        }
        let secret = self.provider_key.read(cx).value().trim().to_owned();
        self.persist_connection(settings, secret, previous_binding, window, cx);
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
        self.persist_connection(settings, String::new(), None, window, cx);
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
        self.notice = "预设已填入，点击保存后生效。".into();
        cx.notify();
    }

    /// Commit the validated snapshot only after persistence succeeds.
    fn persist_connection(
        &mut self,
        settings: Settings,
        secret: String,
        previous_binding: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.saving = true;
        let from_form = self.settings_open;
        let previous = self.settings.clone();
        let saved = settings.clone();
        let task = cx.background_executor().spawn(async move {
            // Commit the ordinary file first so a write failure never replaces a working key.
            settings::save(&saved)?;
            if saved.connection == ConnectionKind::Provider
                && !secret.is_empty()
                && let Err(error) = settings::save_key(&saved, &secret)
            {
                return match settings::save(&previous) {
                    Ok(()) => Err(error),
                    Err(rollback) => Err(format!("{error} 恢复原配置失败：{rollback}")),
                };
            }
            Ok(())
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
                        this.last_persisted_position = this.settings.window_position;
                        if !this.settings.remember_position {
                            this.native.set_remembered_position(None);
                        }
                        if from_form {
                            this.locale = crate::platform::interface_locale(this.settings.language);
                            this.refresh_language(window, cx);
                            this.dismiss(window, cx);
                        }
                        this.notice.clear();
                        this.sync_saved_position(cx);
                    }
                    Err(mut error) => {
                        this.sync_saved_position(cx);
                        if from_form
                            && this.desktop.active_binding() != previous_binding.as_deref()
                            && let Err(rollback) =
                                this.desktop.restore_hotkey(previous_binding.as_deref())
                        {
                            error.push_str(&format!(" 恢复原快捷键失败：{rollback}"));
                        }
                        this.notice = error;
                    }
                }
                // Finish any preference rollback before honoring a pending menu-bar quit.
                if std::mem::take(&mut this.quit_after_save) {
                    cx.quit();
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
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_user_resize(window);
        let running = self.session.active_key().is_some();
        let pending = self
            .draft_images
            .iter()
            .any(|image| image.prepared.is_none());
        use gpui_kit::assets::IconName as Glyph;
        use gpui_kit::component::button::ButtonCustomVariant;
        let locale = self.locale;
        let weak = cx.weak_entity();
        let mut root = div()
            .id("panel")
            .key_context("AssistantPanel")
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .p_4()
            .bg(rgb(0x121417))
            .text_color(rgb(0xf0f2f5))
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
            .on_action(cx.listener(|this, _: &Stop, _, cx| this.stop(cx)))
            .on_action(cx.listener(|this, _: &TogglePin, _, cx| this.toggle_pin(cx)));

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
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(locale.text("图片预览", "Image preview")),
                        )
                        .child(
                            chat_icon(
                                "close-preview",
                                Glyph::X,
                                locale.text("关闭预览（Esc）", "Close preview (Esc)"),
                            )
                            .on_click(cx.listener(|this, _, window, cx| this.dismiss(window, cx))),
                        ),
                )
                .child(
                    img(image)
                        .w_full()
                        .flex_1()
                        .min_h_0()
                        .object_fit(ObjectFit::Contain),
                )
                .child(resize_corner());
        }
        if self.settings_open {
            let locale = self.locale;
            let card = || {
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_3()
                    .rounded(px(12.))
                    .bg(rgb(0x1a1d22))
            };
            let field = |label: &'static str, entity: &Entity<InputState>| {
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().text_xs().text_color(rgb(0x9ba3af)).child(label))
                    .child(
                        Input::new(entity)
                            .small()
                            .disabled(self.saving)
                            .bg(rgb(0x121417))
                            .rounded(px(8.))
                            .font_family("Menlo"),
                    )
            };
            let selected = ButtonCustomVariant::new(cx)
                .color(rgb(0x242830).into())
                .foreground(rgb(0xf0f2f5).into())
                .hover(rgb(0x30353e).into())
                .active(rgb(0x30353e).into());
            let mint = ButtonCustomVariant::new(cx)
                .color(rgb(0x1e3936).into())
                .foreground(rgb(0x38d9b8).into())
                .hover(rgb(0x274941).into())
                .active(rgb(0x274941).into());
            let plain = ButtonCustomVariant::new(cx)
                .color(rgb(0x121417).into())
                .foreground(rgb(0x9ba3af).into())
                .hover(rgb(0x242830).into())
                .active(rgb(0x242830).into());
            let white = ButtonCustomVariant::new(cx)
                .color(rgb(0xf4f6f8).into())
                .foreground(rgb(0x121417).into())
                .hover(rgb(0xe0e4e8).into())
                .active(rgb(0xd5d9dd).into());
            let mut access = card()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(locale.text("模型接入", "Model access")),
                )
                .child(
                    div()
                        .flex()
                        .gap_1()
                        .p_1()
                        .rounded(px(8.))
                        .bg(rgb(0x121417))
                        .children(
                            [
                                (
                                    ConnectionKind::Codex,
                                    locale.text("本地 Codex", "Local Codex"),
                                    "connection-codex",
                                ),
                                (
                                    ConnectionKind::Provider,
                                    "API Provider",
                                    "connection-provider",
                                ),
                            ]
                            .into_iter()
                            .map(|(kind, label, id)| {
                                Button::new(id)
                                    .small()
                                    .flex_1()
                                    .label(label)
                                    .rounded(px(6.))
                                    .custom(if self.connection == kind {
                                        selected
                                    } else {
                                        plain
                                    })
                                    .when(!self.saving && !running, |button| {
                                        button.bg(rgb(if self.connection == kind {
                                            0x242830
                                        } else {
                                            0x121417
                                        }))
                                    })
                                    .disabled(self.saving || running)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.connection = kind;
                                        cx.notify();
                                    }))
                            }),
                        ),
                );
            if self.connection == ConnectionKind::Codex {
                access = access
                    .child(field(
                        locale.text("Codex 可执行文件", "Codex executable"),
                        &self.codex_path_input,
                    ))
                    .child(field(
                        locale.text("模型（可选）", "Model (optional)"),
                        &self.codex_model_input,
                    ));
            } else {
                let current_url = self.provider_url.read(cx).value();
                let endpoint = current_url.trim().trim_end_matches('/');
                let deepseek = matches!(
                    endpoint,
                    "https://api.deepseek.com" | "https://api.deepseek.com/v1"
                );
                let gemini = endpoint == settings::GEMINI_BASE_URL.trim_end_matches('/');
                let presets = [
                    (
                        "preset-deepseek",
                        "DeepSeek",
                        settings::DEEPSEEK_BASE_URL,
                        settings::DEEPSEEK_MODELS[0],
                        deepseek,
                    ),
                    (
                        "preset-gemini",
                        "Gemini",
                        settings::GEMINI_BASE_URL,
                        settings::GEMINI_MODELS[0],
                        gemini,
                    ),
                    (
                        "preset-custom",
                        locale.text("自定义", "Custom"),
                        "",
                        "",
                        !deepseek && !gemini,
                    ),
                ];
                access = access
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .children(presets.into_iter().map(|(id, name, url, model, active)| {
                                Button::new(id)
                                    .small()
                                    .rounded(px(16.))
                                    .label(name)
                                    .custom(if active { mint } else { plain })
                                    .when(!self.saving && !running, |button| {
                                        button.bg(rgb(if active { 0x1e3936 } else { 0x121417 }))
                                    })
                                    .disabled(running || self.saving)
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        if !active {
                                            this.preset_provider(url, model, window, cx);
                                        }
                                        if url.is_empty() {
                                            this.provider_url
                                                .update(cx, |input, cx| input.focus(window, cx));
                                        }
                                    }))
                            })),
                    )
                    .child(field(
                        locale.text("接口地址", "API endpoint"),
                        &self.provider_url,
                    ))
                    .child(field(locale.text("模型", "Model"), &self.provider_model))
                    .child(field(
                        locale.text("API Key · 系统钥匙串", "API key · macOS Keychain"),
                        &self.provider_key,
                    ));
            }
            return root
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            Button::new("close-settings")
                                .ghost()
                                .small()
                                .icon(IconName::ArrowLeft)
                                .accessibility_label(locale.text("返回会话", "Back to chat"))
                                .tooltip(locale.text("返回会话", "Back to chat"))
                                .disabled(self.saving)
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.dismiss(window, cx)),
                                ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(locale.text("设置", "Settings")),
                        )
                        .child(
                            div()
                                .text_xs()
                                .px_2()
                                .py_1()
                                .rounded(px(5.))
                                .bg(rgb(0x242830))
                                .text_color(rgb(0x9ba3af))
                                .child("Esc"),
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
                        .child(access)
                        .child(
                            card()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(locale.text("通用", "General")),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .justify_between()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(0x9ba3af))
                                                .child(locale.text("呼出面板", "Global shortcut")),
                                        )
                                        .child(
                                            div().w(px(190.)).max_w_full().child(
                                                Input::new(&self.hotkey_input)
                                                    .small()
                                                    .disabled(self.saving)
                                                    .bg(rgb(0x121417))
                                                    .rounded(px(8.))
                                                    .font_family("Menlo"),
                                            ),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .items_center()
                                        .justify_between()
                                        .gap_2()
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(0x9ba3af))
                                                .child(locale.text("界面语言", "Language")),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .gap_1()
                                                .p_1()
                                                .rounded(px(8.))
                                                .bg(rgb(0x121417))
                                                .children(
                                                    [
                                                        (
                                                            "language-system",
                                                            settings::Language::System,
                                                            locale
                                                                .text("跟随系统", "Follow system"),
                                                        ),
                                                        (
                                                            "language-chinese",
                                                            settings::Language::Chinese,
                                                            "中文",
                                                        ),
                                                        (
                                                            "language-english",
                                                            settings::Language::English,
                                                            "English",
                                                        ),
                                                    ]
                                                    .into_iter()
                                                    .map(|(id, language, label)| {
                                                        let active = self.language == language;
                                                        Button::new(id)
                                                            .small()
                                                            .rounded(px(6.))
                                                            .label(label)
                                                            .custom(if active {
                                                                selected
                                                            } else {
                                                                plain
                                                            })
                                                            .when(!self.saving, |button| {
                                                                button.bg(rgb(if active {
                                                                    0x242830
                                                                } else {
                                                                    0x121417
                                                                }))
                                                            })
                                                            .disabled(self.saving)
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    this.language = language;
                                                                    cx.notify();
                                                                },
                                                            ))
                                                    }),
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .items_center()
                                        .justify_between()
                                        .gap_2()
                                        .child(div().text_xs().text_color(rgb(0x9ba3af)).child(
                                            locale.text("记住窗口位置", "Remember position"),
                                        ))
                                        .child(
                                            div()
                                                .flex()
                                                .gap_1()
                                                .p_1()
                                                .rounded(px(8.))
                                                .bg(rgb(0x121417))
                                                .children(
                                                    [
                                                        (
                                                            "remember-position-on",
                                                            true,
                                                            locale.text("开启", "On"),
                                                        ),
                                                        (
                                                            "remember-position-off",
                                                            false,
                                                            locale.text("关闭", "Off"),
                                                        ),
                                                    ]
                                                    .into_iter()
                                                    .map(|(id, enabled, label)| {
                                                        let active =
                                                            self.remember_position == enabled;
                                                        Button::new(id)
                                                            .small()
                                                            .rounded(px(6.))
                                                            .label(label)
                                                            .custom(if active {
                                                                selected
                                                            } else {
                                                                plain
                                                            })
                                                            .when(!self.saving, |button| {
                                                                button.bg(rgb(if active {
                                                                    0x242830
                                                                } else {
                                                                    0x121417
                                                                }))
                                                            })
                                                            .disabled(self.saving)
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    this.remember_position =
                                                                        enabled;
                                                                    cx.notify();
                                                                },
                                                            ))
                                                    }),
                                                ),
                                        ),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_shrink_0()
                        .gap_2()
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_xs()
                                .text_color(rgb(0xe5a93b))
                                .child(locale.message(&self.notice)),
                        )
                        .child(
                            Button::new("cancel-settings")
                                .flex_shrink_0()
                                .small()
                                .ghost()
                                .label(locale.text("取消", "Cancel"))
                                .disabled(self.saving)
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.dismiss(window, cx)),
                                ),
                        )
                        .child(
                            Button::new("save-settings")
                                .flex_shrink_0()
                                .small()
                                .rounded(px(16.))
                                .custom(white)
                                .when(!self.saving && !running, |button| {
                                    // GPUI Kit tints custom idle fills toward transparency.
                                    button.bg(rgb(0xf4f6f8)).text_color(rgb(0x121417))
                                })
                                .label(if self.saving {
                                    locale.text("保存中…", "Saving…")
                                } else {
                                    locale.text("保存", "Save")
                                })
                                .disabled(self.saving || running)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.save_settings(window, cx)
                                })),
                        ),
                )
                .child(resize_corner());
        }
        let menu_owner = cx.weak_entity();
        let focus_owner = menu_owner.clone();
        let current_model = match self.settings.connection {
            ConnectionKind::Codex => self.settings.codex_model.clone(),
            ConnectionKind::Provider => self.settings.model.clone(),
        };
        let choices = self.settings.model_choices();
        let default_model = locale.text("Codex 默认模型", "Codex default");
        let viewport_w = window.viewport_size().width;
        let picker_max_w = (viewport_w - px(180.)).clamp(px(120.), px(340.));
        let picker = Button::new("model-picker")
            .ghost()
            .small()
            .min_w_0()
            .rounded(px(14.))
            .bg(rgb(0x242830))
            .text_color(rgb(0xf0f2f5))
            .text_size(px(12.))
            .font_family("Menlo")
            .h(px(28.))
            .max_w(picker_max_w)
            .icon(gpui_kit::component::Icon::new(Glyph::Dot).text_color(rgb(0x38d9b8)))
            .label(if current_model.is_empty() {
                default_model.into()
            } else {
                current_model.clone()
            })
            .dropdown_caret(true)
            .accessibility_label(locale.text("选择模型", "Choose model"))
            .disabled(running || self.saving)
            .dropdown_menu_with_anchor(Anchor::BottomLeft, move |mut menu, window, _| {
                // Keep the panel header and bottom toolbar clear, even on a small display.
                let available = (window.viewport_size().height - px(96.)).clamp(px(46.), px(360.));
                let max_w = (window.viewport_size().width - px(48.)).clamp(px(220.), px(360.));
                let min_w = px(224.).min(max_w);
                // The heading, divider, and menu padding occupy about 44 pt in addition to the rows.
                let needs_scroll = px(44. + (choices.len() + 1) as f32 * 34.) > available;
                menu = menu
                    .min_w(min_w)
                    .max_w(max_w)
                    .max_h(available)
                    .scrollable(needs_scroll)
                    .check_side(gpui_kit::component::Side::Left)
                    .label(locale.text("模型", "Models"));
                for model in &choices {
                    let owner = menu_owner.clone();
                    let selected = model.clone();
                    let checked = model == &current_model;
                    let name: SharedString = if model.is_empty() {
                        default_model.into()
                    } else {
                        model.clone().into()
                    };
                    let mut row = PopupMenuItem::element(move |_, _| {
                        div()
                            .id("model-title")
                            .aria_label(name.clone())
                            .flex()
                            .items_center()
                            .h(px(32.))
                            .min_w_0()
                            .flex_1()
                            .font_family("Menlo")
                            .text_size(px(13.))
                            .font_weight(FontWeight::NORMAL)
                            .child(div().truncate().child(name.clone()))
                    })
                    .checked(checked);
                    if checked {
                        row = row.icon(
                            gpui_kit::component::Icon::new(Glyph::Check).text_color(rgb(0x38d9b8)),
                        );
                    }
                    menu = menu.item(row.on_click(move |_, window, cx| {
                        let _ =
                            owner.update(cx, |this, cx| this.select_model(&selected, window, cx));
                    }));
                }
                let owner = menu_owner.clone();
                menu.separator().item(
                    PopupMenuItem::element(move |_, _| {
                        div()
                            .id("custom-model-title")
                            .aria_label(locale.text("自定义…", "Custom…"))
                            .h(px(32.))
                            .flex()
                            .items_center()
                            .text_size(px(13.))
                            .child(locale.text("自定义…", "Custom…"))
                    })
                    .icon(Glyph::SlidersHorizontal)
                    .on_click(move |_, window, cx| {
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
                    }),
                )
            })
            .on_open_change(move |open, window, cx| {
                if !open {
                    let _ = focus_owner.update(cx, |this, cx| {
                        if !this.settings_open && this.preview.is_none() {
                            this.input.update(cx, |input, cx| input.focus(window, cx));
                        }
                    });
                }
            });
        let has_turns = self.session.current_run().is_some();
        let compact = !(self.answers_expanded && has_turns);
        let short = window.viewport_size().height < px(ATTACHMENT_HEIGHT)
            && (!compact || !self.draft_images.is_empty());
        let tile_size = px(if short { 32. } else { 56. });
        if self.short_input != short {
            self.short_input = short;
            self.input.update(cx, |input, cx| {
                input.set_rows(if short { 1 } else { 3 }, cx)
            });
        }
        if short {
            root = root.py_2().gap_1();
        }
        let pin_button = if self.pinned {
            let mint = ButtonCustomVariant::new(cx)
                .color(rgb(0x1e3936).into())
                .foreground(rgb(0x38d9b8).into())
                .hover(rgb(0x274941).into())
                .active(rgb(0x274941).into());
            Button::new("toggle-pin")
                .small()
                .size(px(28.))
                .rounded(px(8.))
                .icon(Glyph::Pin)
                .custom(mint)
                .bg(rgb(0x1e3936))
                .text_color(rgb(0x38d9b8))
                .tooltip(locale.text("取消固定悬浮（⌘⇧P）", "Unpin window (⌘⇧P)"))
                .accessibility_label(locale.text("取消固定悬浮", "Unpin window"))
        } else {
            chat_icon(
                "toggle-pin",
                Glyph::Pin,
                locale.text("固定悬浮（⌘⇧P）", "Pin on top (⌘⇧P)"),
            )
        }
        .on_click(cx.listener(|this, _, _, cx| this.toggle_pin(cx)));
        root = root.child(
            div()
                .h(px(32.))
                .w_full()
                .min_w_0()
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .id("drag-handle")
                        .cursor_move()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .flex()
                        .items_center()
                        .gap_2()
                        .on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
                        .child(img(self.brand.clone()).size(px(16.)).flex_shrink_0())
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("lvsoso"),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .px_1p5()
                                .py(px(2.))
                                .rounded_full()
                                .bg(rgb(0x242830))
                                .text_size(px(11.))
                                .text_color(rgb(0x9ba3af))
                                .child(locale.text("临时", "Temporary")),
                        )
                        .when(self.pinned, |row| {
                            row.child(
                                div()
                                    .flex_shrink_0()
                                    .px_1p5()
                                    .py(px(2.))
                                    .rounded_full()
                                    .bg(rgb(0x1e3936))
                                    .text_size(px(11.))
                                    .text_color(rgb(0x38d9b8))
                                    .child(locale.text("已固定", "Pinned")),
                            )
                        }),
                )
                .child(
                    div()
                        .flex()
                        .flex_shrink_0()
                        .items_center()
                        .gap_1()
                        .child(pin_button)
                        .when(has_turns, |row| {
                            let (icon, label) = if self.answers_expanded {
                                (
                                    Glyph::ChevronUp,
                                    locale.text("收起回答", "Collapse conversation"),
                                )
                            } else {
                                (
                                    Glyph::ChevronDown,
                                    locale.text("展开回答", "Expand conversation"),
                                )
                            };
                            row.child(
                                chat_icon("toggle-answers", icon, label)
                                    .aria_expanded(self.answers_expanded)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.answers_expanded = !this.answers_expanded;
                                        this.resize(window, cx);
                                        cx.notify();
                                    })),
                            )
                        })
                        .child(
                            chat_icon(
                                "new-session",
                                Glyph::SquarePen,
                                locale.text("新问题", "New chat"),
                            )
                            .on_click(
                                cx.listener(|this, _, window, cx| this.new_session(window, cx)),
                            ),
                        )
                        .child(
                            chat_icon("settings", Glyph::Settings, locale.text("设置", "Settings"))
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
        if !compact {
            root = root.child(
                div()
                    .id("responses")
                    .w_full()
                    .min_w_0()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .children(
                        self.session
                            .runs()
                            .iter()
                            .map(|run| self.render_turn(run, cx)),
                    ),
            );
        }
        let mut composer = div()
            .id("composer")
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_2()
            .when(!compact, |card| card.flex_shrink_0())
            .when(compact, |card| card.flex_1().min_h_0())
            .rounded(px(12.))
            .border_1()
            .border_color(rgb(0x2a2f38))
            .when(
                self.input.read(cx).focus_handle(cx).is_focused(window),
                |card| card.border_color(rgb(0x28554d)),
            )
            .px_3()
            .py_2p5()
            .when(short, |card| card.py_1().gap_1())
            .bg(rgb(0x1a1d22));
        if !self.draft_images.is_empty() {
            composer = composer.child(div().flex().flex_wrap().gap_2().flex_shrink_0().children(
                self.draft_images.iter().map(|attachment| {
                    let id = attachment.id;
                    let mut tile = div()
                        .size(tile_size)
                        .relative()
                        .overflow_hidden()
                        .rounded(px(8.))
                        .bg(rgb(0x242830));
                    if let Some(preview) = &attachment.preview {
                        tile = tile.child(
                            Button::new(("preview", id))
                                .ghost()
                                .size_full()
                                .p_0()
                                .tooltip(locale.text("预览图片", "Preview image"))
                                .accessibility_label(locale.text("预览图片", "Preview image"))
                                .child(
                                    img(preview.clone())
                                        .size(tile_size)
                                        .object_fit(ObjectFit::Cover),
                                )
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.preview = Some(id);
                                    this.input.update(cx, |input, cx| input.focus(window, cx));
                                    cx.notify();
                                })),
                        );
                    } else {
                        tile = tile.child(
                            div()
                                .size_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_xs()
                                .text_color(rgb(0x9ba3af))
                                .child(locale.text("读取中", "Loading")),
                        );
                    }
                    tile.child(
                        div().absolute().top(px(1.)).right(px(1.)).child(
                            chat_icon(
                                ("remove", id),
                                Glyph::X,
                                locale.text("移除图片", "Remove image"),
                            )
                            .xsmall()
                            .size(px(18.))
                            .rounded(px(9.))
                            .bg(rgb(0x121417))
                            .on_click(cx.listener(
                                move |this, _, window, cx| {
                                    this.draft_images.retain(|image| image.id != id);
                                    this.resize(window, cx);
                                    cx.notify();
                                },
                            )),
                        ),
                    )
                }),
            ));
        }
        if !self.notice.is_empty() {
            composer = composer.child(
                div()
                    .id("notice")
                    .max_h(px(36.))
                    .overflow_y_scroll()
                    .text_xs()
                    .text_color(rgb(0xe5a93b))
                    .child(locale.message(&self.notice)),
            );
        }
        let primary = if running {
            chat_icon(
                "stop",
                Glyph::Square,
                locale.text("停止回答", "Stop response"),
            )
            .bg(rgb(0xe5534b))
            .text_color(rgb(0x121417))
            .on_click(cx.listener(|this, _, _, cx| this.stop(cx)))
        } else {
            chat_icon("send", Glyph::ArrowUp, locale.text("发送", "Send"))
                .bg(rgb(0xf4f6f8))
                .text_color(rgb(0x121417))
                .disabled(pending || self.saving)
                .on_click(cx.listener(|this, _, window, cx| this.send(window, cx)))
        };
        let textarea = Textarea::new(&self.input)
            .appearance(false)
            .bordered(false)
            .aria_label(locale.text("问题", "Message"))
            .text_sm()
            .when(compact, |area| area.h(relative(1.)))
            .on_paste(move |item, window, cx| {
                weak.update(cx, |this, cx| this.paste(item, window, cx))
                    .unwrap_or(false)
            });
        composer = if compact {
            composer.child(div().flex_1().min_h_0().w_full().child(textarea))
        } else {
            composer.child(textarea)
        };
        root.child(
            composer.child(
                div()
                    .mt_auto()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .gap_1()
                            .child(picker)
                            .child(
                                chat_icon(
                                    "paste-image",
                                    Glyph::Paperclip,
                                    locale.text("粘贴剪贴板图片", "Paste image from clipboard"),
                                )
                                .flex_shrink_0()
                                .on_click(cx.listener(
                                    |this, _, window, cx| {
                                        let handled = cx
                                            .read_from_clipboard()
                                            .is_some_and(|item| this.paste(&item, window, cx));
                                        if !handled {
                                            this.notice =
                                                "剪贴板中没有图片。请先复制图片或截图。".into();
                                        }
                                        this.input.update(cx, |input, cx| input.focus(window, cx));
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                chat_icon(
                                    "voice",
                                    Glyph::Mic,
                                    locale.text("语音输入尚未开放", "Voice input is unavailable"),
                                )
                                .flex_shrink_0()
                                .text_color(rgb(0x646c79))
                                .disabled(true),
                            ),
                    )
                    .child(primary.flex_shrink_0().rounded(px(16.)).size(px(28.))),
            ),
        )
        .child(resize_corner())
    }
}

/// Quiet visual affordance in the outer corner margin; AppKit handles native corner drags.
fn resize_corner() -> Div {
    div().absolute().bottom(px(3.)).right(px(3.)).child(
        gpui_kit::component::Icon::new(gpui_kit::assets::IconName::ResizeCorner)
            .size(px(10.))
            .text_color(rgb(0x464e5b)),
    )
}

/// Render a keyboard-accessible icon action with the same label for hover and assistive tools.
fn chat_icon(
    id: impl Into<ElementId>,
    icon: gpui_kit::assets::IconName,
    label: &'static str,
) -> Button {
    Button::new(id)
        .ghost()
        .small()
        .size(px(28.))
        .rounded(px(8.))
        .icon(icon)
        .text_color(rgb(0x9ba3af))
        .tooltip(label)
        .accessibility_label(label)
}

impl Panel {
    /// Keep each answer and its actions bound to the request that produced it.
    fn render_turn(&self, run: &desktop_assistant::core::Run, cx: &Context<Self>) -> Div {
        use gpui_kit::assets::IconName as Glyph;
        let locale = self.locale;
        let id = run.key.request_id;
        let mut turn = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .gap_2();
        if run.retry_of.is_none() {
            let mut prompt = div()
                .max_w(relative(0.88))
                .min_w_0()
                .rounded(px(12.))
                .bg(rgb(0x242830))
                .p_3()
                .flex()
                .items_center()
                .gap_2()
                .text_size(px(13.));
            for block in &run.input {
                match block {
                    ContentBlock::Text(text) if !text.is_empty() => {
                        prompt = prompt.child(div().min_w_0().child(text.clone()));
                    }
                    ContentBlock::Image(id) => {
                        if let Some(image) = self
                            .sent_images
                            .iter()
                            .find(|a| a.id == *id)
                            .and_then(|a| a.preview.clone())
                        {
                            prompt = prompt.child(
                                img(image)
                                    .size(px(48.))
                                    .rounded(px(6.))
                                    .object_fit(ObjectFit::Cover),
                            );
                        }
                    }
                    _ => {}
                }
            }
            turn = turn.child(div().w_full().min_w_0().flex().justify_end().child(prompt));
        }
        let mut body = div().flex().flex_1().min_w_0().flex_col().gap_1();
        if run.retry_of.is_some() {
            body = body.child(
                div()
                    .text_xs()
                    .text_color(rgb(0x9ba3af))
                    .child(locale.text("重新回答", "Retry")),
            );
        }
        if !run.answer.is_empty() {
            body = body.child(
                TextView::markdown(("answer", id), run.answer.clone())
                    .selectable(true)
                    .text_sm()
                    .line_height(px(22.))
                    .style(
                        gpui_kit::component::text::TextViewStyle::default().code_block(
                            StyleRefinement::default().bg(rgb(0x0c1211)).rounded(px(8.)),
                        ),
                    )
                    .inline_code_style(
                        StyleRefinement::default()
                            .bg(rgb(0x242830))
                            .text_color(rgb(0x72ddc9)),
                    )
                    .code_block_actions(move |block, _, _| {
                        let code = block.code();
                        let offset = block.span.map_or(0, |span| span.start);
                        chat_icon(
                            ("copy-code", offset),
                            Glyph::Copy,
                            locale.text("复制代码", "Copy code"),
                        )
                        .xsmall()
                        .on_click(move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(code.to_string()));
                        })
                    }),
            );
        }
        let status = match run.status {
            RunStatus::Starting => Some((
                locale.text("等待回答", "Waiting for response").to_owned(),
                0x38d9b8,
            )),
            RunStatus::Streaming => {
                Some((locale.text("正在回答", "Generating").to_owned(), 0x38d9b8))
            }
            RunStatus::Cancelled => Some((locale.text("已停止", "Stopped").to_owned(), 0xe5a93b)),
            RunStatus::Failed => Some((
                run.error
                    .as_deref()
                    .map(|error| locale.message(error))
                    .unwrap_or_else(|| locale.text("请求失败", "Request failed").to_owned()),
                0xe5a93b,
            )),
            RunStatus::Completed => None,
        };
        if let Some((text, color)) = status {
            body = body.child(div().text_xs().text_color(rgb(color)).child(text));
        }
        let retryable = matches!(run.status, RunStatus::Cancelled | RunStatus::Failed)
            && self
                .session
                .current_run()
                .is_some_and(|last| last.key == run.key);
        if !run.answer.is_empty() || retryable {
            let key = run.key;
            body = body.child(
                div()
                    .flex()
                    .gap_1()
                    .when(!run.answer.is_empty(), |row| {
                        row.child(
                            chat_icon(
                                ("copy", id),
                                Glyph::Copy,
                                locale.text("复制此回答", "Copy response"),
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    if let Some(answer) =
                                        this.session.runs().iter().find(|r| r.key == key)
                                    {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            answer.answer.clone(),
                                        ));
                                    }
                                },
                            )),
                        )
                    })
                    .when(retryable, |row| {
                        row.child(
                            chat_icon(
                                ("retry", id),
                                Glyph::RotateCw,
                                locale.text("重试此回答", "Retry response"),
                            )
                            .on_click(cx.listener(|this, _, window, cx| this.retry(window, cx))),
                        )
                    }),
            );
        }
        turn.child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .gap_2()
                .items_start()
                .child(
                    div()
                        .size(px(20.))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .bg(rgb(0x17332f))
                        .child(img(self.brand.clone()).size(px(13.))),
                )
                .child(body),
        )
    }
}
