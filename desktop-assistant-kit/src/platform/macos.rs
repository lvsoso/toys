use std::sync::{Arc, Mutex, Once};

use async_channel::Sender;
use desktop_assistant::settings::{Language, Locale};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};
use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationOptions, NSApplicationActivationPolicy, NSEvent,
    NSFloatingWindowLevel, NSPanel, NSRunningApplication, NSScreen, NSView, NSWindow,
    NSWindowButton, NSWindowCollectionBehavior, NSWindowStyleMask, NSWindowTabbingMode,
    NSWindowTitleVisibility, NSWorkspace,
};
use objc2_foundation::{NSLocale, NSPoint, NSRect, NSSize, NSString};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use tray_icon::{
    TrayIcon, TrayIconBuilder,
    menu::{Menu, MenuEvent, MenuEventHandler, MenuItem},
};

use super::PlatformEvent;

const DEFAULT_BINDING: &str = "Alt+Space";
const BUNDLE_ID: &str = "local.desktop-assistant.p0";

// global-hotkey 0.10 installs its handler through a OnceCell: installing None
// cannot remove it. Keep one permanent callback, but detach its sender on Drop.
static HOTKEY_HANDLER: Once = Once::new();
static HOTKEY_SENDER: Mutex<Option<Sender<PlatformEvent>>> = Mutex::new(None);

/// Resolve the saved preference on startup and whenever settings are applied.
pub fn interface_locale(language: Language) -> Locale {
    match language {
        Language::Chinese => Locale::Chinese,
        Language::English => Locale::English,
        Language::System => NSLocale::preferredLanguages()
            .firstObject()
            .map_or(Locale::English, |tag| Locale::from_tag(&tag.to_string())),
    }
}

fn main_thread() -> Result<MainThreadMarker, String> {
    MainThreadMarker::new().ok_or_else(|| "桌面平台 API 必须在 macOS 主线程调用".into())
}

// MainThreadMarker keeps registration, native ownership and Drop on the UI thread.
pub struct Desktop {
    _tray: TrayIcon,
    menu_open: MenuItem,
    menu_settings: MenuItem,
    menu_quit: MenuItem,
    #[cfg(not(test))]
    manager: GlobalHotKeyManager,
    // Native tests must share the single Carbon event handler in this process.
    #[cfg(test)]
    pub(crate) manager: GlobalHotKeyManager,
    hotkey: Option<HotKey>,
    binding: String,
    previous_menu_handler: Option<MenuEventHandler>,
    _mtm: MainThreadMarker,
    /// User-facing registration status; never persisted by the platform layer.
    pub status: String,
}

