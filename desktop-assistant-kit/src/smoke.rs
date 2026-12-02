use std::{
    future::{Future, poll_fn},
    io::Cursor,
    panic::{AssertUnwindSafe, catch_unwind, resume_unwind},
    task::Poll,
    time::{Duration, Instant},
};

use desktop_assistant::core::{RunStatus, StreamEvent, StreamEventKind};
use global_hotkey::hotkey::HotKey;
use gpui_kit::{
    App, AsyncWindowContext, BackgroundExecutor, ClipboardEntry, ClipboardItem, Context, Entity,
    EntityInputHandler, ExternalPaths, Focusable, Image, ImageFormat, Task, Window,
};

use super::Panel;

const LIMIT: Duration = Duration::from_secs(3);
const DRAFT: &str = "合成中文草稿 👩🏽‍💻\n第二行，不是输入法验收";

#[derive(Default)]
struct Report {
    passed: usize,
    current: &'static str,
}

impl Report {
    fn begin(&mut self, name: &'static str) {
        self.current = name;
        println!("RUN  {name}");
    }

    fn pass(&mut self) {
        self.passed += 1;
        println!("PASS {}", self.current);
    }
}

/// Must be called on the GPUI main thread with the actual Panel window.
/// Await or retain the returned task; the native_smoke entry point awaits it,
/// removes the window (dropping Desktop), calls cx.quit, and exits 1 on failure.
pub fn run(panel: Entity<Panel>, window: &mut Window, cx: &mut App) -> Task<Result<(), String>> {
    window.spawn(cx, async move |cx| {
        println!("BOUNDARY real GPUI/AppKit window, internal methods, real background timers/decoding");
        println!("BOUNDARY synthetic marked text and PNG only; no system clipboard or settings I/O");
        println!("NOT COVERED human IME candidates/Enter/Esc routing, physical hotkey delivery, cross-app focus restoration, Spaces/fullscreen/multiple displays, pixel correctness, real screenshot paste");
        let mut report = Report::default();
        let mut checks = Box::pin(suite(&panel, cx, &mut report));
        // Catch each future poll so asynchronous assertions also yield exit 1.
        let result = poll_fn(|task_cx| {
            match catch_unwind(AssertUnwindSafe(|| checks.as_mut().poll(task_cx))) {
                Ok(Poll::Pending) => Poll::Pending,
                Ok(Poll::Ready(())) => Poll::Ready(Ok(())),
                Err(payload) => {
                    let message = payload.downcast_ref::<String>().cloned().or_else(|| {
                        payload.downcast_ref::<&str>().map(|text| (*text).to_owned())
                    });
                    Poll::Ready(Err(message.unwrap_or_else(|| "smoke assertion panicked".into())))
                }
            }
        })
        .await;
        drop(checks);
        let cleanup = cx.update(|window, cx| {
            panel.update(cx, |panel, cx| {
                panel.stop(cx);
                panel.native.hide(false);
                window.refresh();
            });
        });
        let result = result.and_then(|()| cleanup.map_err(|error| error.to_string()));
        match &result {
            Ok(()) => println!("SUMMARY {} passed, 0 failed; manual GUI acceptance remains unverified", report.passed),
            Err(error) => eprintln!("FAIL {}: {error}\nSUMMARY {} passed, 1 failed; remaining checks not run", report.current, report.passed),
        }
        result
    })
}

fn update<R>(
    panel: &Entity<Panel>,
    cx: &mut AsyncWindowContext,
    f: impl FnOnce(&mut Panel, &mut Window, &mut Context<Panel>) -> R,
) -> R {
    // Let GPUI finish its entity/window update before rethrowing a test assertion.
    let result = cx
        .update(|window, cx| {
            panel.update(cx, |panel, cx| {
                catch_unwind(AssertUnwindSafe(|| f(panel, window, cx)))
            })
        })
        .expect("smoke window disappeared");
    result.unwrap_or_else(|payload| resume_unwind(payload))
}

async fn within<T>(
    executor: &BackgroundExecutor,
    label: &str,
    future: impl Future<Output = T>,
) -> T {
    let mut future = Box::pin(future);
    let mut timeout = Box::pin(executor.timer(LIMIT));
    poll_fn(|cx| {
        if let Poll::Ready(value) = future.as_mut().poll(cx) {
            return Poll::Ready(value);
        }
        assert!(
            timeout.as_mut().poll(cx).is_pending(),
            "timed out after {LIMIT:?}: {label}"
        );
        Poll::Pending
    })
    .await
}

