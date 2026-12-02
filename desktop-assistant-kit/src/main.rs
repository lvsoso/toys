mod platform;
mod runtime;
use desktop_assistant::settings;
mod ui;

use std::fs::{self, OpenOptions};

use gpui_kit::{
    component::{Theme, ThemeMode},
    *,
};
use platform::{Desktop, PlatformEvent};

fn main() {
    if let Err(error) = run() {
        eprintln!("Desktop Assistant: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let directory = settings::directory()?;
    fs::create_dir_all(&directory).map_err(|_| "无法创建应用设置目录。")?;
    let instance = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(directory.join("instance.lock"))
        .map_err(|_| "无法创建单实例锁。")?;
    match instance.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => {
            platform::activate_existing();
            eprintln!("Desktop Assistant 已在运行，请使用菜单栏或全局快捷键打开。");
            return Ok(());
        }
        Err(std::fs::TryLockError::Error(_)) => return Err("无法锁定应用实例文件。".into()),
    }
    let (sender, events) = async_channel::bounded(32);
    let reopen = sender.clone();
    let app = gpui_kit::application().with_assets(gpui_kit::assets::AllAssets);
    app.on_reopen(move |_| {
        let _ = reopen.try_send(PlatformEvent::Open);
    });
    app.run(move |cx| {
        gpui_kit::init(cx);
        Theme::change(ThemeMode::Dark, None, cx);
        platform::accessory_mode();
        cx.bind_keys([
            KeyBinding::new("escape", ui::Dismiss, Some("AssistantPanel")),
            KeyBinding::new("cmd-n", ui::NewSession, Some("AssistantPanel")),
            KeyBinding::new("cmd-.", ui::Stop, Some("AssistantPanel")),
            KeyBinding::new("cmd-shift-p", ui::TogglePin, Some("AssistantPanel")),
        ]);
        let mut desktop = match Desktop::new(sender) {
            Ok(desktop) => desktop,
            Err(error) => {
                eprintln!("{error}");
                cx.quit();
                return;
            }
        };
        let mut preferences = settings::Settings::default();
        match settings::load() {
            Ok(Some(settings)) => {
                if let Err(error) = desktop.set_hotkey(&settings.hotkey) {
                    desktop.status = error;
                }
                preferences = settings;
            }
            Err(error) => desktop.status = error,
            Ok(None) => {}
        }
        let runtime = match runtime::Runtime::new() {
            Ok(runtime) => runtime,
            Err(error) => {
                eprintln!("{error}");
                cx.quit();
                return;
            }
        };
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
            app_id: Some("local.desktop-assistant.p0".into()),
            ..Default::default()
        };
        match gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| {
                let mut panel = ui::Panel::new(desktop, events, preferences, runtime, window, cx);
                panel.enable_position_persistence(directory);
                panel
            })
        }) {
            Ok((handle, panel)) => {
                let _ = handle.update(cx, |_, window, cx| {
                    panel.update(cx, |panel, cx| panel.show(window, cx))
                });
            }
            Err(error) => {
                eprintln!("无法创建面板：{error}");
                cx.quit();
            }
        }
    });
    drop(instance);
    Ok(())
}