impl Desktop {
    pub fn new(sender: Sender<PlatformEvent>) -> Result<Self, String> {
        let mtm = main_thread()?;
        if HOTKEY_SENDER
            .lock()
            .map_err(|_| "快捷键事件通道锁已损坏".to_string())?
            .is_some()
        {
            return Err("只能创建一个存活的 Desktop".into());
        }

        let manager = GlobalHotKeyManager::new()
            .map_err(|error| format!("无法创建全局快捷键管理器：{error}"))?;
        let open = MenuItem::new("打开助手", true, None);
        let settings = MenuItem::new("设置", true, None);
        let quit = MenuItem::new("退出", true, None);
        let open_id = open.id().clone();
        let settings_id = settings.id().clone();
        let quit_id = quit.id().clone();
        let menu = Menu::with_items(&[&open, &settings, &quit])
            .map_err(|error| format!("无法创建菜单栏菜单：{error}"))?;
        // macOS uses the alpha channel of the template to tint the mark in either appearance.
        let mark = image::load_from_memory(include_bytes!("../../assets/spark.png"))
            .map_err(|error| format!("lvsoso menu bar icon: {error}"))?
            .into_rgba8();
        let (width, height) = mark.dimensions();
        let icon = tray_icon::Icon::from_rgba(mark.into_raw(), width, height)
            .map_err(|error| format!("lvsoso menu bar icon: {error}"))?;
        let tray = TrayIconBuilder::new()
            .with_icon_templated(icon)
            .with_tooltip("lvsoso")
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(true)
            .build()
            .map_err(|error| format!("无法创建菜单栏入口：{error}"))?;

        HOTKEY_HANDLER.call_once(|| {
            GlobalHotKeyEvent::set_event_handler(Some(|event: GlobalHotKeyEvent| {
                if event.state != HotKeyState::Pressed {
                    return;
                }
                let sender = HOTKEY_SENDER.lock().ok().and_then(|slot| slot.clone());
                if let Some(sender) = sender {
                    let _ = sender.try_send(PlatformEvent::Toggle(event.id));
                }
            }));
        });
        *HOTKEY_SENDER
            .lock()
            .map_err(|_| "快捷键事件通道锁已损坏".to_string())? = Some(sender.clone());

        let previous_menu_handler = MenuEvent::set_event_handler(None);
        let previous = previous_menu_handler.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
            let action = if event.id == open_id {
                Some(PlatformEvent::Open)
            } else if event.id == settings_id {
                Some(PlatformEvent::Settings)
            } else if event.id == quit_id {
                Some(PlatformEvent::Quit)
            } else {
                None
            };
            if let Some(action) = action {
                let _ = sender.try_send(action);
            } else if let Some(previous) = &previous {
                previous(event);
            }
        })));

        let mut desktop = Self {
            _tray: tray,
            menu_open: open,
            menu_settings: settings,
            menu_quit: quit,
            manager,
            hotkey: None,
            binding: DEFAULT_BINDING.into(),
            previous_menu_handler,
            _mtm: mtm,
            status: String::new(),
        };
        // Registration failure is recoverable: return the working tray and the
        // error in status, not Err (which would drop the only remaining entry).
        let _ = desktop.set_hotkey(DEFAULT_BINDING);
        Ok(desktop)
    }

    /// Retitle the existing menu items so their event IDs remain valid.
    pub fn set_locale(&self, locale: Locale) {
        self.menu_open
            .set_text(locale.text("打开 lvsoso", "Open lvsoso"));
        self.menu_settings.set_text(locale.text("设置", "Settings"));
        self.menu_quit.set_text(locale.text("退出", "Quit"));
    }

    /// Register first, then retire the old binding. Parse/register errors never
    /// unregister the old key. No configuration is written here.
    pub fn set_hotkey(&mut self, binding: &str) -> Result<(), String> {
        main_thread()?;
        let binding = binding.trim();
        let new = binding
            .parse::<HotKey>()
            .map_err(|error| self.hotkey_error(format!("快捷键格式无效：{error}")))?;
        if self.hotkey == Some(new) {
            self.status.clear();
            return Ok(());
        }
        if let Err(error) = self.manager.register(new) {
            // This backend inserts a media key before starting its event tap.
            // Remove that partial registration so a later retry is possible.
            if matches!(&error, global_hotkey::Error::FailedToWatchMediaKeyEvent) {
                let _ = self.manager.unregister(new);
            }
            return Err(self.hotkey_error(format!("快捷键 {binding} 注册失败：{error}")));
        }
        if let Some(old) = self.hotkey
            && let Err(error) = self.manager.unregister(old)
        {
            let rollback = self.manager.unregister(new);
            let mut message = format!(
                "无法注销旧快捷键 {}：{error}；未保存新绑定，请重启后确认系统注册状态",
                self.binding
            );
            if let Err(rollback_error) = rollback {
                message.push_str(&format!("；新快捷键回滚失败：{rollback_error}"));
            }
            return Err(self.hotkey_error(message));
        }
        self.hotkey = Some(new);
        self.binding = binding.into();
        self.status.clear();
        Ok(())
    }

    /// Last successful binding, or Alt+Space if the initial registration failed.
    /// In the latter case no ID matches; status explains the failure.
    pub fn binding(&self) -> &str {
        &self.binding
    }

    /// The shortcut currently registered with macOS, including a possible unbound state.
    pub fn active_binding(&self) -> Option<&str> {
        self.hotkey.map(|_| self.binding())
    }

    /// Restore the previous registration if a later preference or Keychain write failed.
    pub fn restore_hotkey(&mut self, previous: Option<&str>) -> Result<(), String> {
        if let Some(binding) = previous {
            return self.set_hotkey(binding);
        }
        if let Some(hotkey) = self.hotkey {
            self.manager
                .unregister(hotkey)
                .map_err(|error| self.hotkey_error(format!("无法撤销新快捷键：{error}")))?;
            self.hotkey = None;
            self.binding = DEFAULT_BINDING.into();
            self.status = "全局快捷键未启用，可从菜单栏打开助手。".into();
        }
        Ok(())
    }

    pub fn matches_hotkey(&self, id: u32) -> bool {
        self.hotkey.is_some_and(|hotkey| hotkey.id() == id)
    }

    fn hotkey_error(&mut self, message: String) -> String {
        self.status = format!("{message}。仍可从菜单栏打开助手或修改快捷键。");
        self.status.clone()
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        // The stored marker already prevents moving this object to a worker.
        let _mtm = main_thread().expect("Desktop must be dropped on the main thread");
        HOTKEY_SENDER
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        MenuEvent::set_event_handler(self.previous_menu_handler.take());
        if let Some(hotkey) = self.hotkey.take()
            && let Err(error) = self.manager.unregister(hotkey)
        {
            eprintln!("退出时注销快捷键失败：{error}");
        }
        // The tray and manager are then dropped here on the same main thread.
    }
}