async fn wait_for(
    panel: &Entity<Panel>,
    cx: &mut AsyncWindowContext,
    label: &str,
    predicate: impl Fn(&Panel, &Window, &App) -> bool,
) {
    let deadline = Instant::now() + LIMIT;
    loop {
        if update(panel, cx, |panel, window, cx| predicate(panel, window, cx)) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "timed out after {LIMIT:?}: {label}"
        );
        cx.background_executor()
            .timer(Duration::from_millis(20))
            .await;
    }
}

async fn next_frame(cx: &mut AsyncWindowContext) {
    let (sender, receiver) = async_channel::bounded(1);
    cx.update(|window, _| {
        window.on_next_frame(move |_, _| {
            let _ = sender.try_send(());
        });
        window.refresh();
    })
    .expect("smoke window disappeared before frame");
    within(
        cx.background_executor(),
        "visible window frame",
        receiver.recv(),
    )
    .await
    .expect("frame callback dropped");
}

fn png_item() -> ClipboardItem {
    let pixels = image::RgbaImage::from_pixel(640, 400, image::Rgba([250, 20, 10, 255]));
    let mut bytes = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(pixels)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .expect("encode synthetic in-memory PNG");
    ClipboardItem::new_image(&Image::from_bytes(ImageFormat::Png, bytes.into_inner()))
}

