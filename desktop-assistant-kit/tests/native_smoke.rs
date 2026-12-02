//! Opt-in, main-thread native smoke executable, not a libtest/headless test.
//! Cargo target: name="native_smoke", harness=false, test=false.
//! Deliberately does not call the production entry point or settings load/save.

#![cfg(test)]

#[cfg(target_os = "macos")]
#[path = "../src/platform/mod.rs"]
pub mod platform;
#[cfg(target_os = "macos")]
#[path = "../src/runtime.rs"]
mod runtime;
#[cfg(target_os = "macos")]
mod ui {
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/ui.rs"));

    pub mod smoke {
        include!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/smoke.rs"));
    }
}

#[cfg(target_os = "macos")]
use gpui_kit::{
    App, AppContext, KeyBinding, WindowBackgroundAppearance, WindowBounds, WindowKind,
    WindowOptions,
    component::{Theme, ThemeMode},
    px, size,
};

#[cfg(target_os = "macos")]
fn main() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(|cx| {
            if let Err(error) = start(cx) {
                eprintln!("FAIL native smoke startup: {error}\nSUMMARY 0 passed, 1 failed");
                cx.quit();
                // AppKit terminate exits with 0, so failures must exit explicitly.
                std::process::exit(1);
            }
        });
}

#[cfg(target_os = "macos")]
fn start(cx: &mut App) -> Result<(), String> {
    gpui_kit::init(cx);
    Theme::change(ThemeMode::Dark, None, cx);
    platform::accessory_mode();
    cx.bind_keys([
        KeyBinding::new("escape", ui::Dismiss, Some("AssistantPanel")),
        KeyBinding::new("cmd-n", ui::NewSession, Some("AssistantPanel")),
        KeyBinding::new("cmd-.", ui::Stop, Some("AssistantPanel")),
        KeyBinding::new("cmd-shift-p", ui::TogglePin, Some("AssistantPanel")),
    ]);
    let (sender, events) = async_channel::bounded(32);
    let desktop = platform::Desktop::new(sender)?;
    let runtime = runtime::Runtime::simulated()?;
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::centered(
            None,
            size(px(ui::PANEL_WIDTH), px(ui::COMPACT_HEIGHT)),
            cx,
        )),
        window_min_size: Some(size(px(ui::MIN_PANEL_WIDTH), px(ui::MIN_PANEL_HEIGHT))),
        titlebar: None,
        kind: WindowKind::Floating,
        window_background: WindowBackgroundAppearance::Transparent,
        show: false,
        focus: false,
        is_resizable: true,
        is_minimizable: false,
        app_id: Some("local.desktop-assistant.p0.native-smoke".into()),
        ..Default::default()
    };
    let (handle, panel) = gpui_kit::open_window(options, cx, |window, cx| {
        cx.new(|cx| {
            ui::Panel::new(
                desktop,
                events,
                desktop_assistant::settings::Settings::default(),
                runtime,
                window,
                cx,
            )
        })
    })
    .map_err(|error| format!("open native Panel: {error}"))?;
    let task = handle
        .update(cx, |_, window, cx| ui::smoke::run(panel, window, cx))
        .map_err(|error| format!("start smoke runner: {error}"))?;
    // Keep the test task alive, then close its real window before quitting. This
    // flushes entity releases, including Desktop's main-thread hotkey/tray Drop.
    cx.spawn(async move |cx| {
        let result = task.await;
        let closed = cx.update(|cx| handle.update(cx, |_, window, _| window.remove_window()));
        if let Err(error) = &closed {
            eprintln!("FAIL smoke window cleanup: {error}");
        }
        cx.update(|cx| cx.quit());
        if result.is_err() || closed.is_err() {
            std::process::exit(1);
        }
    })
    .detach();
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("UNSUPPORTED native_smoke requires a real macOS GUI session; no checks passed");
    std::process::exit(1);
}