// Retaining the native window does not extend GPUI state; never close or replace its delegate here.
pub struct PanelWindow {
    window: Retained<NSWindow>,
    prior_app: Option<Retained<NSRunningApplication>>,
    remembered_top_left: Option<(f64, f64)>,
    last_programmatic_top_left: Option<(f64, f64)>,
    mtm: MainThreadMarker,
}

impl PanelWindow {
    pub fn new(window: &gpui_kit::Window, min_width: f64, min_height: f64) -> Result<Self, String> {
        let mtm = main_thread()?;
        // Use the trait explicitly: GPUI also has an unrelated inherent method
        // named window_handle that returns its logical AnyWindowHandle.
        let handle = HasWindowHandle::window_handle(window)
            .map_err(|error| format!("无法获取原生窗口句柄：{error}"))?;
        let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
            return Err("窗口句柄不是 AppKit 类型".into());
        };
        // SAFETY: the main-thread GPUI handle keeps NSView live until window() retains its NSWindow.
        let view = unsafe { appkit.ns_view.cast::<NSView>().as_ref() };
        let window = view
            .window()
            .ok_or_else(|| "GPUI 的 NSView 尚未连接到 NSWindow".to_string())?;
        // GPUI omits NSWindowStyleMask::Resizable when titlebar is None. Add it on the
        // existing Titled | FullSizeContentView mask so macOS keeps native corners, IME
        // routing, and full edge/corner drag resizing without showing traffic lights.
        window.setStyleMask(window.styleMask() | NSWindowStyleMask::Resizable);
        window.setTitlebarAppearsTransparent(true);
        window.setTitleVisibility(NSWindowTitleVisibility::Hidden);
        for button in [
            NSWindowButton::CloseButton,
            NSWindowButton::MiniaturizeButton,
            NSWindowButton::ZoomButton,
        ] {
            if let Some(control) = window.standardWindowButton(button) {
                control.setHidden(true);
            }
        }
        if min_width.is_finite() && min_height.is_finite() && min_width > 0.0 && min_height > 0.0 {
            window.setContentMinSize(NSSize::new(min_width, min_height));
        }
        window.setLevel(NSFloatingWindowLevel);
        window.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );
        window.setTabbingMode(NSWindowTabbingMode::Disallowed);
        if let Some(panel) = window.downcast_ref::<NSPanel>() {
            // Only apply panel behavior after a runtime-checked downcast.
            panel.setHidesOnDeactivate(false);
        }
        Ok(Self {
            window,
            prior_app: None,
            remembered_top_left: None,
            last_programmatic_top_left: None,
            mtm,
        })
    }

    pub fn set_remembered_position(&mut self, position: Option<(f64, f64)>) {
        self.remembered_top_left = position.filter(|(x, top)| x.is_finite() && top.is_finite());
    }

    /// Record the window's top-left corner when the user moved it since the last programmatic placement.
    pub fn capture_moved_position(&mut self) -> Option<(f64, f64)> {
        if !self.is_visible() {
            return self.remembered_top_left;
        }
        let current = self.current_top_left();
        if let Some(previous) = self.last_programmatic_top_left
            && ((current.0 - previous.0).abs() > 1.0 || (current.1 - previous.1).abs() > 1.0)
        {
            self.remembered_top_left = Some(current);
            self.last_programmatic_top_left = Some(current);
        }
        self.remembered_top_left
    }

    fn current_top_left(&self) -> (f64, f64) {
        let frame = self.window.frame();
        (frame.origin.x, frame.origin.y + frame.size.height)
    }

    /// Show on the remembered location (when enabled and its display is still connected)
    /// or centered on the screen containing the cursor, using AppKit logical points
    /// (origin at bottom left, including negative display coordinates).
    /// When the panel is already visible (for example, pinned on screen), keep its
    /// current position instead of jumping back to the center of the cursor display.
    pub fn show(&mut self, remember_position: bool) {
        if let Some(app) = NSWorkspace::sharedWorkspace().frontmostApplication()
            && app.processIdentifier()
                != NSRunningApplication::currentApplication().processIdentifier()
            && !app.isTerminated()
        {
            self.prior_app = Some(app);
        }
        // Repeated show calls while already active must not replace prior_app
        // with our own process, otherwise explicit hide cannot restore focus.
        if self.is_visible() {
            self.capture_moved_position();
            if let Some(screen) = self.window.screen().or_else(|| cursor_screen(self.mtm)) {
                let visible = screen.visibleFrame();
                if usable_frame(visible) {
                    let current = self.window.frame();
                    let fitted = fit_frame(current, visible);
                    if fitted != current {
                        self.window.setFrame_display(fitted, true);
                    }
                }
            }
        } else if remember_position
            && let Some((x, top)) = self.remembered_top_left
            && let Some(screen) = screen_for_top_left(self.mtm, x, top)
        {
            let visible = screen.visibleFrame();
            if usable_frame(visible) {
                let mut frame = self.window.frame();
                frame.origin.x = x;
                frame.origin.y = top - frame.size.height;
                frame = fit_frame(frame, visible);
                if frame.size != self.window.frame().size {
                    self.window.setFrame_display(frame, true);
                } else {
                    self.window.setFrameOrigin(frame.origin);
                }
            }
        } else if let Some(screen) = cursor_screen(self.mtm).or_else(|| self.window.screen()) {
            let visible = screen.visibleFrame();
            if usable_frame(visible) {
                let mut frame = self.window.frame();
                frame.origin.x = visible.origin.x + (visible.size.width - frame.size.width) / 2.0;
                frame.origin.y = visible.origin.y + visible.size.height
                    - frame.size.height
                    - visible.size.height * 0.12;
                frame = fit_frame(frame, visible);
                // Preserve the current size unless a smaller display requires
                // shrinking it. AppKit's resize notification reaches GPUI.
                if frame.size != self.window.frame().size {
                    self.window.setFrame_display(frame, true);
                } else {
                    self.window.setFrameOrigin(frame.origin);
                }
            }
        }
        self.last_programmatic_top_left = Some(self.current_top_left());
        // This older API also works on pre-macOS-14 systems. Activation is
        // still an OS request, not a guarantee of immediately receiving focus.
        #[allow(deprecated)]
        NSApplication::sharedApplication(self.mtm).activateIgnoringOtherApps(true);
        self.window.makeKeyAndOrderFront(None);
    }

    /// Pass true only for explicit user hiding (hotkey/Esc). A focus-loss hide
    /// must pass false, so a newly selected application never loses focus.
    pub fn hide(&mut self, restore_focus: bool) {
        self.capture_moved_position();
        let restore = restore_focus && self.is_visible() && self.is_app_active();
        self.window.orderOut(None);
        if let Some(prior) = self.prior_app.take() {
            // orderOut can itself change activation; recheck after it as well.
            if restore && self.is_app_active() && !prior.isTerminated() {
                activate_running_app(&prior);
            }
        }
    }

    pub fn is_visible(&self) -> bool {
        self.window.isVisible()
    }

    /// Use the frontmost application, not merely the window's key-window flag.
    pub fn is_app_active(&self) -> bool {
        NSWorkspace::sharedWorkspace()
            .frontmostApplication()
            .is_some_and(|app| {
                app.processIdentifier()
                    == NSRunningApplication::currentApplication().processIdentifier()
            })
    }

    /// Resize the outer window in logical points, keeping its top-left corner
    /// when possible. Default sizes are capped at 80% of the visible screen;
    /// user-resized dimensions may extend up to the visible screen area.
    /// Invalid sizes are ignored. The UI can instead resize through GPUI.
    pub fn set_size(&mut self, width: f64, height: f64, width_cap: f64, height_cap: f64) {
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
            return;
        }
        self.capture_moved_position();
        let Some(screen) = self.window.screen().or_else(|| cursor_screen(self.mtm)) else {
            return;
        };
        let visible = screen.visibleFrame();
        if !usable_frame(visible) {
            return;
        }
        let old = self.window.frame();
        let max_w = visible.size.width * width_cap.clamp(0.1, 1.0);
        let max_h = visible.size.height * height_cap.clamp(0.1, 1.0);
        let size = NSSize::new(width.min(max_w), height.min(max_h));
        let origin = NSPoint::new(old.origin.x, old.origin.y + old.size.height - size.height);
        self.window
            .setFrame_display(fit_frame(NSRect::new(origin, size), visible), true);
        if self.is_visible() {
            self.last_programmatic_top_left = Some(self.current_top_left());
        }
    }

    #[cfg(test)]
    #[allow(dead_code)]
    pub(crate) fn is_resizable_native(&self) -> bool {
        self.window
            .styleMask()
            .contains(NSWindowStyleMask::Resizable)
    }

    #[cfg(test)]
    #[allow(dead_code)]
    pub(crate) fn standard_buttons_hidden(&self) -> bool {
        [
            NSWindowButton::CloseButton,
            NSWindowButton::MiniaturizeButton,
            NSWindowButton::ZoomButton,
        ]
        .into_iter()
        .all(|button| {
            self.window
                .standardWindowButton(button)
                .is_none_or(|control| control.isHidden())
        })
    }

    #[cfg(test)]
    #[allow(dead_code)]
    pub(crate) fn frame_origin(&self) -> (f64, f64) {
        let origin = self.window.frame().origin;
        (origin.x, origin.y)
    }

    #[cfg(test)]
    #[allow(dead_code)]
    pub(crate) fn set_frame_origin_for_test(&mut self, x: f64, y: f64) {
        self.window.setFrameOrigin(NSPoint::new(x, y));
    }
}