async fn suite(panel: &Entity<Panel>, cx: &mut AsyncWindowContext, report: &mut Report) {
    report.begin("Panel::show: native visibility and GPUI input focus (not OS typing acceptance)");
    update(panel, cx, |panel, window, cx| {
        assert!(!panel.native.is_visible(), "window must start hidden");
        panel.show(window, cx);
    });
    next_frame(cx).await;
    wait_for(panel, cx, "show and input focus", |panel, window, cx| {
        panel.native.is_visible() && panel.input.read(cx).focus_handle(cx).is_focused(window)
    })
    .await;
    report.pass();

    report.begin("Chinese/emoji draft survives hide/show in the same session and window");
    let session_id = update(panel, cx, |panel, window, cx| {
        panel
            .input
            .update(cx, |input, cx| input.set_value(DRAFT, window, cx));
        let session_id = panel.session.session_id();
        panel.dismiss(window, cx);
        assert!(!panel.native.is_visible());
        assert_eq!(panel.input.read(cx).value().to_string(), DRAFT);
        session_id
    });
    cx.background_executor()
        .timer(Duration::from_millis(30))
        .await;
    update(panel, cx, |panel, window, cx| {
        panel.show(window, cx);
        assert_eq!(panel.session.session_id(), session_id);
        assert_eq!(panel.input.read(cx).value().to_string(), DRAFT);
        assert!(panel.input.read(cx).focus_handle(cx).is_focused(window));
    });
    next_frame(cx).await;
    report.pass();

    report.begin("native resize updates the GPUI viewport before rendering");
    update(panel, cx, |panel, window, cx| {
        panel.settings_open = true;
        panel.resize(window, cx);
    });
    next_frame(cx).await;
    update(panel, cx, |panel, window, cx| {
        assert_eq!(window.viewport_size().height, gpui_kit::px(548.));
        panel.settings_open = false;
        panel.resize(window, cx);
    });
    next_frame(cx).await;
    report.pass();

    report.begin("synthetic marked-text guard: send/dismiss neither submit nor hide");
    update(panel, cx, |panel, window, cx| {
        panel.input.update(cx, |input, cx| {
            input.replace_and_mark_text_in_range(Some(0..0), "拼音", Some(2..2), window, cx);
        });
        assert!(panel.composing(window, cx));
        let marked = panel.input.read(cx).value().to_string();
        panel.send(window, cx);
        panel.dismiss(window, cx);
        assert!(panel.native.is_visible());
        assert!(panel.session.runs().is_empty());
        assert!(panel.stream_task.is_none());
        assert_eq!(panel.input.read(cx).value().to_string(), marked);
        assert!(panel.composing(window, cx));
    });
    report.pass();

    report.begin("unmark then Panel::send receives actual simulator increments");
    let first = update(panel, cx, |panel, window, cx| {
        panel
            .input
            .update(cx, |input, cx| input.unmark_text(window, cx));
        assert!(!panel.composing(window, cx));
        panel.send(window, cx);
        assert!(panel.input.read(cx).value().is_empty());
        assert!(panel.stream_task.is_some());
        panel.session.active_key().expect("request started")
    });
    wait_for(
        panel,
        cx,
        "two real background increments",
        |panel, _, _| {
            panel
                .session
                .current_run()
                .is_some_and(|run| run.key == first && run.answer.chars().count() >= 2)
        },
    )
    .await;
    report.pass();

    report.begin("hiding does not cancel: actual answer grows while native window stays hidden");
    let hidden_length = update(panel, cx, |panel, window, cx| {
        panel.dismiss(window, cx);
        assert!(!panel.native.is_visible());
        assert_eq!(panel.session.active_key(), Some(first));
        panel.session.current_run().unwrap().answer.len()
    });
    wait_for(
        panel,
        cx,
        "background progress while hidden",
        |panel, _, _| panel.session.current_run().unwrap().answer.len() > hidden_length,
    )
    .await;
    update(panel, cx, |panel, window, cx| {
        assert!(!panel.native.is_visible(), "stream must not reopen window");
        panel.show(window, cx);
        assert_eq!(panel.session.session_id(), session_id);
        assert_eq!(panel.session.active_key(), Some(first));
    });
    report.pass();

    report.begin("Panel::stop retains partial answer unchanged for 200 ms");
    let stopped = update(panel, cx, |panel, _, cx| {
        panel.stop(cx);
        assert!(panel.stream_task.is_none());
        assert_eq!(panel.session.active_key(), None);
        let run = panel.session.current_run().unwrap().clone();
        assert!(!run.answer.is_empty());
        assert_eq!(run.status, RunStatus::Cancelled);
        run
    });
    cx.background_executor()
        .timer(Duration::from_millis(200))
        .await;
    update(panel, cx, |panel, _, _| {
        assert_eq!(panel.session.current_run(), Some(&stopped))
    });
    report.pass();

    report
        .begin("cancelling settings discards edits and restores the conversation and input focus");
    update(panel, cx, |panel, window, cx| {
        panel
            .input
            .update(cx, |input, cx| input.set_value(DRAFT, window, cx));
        panel.settings_open = true;
        panel.show(window, cx);
        assert!(
            panel
                .hotkey_input
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
        );
        assert_eq!(window.viewport_size().height, gpui_kit::px(548.));
        panel.language = desktop_assistant::settings::Language::English;
        panel.connection = super::ConnectionKind::Provider;
        panel
            .provider_model
            .update(cx, |input, cx| input.set_value("unsaved-model", window, cx));
        panel
            .provider_key
            .update(cx, |input, cx| input.set_value("example-only", window, cx));
        panel
            .hotkey_input
            .update(cx, |input, cx| input.set_value("Control+F16", window, cx));
    });
    next_frame(cx).await;
    update(panel, cx, |_, window, cx| {
        window.dispatch_action(Box::new(super::Dismiss), cx);
    });
    next_frame(cx).await;
    update(panel, cx, |panel, window, cx| {
        assert!(!panel.settings_open);
        assert!(panel.native.is_visible());
        assert_eq!(panel.input.read(cx).value().to_string(), DRAFT);
        assert_eq!(panel.connection, panel.settings.connection);
        assert_eq!(panel.language, panel.settings.language);
        assert_eq!(
            panel.locale,
            crate::platform::interface_locale(panel.settings.language)
        );
        assert_eq!(
            panel.provider_model.read(cx).value().as_ref(),
            panel.settings.model
        );
        assert_eq!(
            panel.hotkey_input.read(cx).value().as_ref(),
            panel.settings.hotkey
        );
        assert!(panel.provider_key.read(cx).value().is_empty());
        assert_eq!(panel.session.current_run(), Some(&stopped));
        assert_eq!(window.viewport_size().height, gpui_kit::px(620.));
        assert!(panel.input.read(cx).focus_handle(cx).is_focused(window));
    });
    report.pass();

    report.begin("second real request has a new ID and rejects injected old delta/completion");
    let second = update(panel, cx, |panel, window, cx| {
        panel.input.update(cx, |input, cx| {
            input.set_value("第二个合成请求", window, cx)
        });
        panel.send(window, cx);
        let second = panel.session.active_key().unwrap();
        assert_eq!(second.session_id, first.session_id);
        assert_ne!(second.request_id, first.request_id);
        let before = panel.session.runs().to_vec();
        for kind in [
            StreamEventKind::Delta("stale smoke delta".into()),
            StreamEventKind::Completed,
        ] {
            assert!(!panel.session.apply(StreamEvent { key: first, kind }));
        }
        assert_eq!(panel.session.runs(), before.as_slice());
        second
    });
    wait_for(
        panel,
        cx,
        "new request real background increment",
        |panel, _, _| {
            panel
                .session
                .current_run()
                .is_some_and(|run| run.key == second && !run.answer.is_empty())
        },
    )
    .await;
    update(panel, cx, |panel, _, _| {
        assert_eq!(panel.session.runs()[0], stopped)
    });
    report.pass();

    report.begin(
        "Panel::new_session cancels producer and clears runs/draft; old events stay rejected",
    );
    let fresh_session = update(panel, cx, |panel, window, cx| {
        panel
            .input
            .update(cx, |input, cx| input.set_value("待清理草稿", window, cx));
        panel.send(window, cx); // Active request is not replaced; produces a notice.
        assert!(!panel.notice.is_empty());
        panel.settings_open = true;
        panel.new_session(window, cx);
        assert!(!panel.settings_open);
        assert!(panel.input.read(cx).focus_handle(cx).is_focused(window));
        assert_ne!(panel.session.session_id(), second.session_id);
        assert!(panel.stream_task.is_none());
        assert!(panel.session.active_key().is_none());
        assert!(panel.session.runs().is_empty());
        assert!(panel.input.read(cx).value().is_empty());
        assert!(panel.notice.is_empty());
        assert!(!panel.session.apply(StreamEvent {
            key: second,
            kind: StreamEventKind::Completed
        }));
        panel.session.session_id()
    });
    cx.background_executor()
        .timer(Duration::from_millis(200))
        .await;
    update(panel, cx, |panel, _, _| {
        assert_eq!(panel.session.session_id(), fresh_session);
        assert!(panel.session.runs().is_empty());
    });
    report.pass();

    report.begin("direct synthetic PNG paste: async decode, preview, dimensions; never auto-send");
    let item = png_item();
    let image_id = update(panel, cx, |panel, window, cx| {
        assert!(panel.paste(&item, window, cx));
        assert_eq!(panel.draft_images.len(), 1);
        assert!(panel.draft_images[0].prepared.is_none());
        assert!(panel.draft_images[0].task.is_some());
        panel.send(window, cx);
        assert!(
            panel.session.runs().is_empty(),
            "pending image must block send"
        );
        assert!(panel.notice.contains("图片仍在处理"));
        panel.draft_images[0].id
    });
    wait_for(panel, cx, "PNG decode and preview", |panel, _, _| {
        panel
            .draft_images
            .first()
            .is_some_and(|image| image.prepared.is_some() && image.preview.is_some())
    })
    .await;
    update(panel, cx, |panel, window, cx| {
        let attachment = &panel.draft_images[0];
        assert_eq!(attachment.id, image_id);
        assert!(attachment.task.is_none());
        let image = attachment.prepared.as_ref().unwrap();
        assert_eq!((image.width, image.height), (640, 400));
        assert_eq!(image.mime, "image/png");
        assert_eq!(image.thumbnail.dimensions(), (480, 300));
        assert_eq!(image.thumbnail.get_pixel(0, 0).0, [10, 20, 250, 255]);
        assert!(panel.session.runs().is_empty());
        panel.settings_open = true;
        panel.preview = Some(image_id); // Synthetic preview selection, not a mouse click.
        panel.show(window, cx);
    });
    next_frame(cx).await;
    update(panel, cx, |_, window, cx| {
        window.dispatch_action(Box::new(super::Dismiss), cx);
    });
    next_frame(cx).await;
    update(panel, cx, |panel, window, cx| {
        assert!(panel.preview.is_none());
        assert!(
            panel.settings_open,
            "closing preview must retain settings state"
        );
        assert!(
            panel.native.is_visible(),
            "dismiss must close preview before panel"
        );
        panel.dismiss(window, cx);
        assert!(!panel.settings_open);
        assert!(panel.native.is_visible());
    });
    report.pass();

    report.begin(
        "pending-image removal rejects its actual late decode callback (retained test task)",
    );
    let removed_task = update(panel, cx, |panel, window, cx| {
        assert!(panel.paste(&item, window, cx));
        let attachment = panel.draft_images.last_mut().unwrap();
        let removed = attachment.id;
        assert!(attachment.prepared.is_none());
        // Keep the real completion alive intentionally, exercising the ID guard
        // in addition to the production remove button's normal task cancellation.
        let task = attachment.task.take().unwrap();
        panel.draft_images.retain(|image| image.id != removed);
        panel.resize(window, cx);
        cx.notify();
        task
    });
    within(
        cx.background_executor(),
        "removed-image completion",
        removed_task,
    )
    .await;
    update(panel, cx, |panel, _, _| {
        assert_eq!(panel.session.session_id(), fresh_session);
        assert_eq!(panel.draft_images.len(), 1);
        assert_eq!(panel.draft_images[0].id, image_id);
    });
    report.pass();

    report.begin("ExternalPaths is rejected with guidance without reading a file");
    update(panel, cx, |panel, window, cx| {
        let mut paths = ExternalPaths::default();
        paths.0.push("/synthetic-smoke/no-file-is-read.png".into());
        assert!(panel.paste(&ClipboardEntry::ExternalPaths(paths).into(), window, cx));
        assert!(panel.notice.contains("暂不读取文件路径"));
        assert_eq!(panel.draft_images.len(), 1);
        assert_eq!(panel.draft_images[0].id, image_id);
    });
    report.pass();

    report.begin(
        "P1 refuses image submission; new_session clears preview/pending images and rejects actual old-session decode completion",
    );
    let image_session_id = update(panel, cx, |panel, window, cx| {
        panel.send(window, cx);
        assert_eq!(panel.draft_images.len(), 1);
        assert!(panel.sent_images.is_empty());
        assert!(panel.session.runs().is_empty());
        assert!(panel.notice.contains("P1 暂仅支持文字"));
        panel.session.session_id()
    });
    let (cleared_task, new_session) = update(panel, cx, |panel, window, cx| {
        assert!(panel.paste(&item, window, cx));
        let attachment = panel.draft_images.last_mut().unwrap();
        assert!(attachment.prepared.is_none());
        let task = attachment.task.take().unwrap();
        panel.preview = Some(attachment.id);
        panel.input.update(cx, |input, cx| {
            input.set_value("带图片的旧草稿", window, cx)
        });
        panel.new_session(window, cx);
        assert!(panel.stream_task.is_none());
        assert!(panel.draft_images.is_empty());
        assert!(panel.sent_images.is_empty());
        assert!(panel.preview.is_none());
        assert!(panel.notice.is_empty());
        assert!(panel.input.read(cx).value().is_empty());
        assert!(panel.session.runs().is_empty());
        assert_ne!(panel.session.session_id(), image_session_id);
        (task, panel.session.session_id())
    });
    within(
        cx.background_executor(),
        "old-session image completion",
        cleared_task,
    )
    .await;
    cx.background_executor()
        .timer(Duration::from_millis(200))
        .await;
    update(panel, cx, |panel, _, _| {
        assert_eq!(panel.session.session_id(), new_session);
        assert!(panel.draft_images.is_empty());
        assert!(panel.sent_images.is_empty());
        assert!(panel.session.runs().is_empty());
    });
    report.pass();

    report.begin("native hotkey conflict preserves old registration; replacement releases old key (no keypress)");
    update(panel, cx, hotkeys);
    report.pass();

    report.begin(
        "Panel::retry keeps one question across attempts, preserves partial answers and drafts",
    );
    let retried = update(panel, cx, |panel, window, cx| {
        panel.new_session(window, cx);
        panel
            .input
            .update(cx, |input, cx| input.set_value("重试回归问题", window, cx));
        panel.send(window, cx);
        let first = panel.session.active_key().unwrap();
        panel.stop(cx);
        panel.retry(window, cx);
        let run = panel.session.current_run().unwrap();
        assert_ne!(run.key, first);
        assert_eq!(
            run.retry_of,
            Some(first),
            "retry must belong to the original question"
        );
        assert_eq!(
            panel
                .session
                .runs()
                .iter()
                .filter(|run| run.retry_of.is_none())
                .count(),
            1
        );
        run.key
    });
    wait_for(panel, cx, "retried stream text", |panel, _, _| {
        panel
            .session
            .current_run()
            .is_some_and(|run| run.key == retried && !run.answer.is_empty())
    })
    .await;
    update(panel, cx, |panel, window, cx| {
        panel.stop(cx);
        let partial = panel.session.current_run().unwrap().clone();
        panel
            .input
            .update(cx, |input, cx| input.set_value(DRAFT, window, cx));
        panel.retry(window, cx);
        assert_eq!(panel.input.read(cx).value().to_string(), DRAFT);
        assert_eq!(panel.session.current_run(), Some(&partial));
        panel
            .input
            .update(cx, |input, cx| input.set_value("", window, cx));
        panel.retry(window, cx);
        assert_eq!(panel.session.current_run().unwrap().retry_of, Some(retried));
        assert_eq!(panel.session.runs()[1], partial);
        assert_eq!(
            panel
                .session
                .runs()
                .iter()
                .filter(|run| run.retry_of.is_none())
                .count(),
            1
        );
        assert!(!panel.session.apply(StreamEvent {
            key: retried,
            kind: StreamEventKind::Delta("late".into())
        }));
        panel.stop(cx);
    });
    next_frame(cx).await;
    report.pass();

    report.begin(
        "provider presets do not save or carry typed credentials; busy model switches are rejected",
    );
    update(panel, cx, |panel, window, cx| {
        use desktop_assistant::settings::{self, ConnectionKind};
        panel.new_session(window, cx);
        let original = panel.settings.clone();
        panel
            .provider_key
            .update(cx, |input, cx| input.set_value("synthetic-key", window, cx));
        panel.preset_provider(
            settings::GEMINI_BASE_URL,
            settings::GEMINI_MODELS[0],
            window,
            cx,
        );
        assert_eq!(panel.settings, original);
        assert!(!panel.saving);
        assert!(panel.provider_key.read(cx).value().is_empty());
        assert_eq!(
            panel.provider_url.read(cx).value().as_str(),
            settings::GEMINI_BASE_URL
        );
        assert_eq!(
            panel.provider_model.read(cx).value().as_str(),
            settings::GEMINI_MODELS[0]
        );

        panel.settings.connection = ConnectionKind::Provider;
        let before = panel.settings.clone();
        panel
            .session
            .start(vec![super::ContentBlock::Text("合成请求".into())])
            .unwrap();
        panel.select_model(settings::DEEPSEEK_MODELS[1], window, cx);
        assert_eq!(panel.settings, before);
        assert!(!panel.saving);
        assert!(panel.notice.contains("等待"));
        panel.stop(cx);
        panel.saving = true;
        panel.select_model(settings::DEEPSEEK_MODELS[1], window, cx);
        assert_eq!(panel.settings, before);
        panel.saving = false;
        panel.select_model("", window, cx);
        assert_eq!(panel.settings, before);
        assert!(!panel.saving);
        assert!(panel.notice.contains("模型名称"));
        panel.settings = original;
        panel.new_session(window, cx);
    });
    next_frame(cx).await;
    report.pass();

    report.begin("long drafts keep a fixed input viewport above the bottom controls");
    let short_bounds = update(panel, cx, |panel, _, cx| {
        panel.input.read(cx).input_bounds()
    });
    update(panel, cx, |panel, window, cx| {
        panel.input.update(cx, |input, cx| {
            input.set_value("合成多行草稿\n".repeat(30), window, cx)
        });
        cx.notify();
    });
    next_frame(cx).await;
    next_frame(cx).await;
    update(panel, cx, |panel, window, cx| {
        let bounds = panel.input.read(cx).input_bounds();
        assert!(bounds.size.height > gpui_kit::px(0.));
        assert_eq!(bounds.size.height, short_bounds.size.height);
        assert!(
            bounds.origin.y + bounds.size.height + gpui_kit::px(40.)
                <= window.viewport_size().height
        );
        panel.new_session(window, cx);
    });
    report.pass();

    report.begin(
        "pinned panel stays visible on Esc and deactivation while keeping position and subview dismiss",
    );
    update(panel, cx, |panel, window, cx| {
        assert!(!panel.pinned);
        assert!(panel.native.is_visible());
        panel.toggle_pin(cx);
        assert!(panel.pinned);
        panel.dismiss(window, cx);
        assert!(
            panel.native.is_visible(),
            "Esc in chat must not hide a pinned panel"
        );
        panel.handle_deactivation(false, cx);
        assert!(
            panel.native.is_visible(),
            "focus loss must not hide a pinned panel"
        );
        // Subviews such as settings still dismiss normally while pinned.
        panel.settings_open = true;
        panel.resize(window, cx);
        panel.dismiss(window, cx);
        assert!(!panel.settings_open);
        assert!(panel.native.is_visible());
        // Re-showing an already visible pinned panel must keep its current position.
        let (x, y) = panel.native.frame_origin();
        let moved = (x + 24.0, y);
        panel.native.set_frame_origin_for_test(moved.0, moved.1);
        let placed = panel.native.frame_origin();
        panel.show(window, cx);
        let after = panel.native.frame_origin();
        assert!(
            (after.0 - placed.0).abs() <= 1.0 && (after.1 - placed.1).abs() <= 1.0,
            "pinned visible panel must not jump position on show: before={placed:?}, after={after:?}"
        );
        // Unpinning restores normal Esc hide behavior.
        panel.toggle_pin(cx);
        assert!(!panel.pinned);
        panel.dismiss(window, cx);
        assert!(!panel.native.is_visible());
        panel.show(window, cx);
    });
    next_frame(cx).await;
    report.pass();

    report.begin(
        "native resizable style keeps traffic lights hidden and preserves user corner resize across modes",
    );
    let compact_input_h = update(panel, cx, |panel, _, cx| {
        assert!(
            panel.native.is_resizable_native(),
            "native NSWindow must carry NSWindowStyleMask::Resizable"
        );
        assert!(
            panel.native.standard_buttons_hidden(),
            "traffic lights must remain hidden when Resizable is enabled"
        );
        panel.input.read(cx).input_bounds().size.height
    });
    // Simulate a user dragging the corner larger in compact mode.
    update(panel, cx, |panel, window, cx| {
        panel.native.set_size(720.0, 360.0, 1.0, 1.0);
        window.bounds_changed(cx);
        cx.notify();
    });
    next_frame(cx).await;
    next_frame(cx).await;
    update(panel, cx, |panel, window, cx| {
        assert_eq!(window.viewport_size().width, gpui_kit::px(720.));
        assert_eq!(window.viewport_size().height, gpui_kit::px(360.));
        assert_eq!(panel.custom_width, Some(720.));
        assert_eq!(panel.custom_compact_height, Some(360.));
        let tall_input_h = panel.input.read(cx).input_bounds().size.height;
        assert!(
            tall_input_h > compact_input_h,
            "growing compact window should expand textarea height: {tall_input_h:?} <= {compact_input_h:?}"
        );
        // Opening settings preserves the user's custom width.
        panel.settings_open = true;
        panel.resize(window, cx);
        assert_eq!(window.viewport_size().width, gpui_kit::px(720.));
        assert_eq!(window.viewport_size().height, gpui_kit::px(548.));
        // Returning to compact mode restores the user's custom compact height.
        panel.dismiss(window, cx);
        assert_eq!(window.viewport_size().width, gpui_kit::px(720.));
        assert_eq!(window.viewport_size().height, gpui_kit::px(360.));
        // Shrinking to minimum size keeps the composer input above the bottom toolbar.
        panel.native.set_size(
            super::MIN_PANEL_WIDTH.into(),
            super::MIN_PANEL_HEIGHT.into(),
            1.0,
            1.0,
        );
        window.bounds_changed(cx);
        cx.notify();
    });
    next_frame(cx).await;
    next_frame(cx).await;
    update(panel, cx, |panel, window, cx| {
        assert_eq!(
            window.viewport_size().width,
            gpui_kit::px(super::MIN_PANEL_WIDTH)
        );
        assert_eq!(
            window.viewport_size().height,
            gpui_kit::px(super::MIN_PANEL_HEIGHT)
        );
        let bounds = panel.input.read(cx).input_bounds();
        assert!(bounds.size.height > gpui_kit::px(0.));
        assert!(
            bounds.origin.y + bounds.size.height + gpui_kit::px(40.)
                <= window.viewport_size().height
        );
    });
    report.pass();

    report
        .begin("minimum expanded window keeps the input and send button visible with attachments");
    update(panel, cx, |panel, window, cx| {
        panel
            .session
            .start(vec![super::ContentBlock::Text("previous".into())])
            .unwrap();
        panel.session.cancel();
        panel.answers_expanded = true;
        panel.custom_expanded_height = Some(super::MIN_PANEL_HEIGHT);
        assert!(panel.paste(&png_item(), window, cx));
        panel.notice = "attachment status".into();
        panel.resize(window, cx);
        cx.notify();
    });
    wait_for(panel, cx, "short-window thumbnail", |panel, _, _| {
        panel.draft_images[0].prepared.is_some()
    })
    .await;
    next_frame(cx).await;
    update(panel, cx, |panel, window, cx| {
        let bounds = panel.input.read(cx).input_bounds();
        assert_eq!(
            window.viewport_size().height,
            gpui_kit::px(super::MIN_PANEL_HEIGHT)
        );
        assert!(bounds.size.height >= gpui_kit::px(16.));
        assert!(
            bounds.bottom() + gpui_kit::px(32.) <= window.viewport_size().height,
            "input and toolbar must fit: {bounds:?}"
        );
        panel.new_session(window, cx);
    });
    report.pass();

    report.begin(
        "remember_position restores moved location by default, falls back when off-screen, and recenters when disabled",
    );
    update(panel, cx, |panel, window, cx| {
        assert!(panel.settings.remember_position);
        assert!(panel.remember_position);
        assert!(
            panel.position_directory.is_none(),
            "smoke must never write settings.json"
        );
        // Cancelling settings must discard unsaved remember_position edits.
        panel.settings_open = true;
        panel.remember_position = false;
        panel.dismiss(window, cx);
        assert!(!panel.settings_open);
        assert!(panel.remember_position);

        // Move window while visible, hide, then reopen: must restore the moved location.
        let (orig_x, orig_y) = panel.native.frame_origin();
        let target = (orig_x + 48.0, orig_y - 28.0);
        panel.native.set_frame_origin_for_test(target.0, target.1);
        let moved = panel.native.frame_origin();
        panel.dismiss(window, cx);
        assert!(!panel.native.is_visible());
        assert!(panel.settings.window_position.is_some());
        panel.show(window, cx);
        let restored = panel.native.frame_origin();
        assert!(
            (restored.0 - moved.0).abs() <= 1.0 && (restored.1 - moved.1).abs() <= 1.0,
            "reopened panel should stay at moved position: moved={moved:?}, restored={restored:?}"
        );

        // Unreachable remembered position (e.g. disconnected display) must fall back on-screen.
        panel.dismiss(window, cx);
        panel
            .native
            .set_remembered_position(Some((99_999.0, 99_999.0)));
        panel.show(window, cx);
        let fallback = panel.native.frame_origin();
        assert!(
            fallback.0 < 50_000.0 && fallback.1 < 50_000.0,
            "disconnected-display fallback must stay on screen: {fallback:?}"
        );

        // Disabling remember_position recenters on cursor screen when reopened.
        panel.settings.remember_position = false;
        panel.remember_position = false;
        let (center_x, center_y) = panel.native.frame_origin();
        panel
            .native
            .set_frame_origin_for_test(center_x + 72.0, center_y - 36.0);
        let shifted = panel.native.frame_origin();
        panel.dismiss(window, cx);
        panel.show(window, cx);
        let recentered = panel.native.frame_origin();
        assert!(
            (recentered.0 - shifted.0).abs() > 10.0 || (recentered.1 - shifted.1).abs() > 10.0,
            "disabled remember_position should recenter instead of keeping {shifted:?}: got {recentered:?}"
        );
        panel.settings.remember_position = true;
        panel.remember_position = true;
    });
    next_frame(cx).await;
    report.pass();
}