/// Call on the main thread during application startup.
pub fn accessory_mode() {
    let mtm = main_thread().expect("accessory_mode must run on the main thread");
    if !NSApplication::sharedApplication(mtm)
        .setActivationPolicy(NSApplicationActivationPolicy::Accessory)
    {
        eprintln!("macOS 拒绝将桌面助手切换到 Accessory 模式");
    }
}

/// Best-effort activation of another packaged instance. This is not a lock or
/// IPC show request; the existing UI must handle app reopening to show a hidden
/// panel. Returns whether macOS accepted an activation request, not proof that
/// the other panel became visible. Unbundled cargo-run instances may not match.
pub fn activate_existing() -> bool {
    let Ok(_mtm) = main_thread() else {
        return false;
    };
    let current_pid = NSRunningApplication::currentApplication().processIdentifier();
    let applications = NSRunningApplication::runningApplicationsWithBundleIdentifier(
        &NSString::from_str(BUNDLE_ID),
    );
    applications.iter().any(|app| {
        app.processIdentifier() != current_pid && !app.isTerminated() && activate_running_app(&app)
    })
}

fn activate_running_app(app: &NSRunningApplication) -> bool {
    // IgnoringOtherApps is needed on older systems; macOS 14+ ignores that bit.
    // Activation remains best-effort, including when restoring prior focus.
    #[allow(deprecated)]
    app.activateWithOptions(NSApplicationActivationOptions::ActivateIgnoringOtherApps)
}