fn hotkeys(panel: &mut Panel, window: &mut Window, cx: &mut Context<Panel>) {
    // Ordinary Carbon hotkeys only: media-key event taps could request AX access.
    const CANDIDATES: [&str; 4] = [
        "Control+Alt+Shift+F16",
        "Control+Alt+Shift+F17",
        "Control+Alt+Shift+F18",
        "Control+Alt+Shift+F19",
    ];
    let old_binding = CANDIDATES
        .into_iter()
        .find(|binding| panel.desktop.set_hotkey(binding).is_ok())
        .expect("no free smoke hotkey; native environment blocked the test");
    let old: HotKey = old_binding.parse().unwrap();
    let blocked_binding = CANDIDATES
        .into_iter()
        .filter(|binding| *binding != old_binding)
        .find(|binding| {
            panel
                .desktop
                .manager
                .register(binding.parse().unwrap())
                .is_ok()
        })
        .expect("cannot reserve a second smoke hotkey for deterministic conflict");
    let blocked: HotKey = blocked_binding.parse().unwrap();
    let saved = panel.settings.clone();
    panel.settings_open = true;
    panel
        .hotkey_input
        .update(cx, |input, cx| input.set_value(blocked_binding, window, cx));
    panel.save_settings(window, cx);
    assert!(panel.settings_open && !panel.saving);
    assert_eq!(panel.settings, saved);
    assert!(panel.notice.contains("注册失败"));
    panel.dismiss(window, cx);
    assert_eq!(panel.desktop.binding(), old_binding);
    assert!(panel.desktop.matches_hotkey(old.id()));
    assert!(!panel.desktop.matches_hotkey(blocked.id()));
    assert!(
        matches!(
            panel.desktop.manager.register(old),
            Err(global_hotkey::Error::AlreadyRegistered(_))
        ),
        "failed replacement must leave the old OS registration intact"
    );

    panel
        .desktop
        .manager
        .unregister(blocked)
        .expect("release deliberate conflict");
    panel
        .desktop
        .set_hotkey(blocked_binding)
        .expect("replace native hotkey");
    assert_eq!(panel.desktop.binding(), blocked_binding);
    assert!(panel.desktop.matches_hotkey(blocked.id()));
    assert!(!panel.desktop.matches_hotkey(old.id()));
    panel
        .desktop
        .manager
        .register(old)
        .expect("old hotkey must now be available");
    assert!(matches!(
        panel.desktop.manager.register(blocked),
        Err(global_hotkey::Error::AlreadyRegistered(_))
    ));
    panel
        .desktop
        .manager
        .unregister(old)
        .expect("release test registration");
    // Desktop drops the remaining registration when the window closes.
}