/// Use half-open screen bounds so a point on a shared edge belongs to one display.
fn screen_contains(frame: NSRect, point: NSPoint) -> bool {
    point.x >= frame.origin.x
        && point.x < frame.origin.x + frame.size.width
        && point.y >= frame.origin.y
        && point.y < frame.origin.y + frame.size.height
}

fn screen_for_top_left(mtm: MainThreadMarker, x: f64, top: f64) -> Option<Retained<NSScreen>> {
    let screens = NSScreen::screens(mtm);
    // Probe the top-left corner first, then a point slightly inside the header so a
    // window snapped flush against a display edge still resolves to its display.
    screens
        .iter()
        .find(|screen| screen_contains(screen.frame(), NSPoint::new(x, top - 1.0)))
        .or_else(|| {
            screens
                .iter()
                .find(|screen| screen_contains(screen.frame(), NSPoint::new(x + 40.0, top - 16.0)))
        })
}

fn cursor_screen(mtm: MainThreadMarker) -> Option<Retained<NSScreen>> {
    let cursor = NSEvent::mouseLocation();
    let screens = NSScreen::screens(mtm);
    screens
        .iter()
        // The menu bar and Dock are part of the display for this lookup.
        .find(|screen| screen_contains(screen.frame(), cursor))
        .or_else(|| NSScreen::mainScreen(mtm))
        .or_else(|| screens.firstObject())
}

fn usable_frame(frame: NSRect) -> bool {
    frame.origin.x.is_finite()
        && frame.origin.y.is_finite()
        && frame.size.width.is_finite()
        && frame.size.height.is_finite()
        && frame.size.width > 0.0
        && frame.size.height > 0.0
}

fn fit_frame(mut frame: NSRect, visible: NSRect) -> NSRect {
    frame.size.width = frame.size.width.max(1.0).min(visible.size.width);
    frame.size.height = frame.size.height.max(1.0).min(visible.size.height);
    frame.origin.x = frame.origin.x.clamp(
        visible.origin.x,
        visible.origin.x + visible.size.width - frame.size.width,
    );
    frame.origin.y = frame.origin.y.clamp(
        visible.origin.y,
        visible.origin.y + visible.size.height - frame.size.height,
    );
    frame
}

/// A panel restored flush to an adjacent display stays on that display.
#[test]
fn adjacent_screens_have_unambiguous_edges() {
    let size = NSSize::new(1440.0, 900.0);
    let main = NSRect::new(NSPoint::new(0.0, 0.0), size);
    let right = NSRect::new(NSPoint::new(1440.0, 0.0), size);
    let below = NSRect::new(NSPoint::new(0.0, -900.0), size);

    let right_edge = NSPoint::new(1440.0, 300.0);
    assert!(!screen_contains(main, right_edge));
    assert!(screen_contains(right, right_edge));

    let lower_edge = NSPoint::new(700.0, 0.0);
    assert!(!screen_contains(below, lower_edge));
    assert!(screen_contains(main, lower_edge));
}
