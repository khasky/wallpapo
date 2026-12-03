//! Wallpapo host for Windows. One UI thread owns:
//!   - a hidden window for the tray icon, global hotkey, timers and session events;
//!   - one wallpaper window per monitor, attached below the desktop icons, showing
//!     the current theme page (for example themes/flat.html?wallpaper=1) in WebView2;
//!   - the settings window (themes/settings.html), opened on demand.
//!
//! Icon positions are polled every 400 ms and sent to the pages when they change.
//! Animation pauses while a window covers the desktop. When Explorer rebuilds the
//! wallpaper layer and destroys our window, it is attached again.
//!
//! Application state lives in a thread-local RefCell. Window procedures never hold a
//! borrow across modal loops (menus, dialogs, message boxes): those are deferred and
//! run after the borrow is released.

use crate::{
    core::{self, Core, Host, Share, ShareKind},
    desktop::{
        attach_wallpaper, detach_wallpaper, forget_wallpaper, maintain_wallpaper, Attachment,
    },
    desktop_covered,
    icons::project_icons,
    instance,
    listview::IconReader,
    local_themes,
    settings::{page_for, Strings},
    system::{self, Monitor},
    tray,
    util::{self, exe_path, log, log_path, message_box, pcwstr, wide, APP},
    webview::{self, Web},
    Rect,
};
use serde_json::json;
use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2Controller, COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC,
};
use windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::{
            Dwm::DwmSetWindowAttribute,
            Gdi::{CreateSolidBrush, GetStockObject, HBRUSH, WHITE_BRUSH},
        },
        System::{
            Com::{CoInitializeEx, COINIT_APARTMENTTHREADED},
            LibraryLoader::GetModuleHandleW,
            Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS},
            RemoteDesktop::{WTSRegisterSessionNotification, WTSUnRegisterSessionNotification},
        },
        UI::{
            Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK},
            HiDpi::{
                AdjustWindowRectExForDpi, GetDpiForSystem, GetDpiForWindow,
                SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            },
            Input::KeyboardAndMouse::{
                GetAsyncKeyState, GetDoubleClickTime, RegisterHotKey, UnregisterHotKey, MOD_ALT,
                MOD_CONTROL, MOD_NOREPEAT, VK_LBUTTON,
            },
            WindowsAndMessaging::*,
        },
    },
};

const WM_TRAY: u32 = 0x8001;
const WM_WALLPAPER_GONE: u32 = WM_APP + 2;
const WM_SETTINGS_GONE: u32 = WM_APP + 3;

const T_WATCH: usize = 1;
const T_ICONS: usize = 2;
const T_CLICK: usize = 3;
const T_FOREGROUND: usize = 10;
const T_POINTER: usize = 11;
const T_SNAPSHOT: usize = 12;
const T_RECORD: usize = 13;

const BACKGROUND: (u8, u8, u8) = (26, 163, 196);

static SESSION_LOCKED: AtomicBool = AtomicBool::new(false);

thread_local! {
    static STATE: RefCell<Option<App>> = const { RefCell::new(None) };
    static DEFERRED: RefCell<VecDeque<Deferred>> = const { RefCell::new(VecDeque::new()) };
    /// Controllers by parent window, for resizing and focus without borrowing STATE.
    static CONTROLLERS: RefCell<HashMap<isize, ICoreWebView2Controller>> = RefCell::new(HashMap::new());
    /// Win event hooks that keep each wallpaper directly below the desktop icons.
    static HOOKS: RefCell<Vec<(HWINEVENTHOOK, isize, Attachment)>> = const { RefCell::new(Vec::new()) };
}

enum Deferred {
    Message {
        owner: HWND,
        text: String,
        exit: bool,
    },
    Menu,
    Import {
        folder: bool,
        reload: Option<String>,
    },
}

fn defer(d: Deferred) {
    DEFERRED.with(|q| q.borrow_mut().push_back(d));
}

/// Runs `f` with the application state; skipped when the state is already borrowed
/// (a message dispatched re-entrantly from inside a state method).
fn with<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    let result = STATE.with(|s| {
        let mut guard = s.try_borrow_mut().ok()?;
        guard.as_mut().map(f)
    });
    run_deferred();
    result
}

fn run_deferred() {
    if STATE.with(|s| s.try_borrow_mut().is_err()) {
        return;
    }
    while let Some(d) = DEFERRED.with(|q| q.borrow_mut().pop_front()) {
        match d {
            Deferred::Message { owner, text, exit } => {
                message_box(owner, &text);
                if exit {
                    with(App::exit);
                }
            }
            Deferred::Menu => show_menu(),
            Deferred::Import { folder, reload } => import_theme(folder, reload),
        }
    }
}

fn hinstance() -> HINSTANCE {
    unsafe {
        GetModuleHandleW(None)
            .map(|m| HINSTANCE(m.0))
            .unwrap_or_default()
    }
}

fn post(hwnd: HWND, msg: u32, w: usize) {
    unsafe {
        let _ = PostMessageW(Some(hwnd), msg, WPARAM(w), LPARAM(0));
    }
}

// ---------------------------------------------------------------- wallpaper window

#[derive(Default)]
struct Pointer {
    inside: bool,
    down: bool,
    click: bool,
    last: POINT,
    press: POINT,
}

struct Wallpaper {
    hwnd: HWND,
    bounds: Rect,
    primary: bool,
    page: String,
    web: Option<Web>,
    layer: Attachment,
    projected: Vec<Rect>,
    visible_icons: usize,
    last_icons: String,
    last_pause: i32,
    last_fps: u32,
    manual_pause: bool,
    pointer_timer: bool,
    pointer: Pointer,
    snapshot_pending: bool,
    record_pending: bool,
    shutting_down: bool,
    destroyed: bool,
    fatal: bool,
}

impl Wallpaper {
    fn page_url(&self) -> String {
        let sep = if self.page.contains('?') { '&' } else { '?' };
        format!("https://app.local/{}{sep}wallpaper=1", self.page)
    }

    fn post(&mut self, json: &str) {
        let Some(web) = &self.web else { return };
        if let Err(e) = web.post(json) {
            self.web_dead(&e);
        }
    }

    /// After a WebView2 runtime update or browser process exit every call fails;
    /// tear the window down and let the application rebuild it.
    fn web_dead(&mut self, e: &windows::core::Error) {
        if self.shutting_down {
            return;
        }
        log(format!(
            "WebView2 stopped working (runtime update or process exit); reattaching wallpaper: {e}"
        ));
        self.shutdown();
    }

    fn shutdown(&mut self) {
        if self.shutting_down {
            return;
        }
        self.shutting_down = true;
        unsafe {
            for t in [T_FOREGROUND, T_POINTER, T_SNAPSHOT, T_RECORD] {
                let _ = KillTimer(Some(self.hwnd), t);
            }
        }
        if let Some(web) = self.web.take() {
            web.close();
        }
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
        detach_wallpaper(self.hwnd.0 as isize, self.layer);
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }

    fn ensure_z_order(&self) {
        maintain_wallpaper(self.hwnd.0 as isize, self.layer);
    }

    fn update_icons(&mut self, layout: &[Rect], visible: bool, changed: bool) -> Option<String> {
        self.ensure_z_order();
        if self.web.is_none() || (!changed && !self.last_icons.is_empty()) {
            return None;
        }
        self.projected.resize(layout.len(), Rect::default());
        let count = if layout.is_empty() {
            0
        } else {
            unsafe {
                project_icons(
                    self.bounds,
                    layout.as_ptr(),
                    self.projected.as_mut_ptr(),
                    layout.len(),
                )
            }
        };
        self.visible_icons = if visible { count } else { 0 };
        let rects: Vec<String> = self.projected[..count]
            .iter()
            .map(|r| format!("[{},{},{},{}]", r.left, r.top, r.right, r.bottom))
            .collect();
        let json = format!(
            r#"{{"t":"icons","vis":{visible},"r":[{}]}}"#,
            rects.join(",")
        );
        if json == self.last_icons {
            return None;
        }
        self.last_icons = json.clone();
        self.post(&json);
        log(format!("Icons changed: {count}, visible={visible}"));
        Some(json)
    }

    fn poll_foreground(&mut self, low_power: bool) {
        if self.web.is_none() {
            return;
        }
        let pause = self.manual_pause
            || SESSION_LOCKED.load(Ordering::Relaxed)
            || desktop_covered(self.bounds, self.hwnd.0 as isize, i32::from(low_power)) != 0;
        let mut power = SYSTEM_POWER_STATUS::default();
        let on_battery =
            unsafe { GetSystemPowerStatus(&mut power) }.is_ok() && power.ACLineStatus == 0;
        let fps = if low_power || on_battery { 20 } else { 30 };
        if fps != self.last_fps {
            self.last_fps = fps;
            self.post(&json!({"t": "fps", "v": fps}).to_string());
        }
        let pointer = !pause && self.page.starts_with("local-theme.html?");
        if pointer != self.pointer_timer {
            self.pointer_timer = pointer;
            unsafe {
                if pointer {
                    SetTimer(Some(self.hwnd), T_POINTER, 25, None);
                } else {
                    let _ = KillTimer(Some(self.hwnd), T_POINTER);
                }
            }
        }
        if !pointer {
            self.pointer = Pointer::default();
        }
        let p = i32::from(pause);
        if p == self.last_pause {
            return;
        }
        self.last_pause = p;
        self.post(&format!(r#"{{"t":"pause","v":{pause}}}"#));
        log(if pause {
            "Paused (a window is maximized or fullscreen, or paused manually)"
        } else {
            "Resumed"
        });
    }

    fn poll_pointer(&mut self) {
        let mut point = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut point);
        }
        let b = self.bounds;
        let mut inside = false;
        if point.x >= b.left
            && point.x < b.right
            && point.y >= b.top
            && point.y < b.bottom
            && !SESSION_LOCKED.load(Ordering::Relaxed)
        {
            let hit = unsafe { WindowFromPoint(point) };
            inside = !hit.is_invalid()
                && (hit == self.hwnd
                    || unsafe { GetAncestor(hit, GA_ROOT) }.0 as isize == self.layer.shell);
        }
        if !inside {
            if self.pointer.inside {
                self.post(r#"{"t":"pointer","inside":false,"down":false}"#);
            }
            self.pointer = Pointer::default();
            return;
        }
        let p = POINT {
            x: point.x - b.left,
            y: point.y - b.top,
        };
        let down = unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } as u16 & 0x8000 != 0;
        let s = &self.pointer;
        if s.inside && down == s.down && p == s.last {
            return;
        }
        let on_icon = self.projected[..self.visible_icons]
            .iter()
            .any(|r| p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom);
        let was_down = self.pointer.down;
        if down && !was_down {
            self.pointer.click = self.pointer.inside && !on_icon;
            self.pointer.press = p;
        }
        let press = self.pointer.press;
        if (p.x - press.x).abs() > 8 || (p.y - press.y).abs() > 8 || on_icon {
            self.pointer.click = false;
        }
        self.post(
            &json!({"t": "pointer", "x": p.x, "y": p.y, "down": down, "inside": true}).to_string(),
        );
        if was_down && !down && self.pointer.click {
            self.post(&json!({"t": "pointerClick", "x": p.x, "y": p.y, "button": 0}).to_string());
        }
        self.pointer.inside = true;
        self.pointer.down = down;
        self.pointer.last = p;
    }

    fn load_page(&mut self, page: String) {
        self.page = page;
        let url = self.page_url();
        if let Some(web) = &self.web {
            if let Err(e) = web.navigate(&url) {
                self.web_dead(&e);
            }
        }
    }

    fn reload(&mut self) {
        if let Some(web) = &self.web {
            if let Err(e) = web.reload() {
                self.web_dead(&e);
            }
        }
    }

    fn request(&mut self, kind: &str, strings: &Strings) -> Result<(), String> {
        let (pending, busy, timer, ms) = if kind == "snapshot" {
            (self.snapshot_pending, "errBusyImage", T_SNAPSHOT, 20_000)
        } else {
            (self.record_pending, "errBusyVideo", T_RECORD, 45_000)
        };
        let Some(web) = &self.web else {
            return Err(strings.t("errNotReady", &[]));
        };
        if pending {
            return Err(strings.t(busy, &[]));
        }
        if let Err(e) = web.post(&format!(r#"{{"t":"{kind}"}}"#)) {
            self.web_dead(&e);
            return Err(strings.t("errNotReady", &[]));
        }
        if kind == "snapshot" {
            self.snapshot_pending = true;
        } else {
            self.record_pending = true;
        }
        unsafe {
            SetTimer(Some(self.hwnd), timer, ms, None);
        }
        Ok(())
    }

    fn finish(&mut self, snapshot: bool) {
        unsafe {
            let _ = KillTimer(
                Some(self.hwnd),
                if snapshot { T_SNAPSHOT } else { T_RECORD },
            );
        }
        if snapshot {
            self.snapshot_pending = false;
        } else {
            self.record_pending = false;
        }
    }

    /// Accepts a share reply only while that request is pending.
    fn share_message(&mut self, msg: &str, strings: &Strings) -> Option<Share> {
        match core::share_kind(msg)? {
            ShareKind::Snapshot if self.snapshot_pending => self.finish(true),
            ShareKind::Record if self.record_pending => self.finish(false),
            ShareKind::Progress => {}
            _ => return None,
        }
        core::parse_share(msg, strings)
    }
}

unsafe extern "system" fn win_event(
    hook: HWINEVENTHOOK,
    _event: u32,
    _hwnd: HWND,
    object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    if object != 0 {
        return;
    }
    let target = HOOKS.with(|h| {
        h.borrow()
            .iter()
            .find(|(k, ..)| *k == hook)
            .map(|(_, w, l)| (*w, *l))
    });
    if let Some((window, layer)) = target {
        maintain_wallpaper(window, layer);
    }
}

fn unhook(hwnd: HWND) {
    HOOKS.with(|h| {
        h.borrow_mut().retain(|(hook, w, _)| {
            if *w == hwnd.0 as isize {
                unsafe {
                    let _ = UnhookWinEvent(*hook);
                }
                false
            } else {
                true
            }
        })
    });
}

unsafe extern "system" fn wallpaper_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => {
            let id = wp.0;
            with(|a| a.wallpaper_timer(hwnd, id));
            LRESULT(0)
        }
        WM_SIZE => {
            fit(hwnd);
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_DESTROY => {
            forget_wallpaper(hwnd.0 as isize);
            unhook(hwnd);
            CONTROLLERS.with(|c| c.borrow_mut().remove(&(hwnd.0 as isize)));
            if let Some(tray) =
                STATE.with(|s| s.try_borrow().ok().and_then(|a| a.as_ref().map(|a| a.tray)))
            {
                post(tray, WM_WALLPAPER_GONE, hwnd.0 as usize);
            } else {
                // Destroyed while the state is borrowed: find the tray window by class.
                if let Ok(tray) = unsafe { FindWindowW(w!("WallpapoTray"), PCWSTR::null()) } {
                    post(tray, WM_WALLPAPER_GONE, hwnd.0 as usize);
                }
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

fn fit(hwnd: HWND) {
    let controller = CONTROLLERS.with(|c| c.borrow().get(&(hwnd.0 as isize)).cloned());
    if let Some(c) = controller {
        let mut r = RECT::default();
        unsafe {
            let _ = GetClientRect(hwnd, &mut r);
            let _ = c.SetBounds(r);
        }
    }
}

// ---------------------------------------------------------------- settings window

struct SettingsWindow {
    hwnd: HWND,
    web: Option<Web>,
    share_mapped: bool,
}

impl SettingsWindow {
    fn post(&self, json: &str) {
        // The settings window is temporary: a failing WebView only affects it.
        if let Some(web) = &self.web {
            let _ = web.post(json);
        }
    }
}

fn scaled(v: i32, dpi: u32) -> i32 {
    v * dpi as i32 / 96
}

fn frame_size(w: i32, h: i32, dpi: u32) -> (i32, i32) {
    let mut r = RECT {
        left: 0,
        top: 0,
        right: scaled(w, dpi),
        bottom: scaled(h, dpi),
    };
    unsafe {
        let _ =
            AdjustWindowRectExForDpi(&mut r, WS_OVERLAPPEDWINDOW, false, WINDOW_EX_STYLE(0), dpi);
    }
    (r.right - r.left, r.bottom - r.top)
}

/// Paints the native title bar in the page colour (#ffffff light, #171717 dark).
/// Older systems without these attributes keep the default caption.
fn theme_title_bar(hwnd: HWND) {
    let light = system::reg_dword(
        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
        "AppsUseLightTheme",
    )
    .is_none_or(|v| v != 0);
    let dark: i32 = i32::from(!light);
    let color: u32 = if light { 0x00FF_FFFF } else { 0x0017_1717 };
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(20),
            (&dark as *const i32).cast(),
            4,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(35),
            (&color as *const u32).cast(),
            4,
        );
    }
}

unsafe extern "system" fn settings_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_SIZE => {
            fit(hwnd);
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            let info = unsafe { &mut *(lp.0 as *mut MINMAXINFO) };
            let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96);
            let (w, h) = frame_size(940, 680, dpi);
            info.ptMinTrackSize = POINT { x: w, y: h };
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let r = unsafe { &*(lp.0 as *const RECT) };
            unsafe {
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            theme_title_bar(hwnd);
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        WM_SETFOCUS => {
            if let Some(c) = CONTROLLERS.with(|c| c.borrow().get(&(hwnd.0 as isize)).cloned()) {
                unsafe {
                    let _ = c.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
                }
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            CONTROLLERS.with(|c| c.borrow_mut().remove(&(hwnd.0 as isize)));
            if let Ok(tray) = unsafe { FindWindowW(w!("WallpapoTray"), PCWSTR::null()) } {
                post(tray, WM_SETTINGS_GONE, hwnd.0 as usize);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

// ---------------------------------------------------------------- tray window

unsafe extern "system" fn tray_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    static TASKBAR_CREATED: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    let taskbar =
        *TASKBAR_CREATED.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) });
    match msg {
        WM_TIMER => {
            let id = wp.0;
            with(|a| a.tray_timer(id));
        }
        WM_TRAY => match (lp.0 & 0xffff) as u32 {
            WM_RBUTTONUP => defer(Deferred::Menu),
            WM_LBUTTONUP => {
                with(|a| {
                    if !a.double_clicked {
                        unsafe {
                            SetTimer(Some(a.tray), T_CLICK, GetDoubleClickTime(), None);
                        }
                    }
                    a.double_clicked = false;
                });
            }
            WM_LBUTTONDBLCLK => {
                with(|a| {
                    unsafe {
                        let _ = KillTimer(Some(a.tray), T_CLICK);
                    }
                    a.double_clicked = true;
                    a.open_settings();
                });
            }
            _ => {}
        },
        WM_HOTKEY => defer(Deferred::Menu),
        WM_WTSSESSION_CHANGE => match wp.0 as u32 {
            WTS_SESSION_LOCK => SESSION_LOCKED.store(true, Ordering::Relaxed),
            WTS_SESSION_UNLOCK => SESSION_LOCKED.store(false, Ordering::Relaxed),
            _ => {}
        },
        WM_WALLPAPER_GONE => {
            let gone = HWND(wp.0 as _);
            with(|a| a.wallpaper_gone(gone));
        }
        WM_SETTINGS_GONE => {
            let gone = HWND(wp.0 as _);
            with(|a| a.settings_gone(gone));
        }
        m if m == taskbar && taskbar != 0 => {
            with(|a| tray::tray_add(a.tray.0 as isize, a.small_icon.0 as isize));
        }
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
    run_deferred();
    LRESULT(0)
}

const WTS_SESSION_LOCK: u32 = 7;
const WTS_SESSION_UNLOCK: u32 = 8;

// ---------------------------------------------------------------- application

struct App {
    core: Core,
    attach_mode: i32,
    tray: HWND,
    small_icon: HICON,
    form: Option<Wallpaper>,
    extra: Vec<Wallpaper>,
    settings_window: Option<SettingsWindow>,
    restarts: VecDeque<Instant>,
    next_start: Option<Instant>,
    manual_pause: bool,
    exiting: bool,
    menu_open: bool,
    double_clicked: bool,
    reader: IconReader,
    layout: Vec<Rect>,
    icons_visible: bool,
    have_layout: bool,
    icon_buffer: Vec<Rect>,
}

impl App {
    fn wallpapers(&mut self) -> impl Iterator<Item = &mut Wallpaper> {
        self.form
            .iter_mut()
            .chain(self.extra.iter_mut().filter(|w| !w.destroyed))
    }

    fn wallpaper(&mut self, hwnd: HWND) -> Option<&mut Wallpaper> {
        self.form
            .iter_mut()
            .chain(self.extra.iter_mut())
            .find(|w| w.hwnd == hwnd)
    }

    fn t(&self, key: &str) -> String {
        self.core.strings.t(key, &[])
    }

    fn send_layouts(&mut self) {
        let messages: Vec<(HWND, String)> = self
            .form
            .iter()
            .chain(self.extra.iter())
            .map(|w| {
                (
                    w.hwnd,
                    self.core.layout_message(
                        w.bounds,
                        system::virtual_screen(),
                        system::monitors().len(),
                    ),
                )
            })
            .collect();
        for (hwnd, m) in messages {
            if let Some(w) = self.wallpaper(hwnd) {
                w.post(&m);
            }
        }
    }

    fn broadcast(&mut self, json: &str) {
        for w in self.wallpapers() {
            w.post(json);
        }
    }

    fn post_settings(&self, json: &str) {
        if let Some(s) = &self.settings_window {
            s.post(json);
        }
    }

    fn theme_allowed(&self, id: &str) -> bool {
        page_for(&self.core.page_dir, id).is_some()
    }

    // ---- wallpapers

    fn create_wallpaper(&mut self, bounds: Rect, page: String, primary: bool) -> Option<Wallpaper> {
        let title = wide("WallpapoWindow");
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("WallpapoWallpaper"),
                pcwstr(&title),
                WS_POPUP,
                bounds.left,
                bounds.top,
                bounds.right - bounds.left,
                bounds.bottom - bounds.top,
                None,
                None,
                Some(hinstance()),
                None,
            )
        }
        .ok()?;
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        let mut w = Wallpaper {
            hwnd,
            bounds,
            primary,
            page,
            web: None,
            layer: Attachment::default(),
            projected: Vec::new(),
            visible_icons: 0,
            last_icons: String::new(),
            last_pause: -1,
            last_fps: 0,
            manual_pause: self.manual_pause,
            pointer_timer: false,
            pointer: Pointer::default(),
            snapshot_pending: false,
            record_pending: false,
            shutting_down: false,
            destroyed: false,
            fatal: false,
        };
        self.start_wallpaper(&mut w);
        Some(w)
    }

    fn fail(&self, w: &mut Wallpaper, text: String) {
        log(&text);
        let path = log_path().display().to_string();
        defer(Deferred::Message {
            owner: HWND::default(),
            text: format!(
                "{text}\n\n{}",
                self.core.strings.t("errSeeLog", &[("path", &path)])
            ),
            exit: false,
        });
        w.fatal = true;
        w.shutdown();
    }

    fn start_wallpaper(&self, w: &mut Wallpaper) {
        let file = self
            .core
            .page_dir
            .join(w.page.split('?').next().unwrap_or(""));
        if !file.is_file() {
            let path = file.display().to_string();
            self.fail(w, self.core.strings.t("errNoPage", &[("path", &path)]));
            return;
        }
        w.layer = attach_wallpaper(w.hwnd.0 as isize, w.bounds, self.attach_mode);
        if w.layer.parent == 0 {
            log("Unable to attach wallpaper to Explorer");
            self.fail(w, self.t("errNoDesktop"));
            return;
        }
        let raised = w.layer.anchor != 0;
        w.ensure_z_order();
        if raised {
            // Explorer inserts new wallpaper surfaces above ours when the wallpaper changes.
            let mut pid = 0;
            unsafe {
                GetWindowThreadProcessId(HWND(w.layer.shell as _), Some(&mut pid));
                let hook = SetWinEventHook(0x8000, 0x8004, None, Some(win_event), pid, 0, 0);
                if !hook.is_invalid() {
                    HOOKS.with(|h| h.borrow_mut().push((hook, w.hwnd.0 as isize, w.layer)));
                }
            }
        }
        let mode = match self.attach_mode {
            1 => "legacy",
            2 => "defview",
            _ => "progman",
        };
        log(format!(
            "Attached ({}), screen {:?}",
            if raised { mode } else { "WorkerW" },
            w.bounds
        ));
        let hwnd = w.hwnd;
        webview::create(
            hwnd,
            BACKGROUND,
            Box::new(move |r| {
                with(|a| a.wallpaper_web_ready(hwnd, r));
            }),
        );
    }

    fn wallpaper_web_ready(&mut self, hwnd: HWND, result: windows::core::Result<Web>) {
        let page_dir = self.core.page_dir.clone();
        let strings_start =
            |e: &dyn std::fmt::Display, s: &Strings| s.t("errStart", &[("msg", &e.to_string())]);
        let Some(index) = self.index_of(hwnd) else {
            if let Ok(web) = result {
                web.close();
            }
            return;
        };
        let web = match result {
            Ok(web) => web,
            Err(e) => {
                log(format!("Startup failed: {e}"));
                let text = strings_start(&e, &self.core.strings);
                let mut w = self.take_wallpaper(index);
                if !w.shutting_down {
                    self.fail(&mut w, text);
                }
                self.put_wallpaper(index, w);
                return;
            }
        };
        let w = self.wallpaper(hwnd).unwrap();
        if w.shutting_down {
            web.close();
            return;
        }
        let setup = web.configure(&page_dir, true).and_then(|_| {
            web.on_message(move |source, msg| {
                if source.starts_with("https://app.local/") {
                    with(|a| a.wallpaper_message(hwnd, msg));
                }
            })
        });
        if let Err(e) = setup.and_then(|_| web.navigate(&w.page_url())) {
            log(format!("Startup failed: {e}"));
            web.close();
            let text = strings_start(&e, &self.core.strings);
            let mut w = self.take_wallpaper(index);
            self.fail(&mut w, text);
            self.put_wallpaper(index, w);
            return;
        }
        CONTROLLERS.with(|c| {
            c.borrow_mut()
                .insert(hwnd.0 as isize, web.controller.clone())
        });
        log(format!("WebView2 ready: {}", web.browser_version()));
        w.web = Some(web);
        unsafe {
            SetTimer(Some(hwnd), T_FOREGROUND, 500, None);
        }
    }

    /// 0 = primary, n = extra[n - 1].
    fn index_of(&self, hwnd: HWND) -> Option<usize> {
        if self.form.as_ref().is_some_and(|w| w.hwnd == hwnd) {
            return Some(0);
        }
        self.extra
            .iter()
            .position(|w| w.hwnd == hwnd)
            .map(|i| i + 1)
    }

    fn take_wallpaper(&mut self, index: usize) -> Wallpaper {
        if index == 0 {
            self.form.take().unwrap()
        } else {
            self.extra.remove(index - 1)
        }
    }

    fn put_wallpaper(&mut self, index: usize, w: Wallpaper) {
        if index == 0 {
            self.form = Some(w);
        } else {
            self.extra.insert(index - 1, w);
        }
    }

    fn wallpaper_message(&mut self, hwnd: HWND, msg: Option<String>) {
        let low_power = self.core.settings.low_power;
        let settings_json = self.core.settings_message();
        let Some(index) = self.index_of(hwnd) else {
            return;
        };
        let mut w = self.take_wallpaper(index);
        let share = msg.as_deref().and_then(|m| {
            if m.starts_with("snapshot|")
                || m.starts_with("recprogress|")
                || m.starts_with("record|")
            {
                Some(w.share_message(m, &self.core.strings))
            } else {
                None
            }
        });
        match share {
            Some(Some(result)) if w.primary => {
                self.put_wallpaper(index, w);
                core::share_result(self, result);
                return;
            }
            Some(_) => {}
            None => {
                // The page is ready: settings first, then layout, icons and pause state.
                let layout = self.core.layout_message(
                    w.bounds,
                    system::virtual_screen(),
                    system::monitors().len(),
                );
                w.post(&settings_json);
                w.post(&layout);
                w.last_icons.clear();
                w.last_pause = -1;
                w.last_fps = 0;
                w.poll_foreground(low_power);
            }
        }
        self.put_wallpaper(index, w);
    }

    fn wallpaper_timer(&mut self, hwnd: HWND, id: usize) {
        let low_power = self.core.settings.low_power;
        let strings = std::mem::take(&mut self.core.strings);
        let mut result = None;
        if let Some(w) = self.wallpaper(hwnd) {
            match id {
                T_FOREGROUND => w.poll_foreground(low_power),
                T_POINTER => w.poll_pointer(),
                T_SNAPSHOT => {
                    w.finish(true);
                    result = Some(Share::Image(Err(strings.t("errImageTimeout", &[]))));
                }
                T_RECORD => {
                    w.finish(false);
                    result = Some(Share::Video(Err(strings.t("errVideoTimeout", &[]))));
                }
                _ => {}
            }
        }
        self.core.strings = strings;
        if let Some(r) = result {
            core::share_result(self, r);
        }
    }

    fn wallpaper_gone(&mut self, hwnd: HWND) {
        if self.form.as_ref().is_some_and(|w| w.hwnd == hwnd) {
            let mut f = self.form.take().unwrap();
            f.destroyed = true;
            if let Some(web) = f.web.take() {
                web.close();
            }
            if self.exiting {
                return;
            }
            if f.fatal {
                self.exit();
                return;
            }
            // Repeatedly destroyed within a minute: stop instead of fighting Explorer.
            let now = Instant::now();
            self.restarts.push_back(now);
            while self
                .restarts
                .front()
                .is_some_and(|t| now.duration_since(*t) > Duration::from_secs(60))
            {
                self.restarts.pop_front();
            }
            if self.restarts.len() > 5 {
                log("Wallpaper window destroyed more than 5 times in a minute; giving up");
                let path = log_path().display().to_string();
                defer(Deferred::Message {
                    owner: HWND::default(),
                    text: format!(
                        "{}\n\n{}",
                        self.t("errRebuilt"),
                        self.core.strings.t("errSeeLog", &[("path", &path)])
                    ),
                    exit: true,
                });
                return;
            }
            log("Wallpaper window destroyed (Explorer rebuilt the wallpaper layer); reattaching in 1 second");
            self.next_start = Some(now + Duration::from_secs(1));
            return;
        }
        if let Some(w) = self.extra.iter_mut().find(|w| w.hwnd == hwnd) {
            w.destroyed = true;
            if let Some(web) = w.web.take() {
                web.close();
            }
            if w.fatal && !self.exiting {
                self.exit();
            }
        }
    }

    fn start_form(&mut self) {
        self.next_start = None;
        if !self.theme_allowed(&self.core.settings.theme) {
            self.core.settings.theme = if self.theme_allowed("beach") {
                "beach"
            } else {
                "meadow"
            }
            .into();
        }
        let Some(page) = page_for(&self.core.page_dir, &self.core.settings.theme) else {
            log("No theme can be loaded; retrying in 5 seconds");
            self.next_start = Some(Instant::now() + Duration::from_secs(5));
            return;
        };
        let Some(primary) = system::primary_monitor() else {
            self.next_start = Some(Instant::now() + Duration::from_secs(5));
            return;
        };
        self.form = self.create_wallpaper(primary, page, true);
    }

    fn sync_screens(&mut self) {
        if self.form.is_none() || self.exiting {
            return;
        }
        let Some(primary) = system::primary_monitor() else {
            return;
        };
        if self.form.as_ref().is_some_and(|f| f.bounds != primary) {
            let mut f = self.form.take().unwrap();
            f.shutdown();
            self.next_start = Some(Instant::now());
            return;
        }
        let mut wanted: Vec<Rect> = if self.core.settings.primary_only {
            Vec::new()
        } else {
            system::monitors()
                .into_iter()
                .filter(|m: &Monitor| !m.primary)
                .map(|m| m.bounds)
                .collect()
        };
        let mut keep = Vec::new();
        for mut w in std::mem::take(&mut self.extra) {
            if let Some(i) = wanted
                .iter()
                .position(|b| *b == w.bounds)
                .filter(|_| !w.destroyed)
            {
                wanted.remove(i);
                keep.push(w);
            } else {
                w.shutdown();
            }
        }
        self.extra = keep;
        let page = page_for(&self.core.page_dir, &self.core.settings.theme);
        for bounds in wanted {
            if let Some(page) = page.clone() {
                if let Some(w) = self.create_wallpaper(bounds, page, false) {
                    self.extra.push(w);
                }
            }
        }
    }

    fn poll_desktop(&mut self) {
        let capacity = self.icon_buffer.len();
        let count = unsafe {
            crate::accessibility::read_desktop_icons(self.icon_buffer.as_mut_ptr(), capacity)
        };
        if count > capacity as i32 {
            self.icon_buffer.resize(count as usize, Rect::default());
            return;
        }
        let mut visible = count != -2;
        let rects: Vec<Rect> = if !visible {
            Vec::new()
        } else if count < 0 {
            match self.reader.read() {
                Some((r, v)) => {
                    visible = v;
                    r
                }
                None => return,
            }
        } else {
            self.icon_buffer[..count as usize].to_vec()
        };
        let changed = !self.have_layout || self.icons_visible != visible || self.layout != rects;
        if changed {
            self.have_layout = true;
            self.icons_visible = visible;
            self.layout = rects;
        }
        let layout = self.layout.clone();
        let mut for_settings = None;
        for w in self.wallpapers() {
            if let Some(json) = w.update_icons(&layout, visible, changed) {
                if w.primary {
                    for_settings = Some(json);
                }
            }
        }
        if let Some(json) = for_settings {
            self.post_settings(&json);
        }
    }

    fn tray_timer(&mut self, id: usize) {
        match id {
            T_WATCH => self.watch(),
            T_ICONS => self.poll_desktop(),
            T_CLICK => {
                unsafe {
                    let _ = KillTimer(Some(self.tray), T_CLICK);
                }
                defer(Deferred::Menu);
            }
            _ => {}
        }
    }

    fn watch(&mut self) {
        let commands = instance::instance_poll();
        if commands & 1 != 0 {
            self.exit();
            return;
        }
        if commands & 2 != 0 {
            defer(Deferred::Menu);
        }
        if commands & 4 != 0 {
            self.open_settings();
        }
        if self.core.save_due.is_some_and(|t| Instant::now() >= t) {
            self.core.save_due = None;
            self.core.settings.save();
        }
        if self.form.is_none()
            && !self.exiting
            && self.next_start.is_some_and(|t| Instant::now() >= t)
        {
            self.start_form();
        }
        self.sync_screens();
    }

    fn exit(&mut self) {
        if self.exiting {
            return;
        }
        self.exiting = true;
        unsafe {
            for t in [T_WATCH, T_ICONS, T_CLICK] {
                let _ = KillTimer(Some(self.tray), t);
            }
            let _ = WTSUnRegisterSessionNotification(self.tray);
        }
        if self.core.save_due.is_some() {
            self.core.settings.save();
        }
        if let Some(s) = self.settings_window.take() {
            if let Some(web) = s.web {
                web.close();
            }
            unsafe {
                let _ = DestroyWindow(s.hwnd);
            }
        }
        tray::tray_remove(self.tray.0 as isize);
        unsafe {
            let _ = UnregisterHotKey(Some(self.tray), 1);
        }
        for w in self.form.iter_mut().chain(self.extra.iter_mut()) {
            w.shutdown();
        }
        log("Exit");
        unsafe { PostQuitMessage(0) };
    }

    // ---- settings window

    fn open_settings(&mut self) {
        if self.exiting {
            return;
        }
        if self.settings_window.is_none() {
            let dpi = unsafe { GetDpiForSystem() };
            let (w, h) = frame_size(1120, 800, dpi);
            let screen = system::primary_monitor().unwrap_or_default();
            let x = screen.left + ((screen.right - screen.left) - w) / 2;
            let y = screen.top + ((screen.bottom - screen.top) - h) / 2;
            let title = wide(APP);
            let Ok(hwnd) = (unsafe {
                CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    w!("WallpapoSettings"),
                    pcwstr(&title),
                    WS_OVERLAPPEDWINDOW,
                    x.max(screen.left),
                    y.max(screen.top),
                    w,
                    h,
                    None,
                    None,
                    Some(hinstance()),
                    None,
                )
            }) else {
                return;
            };
            theme_title_bar(hwnd);
            self.settings_window = Some(SettingsWindow {
                hwnd,
                web: None,
                share_mapped: false,
            });
            log("Settings window opened");
            webview::create(
                hwnd,
                (255, 255, 255),
                Box::new(move |r| {
                    with(|a| a.settings_web_ready(hwnd, r));
                }),
            );
        }
        if let Some(s) = &self.settings_window {
            unsafe {
                let _ = ShowWindow(s.hwnd, SW_RESTORE);
                let _ = SetForegroundWindow(s.hwnd);
            }
        }
    }

    fn settings_web_ready(&mut self, hwnd: HWND, result: windows::core::Result<Web>) {
        let page_dir = self.core.page_dir.clone();
        let Some(s) = self.settings_window.as_mut().filter(|s| s.hwnd == hwnd) else {
            if let Ok(web) = result {
                web.close();
            }
            return;
        };
        let url = format!(
            "https://app.local/settings.html?v={}",
            util::percent_encode(env!("CARGO_PKG_VERSION"))
        );
        let setup = result.and_then(|web| {
            web.configure(&page_dir, true)?;
            web.on_message(|source, msg| {
                let path = source.split(['?', '#']).next().unwrap_or("");
                if let (true, Some(m)) = (path == "https://app.local/settings.html", msg) {
                    with(|a| core::on_settings_message(a, &m));
                }
            })?;
            log(format!("Settings page: {url}"));
            web.navigate(&url)?;
            Ok(web)
        });
        match setup {
            Ok(web) => {
                CONTROLLERS.with(|c| {
                    c.borrow_mut()
                        .insert(hwnd.0 as isize, web.controller.clone())
                });
                web.focus();
                s.web = Some(web);
            }
            Err(e) => {
                log(format!("Settings window failed to start: {e}"));
                defer(Deferred::Message {
                    owner: HWND::default(),
                    text: self
                        .core
                        .strings
                        .t("errSettings", &[("msg", &e.to_string())]),
                    exit: false,
                });
                if let Some(s) = self.settings_window.take() {
                    unsafe {
                        let _ = DestroyWindow(s.hwnd);
                    }
                }
            }
        }
    }

    fn settings_gone(&mut self, hwnd: HWND) {
        if self
            .settings_window
            .as_ref()
            .is_some_and(|s| s.hwnd == hwnd)
        {
            if let Some(web) = self.settings_window.take().and_then(|s| s.web) {
                web.close();
            }
        }
    }

    fn settings_hwnd(&self) -> HWND {
        self.settings_window.as_ref().map_or(self.tray, |s| s.hwnd)
    }

    fn show_welcome_once(&self, hotkey_ok: bool) {
        let flag = util::data_dir().join("welcome.shown");
        if flag.exists() {
            return;
        }
        let _ = fs::create_dir_all(util::data_dir());
        let hotkey = if hotkey_ok {
            self.t("welcomeHotkey")
        } else {
            String::new()
        };
        let (title, body) = (
            wide(self.t("welcomeTitle")),
            wide(self.core.strings.t("welcomeBody", &[("hotkey", &hotkey)])),
        );
        unsafe { tray::tray_notify(self.tray.0 as isize, title.as_ptr(), body.as_ptr()) };
        let _ = fs::write(flag, util::local_time("%Y-%m-%d %H:%M:%S"));
    }
}

impl Host for App {
    fn core(&mut self) -> &mut Core {
        &mut self.core
    }
    fn core_ref(&self) -> &Core {
        &self.core
    }
    fn has_settings_window(&self) -> bool {
        self.settings_window.is_some()
    }
    fn post_settings(&self, json: &str) {
        App::post_settings(self, json);
    }
    fn broadcast(&mut self, json: &str) {
        App::broadcast(self, json);
    }
    fn load_page(&mut self, page: String) {
        for w in self.wallpapers() {
            w.load_page(page.clone());
        }
    }
    fn send_layouts(&mut self) {
        App::send_layouts(self);
    }
    fn screen_size(&self) -> (i32, i32) {
        let s = system::primary_monitor().unwrap_or_default();
        (s.right - s.left, s.bottom - s.top)
    }
    fn last_icons(&self) -> Option<String> {
        self.form.as_ref().map(|f| f.last_icons.clone())
    }
    fn import(&mut self, folder: bool, reload: Option<String>) {
        defer(Deferred::Import { folder, reload });
    }
    fn request_share(&mut self, video: bool) -> Result<(), String> {
        let strings = std::mem::take(&mut self.core.strings);
        let result = match self.form.as_mut() {
            None => Err(strings.t("errNotReady", &[])),
            Some(f) => f.request(if video { "record" } else { "snapshot" }, &strings),
        };
        self.core.strings = strings;
        result
    }
    fn copy_share(&mut self, path: &Path, image: Option<&[u8]>) -> bool {
        match image {
            Some(bytes) => system::copy_image(self.settings_hwnd(), bytes),
            None => system::copy_file(self.settings_hwnd(), path),
        }
    }
    fn share_url(&mut self, name: &str) -> String {
        if let Some(s) = self.settings_window.as_mut() {
            if !s.share_mapped {
                if let Some(web) = &s.web {
                    s.share_mapped = web
                        .map_folder("share.local", &system::share_folder())
                        .is_ok();
                }
            }
        }
        format!("https://share.local/{}", util::percent_encode(name))
    }
    fn open_path(&self, path: &Path) {
        system::shell_open(&path.to_string_lossy(), None);
    }
    fn reveal_path(&self, path: &Path) {
        system::shell_open(
            "explorer.exe",
            Some(&format!("/select,\"{}\"", path.display())),
        );
    }
    fn autostart(&self) -> bool {
        system::is_autostart()
    }
    fn set_autostart(&mut self, on: bool) {
        system::set_autostart(on);
    }
}

/// Tray menu at the cursor; runs outside the state borrow because it is modal.
fn show_menu() {
    let Some(Some((tray, paused, autostart, labels))) = with(|a| {
        if a.exiting || a.menu_open {
            return None;
        }
        a.menu_open = true;
        let labels: Vec<Vec<u16>> = [
            "traySettings",
            "trayPause",
            "trayReload",
            "trayAutostart",
            "trayExit",
        ]
        .iter()
        .map(|k| wide(a.t(k)))
        .collect();
        Some((a.tray, a.manual_pause, system::is_autostart(), labels))
    }) else {
        return;
    };
    let command = unsafe {
        tray::tray_menu(
            tray.0 as isize,
            i32::from(paused),
            i32::from(autostart),
            labels[0].as_ptr(),
            labels[1].as_ptr(),
            labels[2].as_ptr(),
            labels[3].as_ptr(),
            labels[4].as_ptr(),
        )
    };
    with(|a| {
        a.menu_open = false;
        match command {
            1 => a.open_settings(),
            2 => {
                a.manual_pause = !a.manual_pause;
                let (pause, low_power) = (a.manual_pause, a.core.settings.low_power);
                for w in a.wallpapers() {
                    w.manual_pause = pause;
                    w.poll_foreground(low_power);
                }
            }
            3 => {
                for w in a.wallpapers() {
                    w.reload();
                }
            }
            4 => system::set_autostart(!autostart),
            5 => a.exit(),
            _ => {}
        }
    });
}

/// Imports a local theme picked in a modal dialog, or reloads the current one.
fn import_theme(folder: bool, reload: Option<String>) {
    let Some(owner) = with(|a| a.settings_hwnd()) else {
        return;
    };
    let source = match &reload {
        Some(_) => None,
        None => match system::pick_theme(owner, folder) {
            Some(p) => Some(p),
            None => return,
        },
    };
    match local_themes::import(source.as_deref(), reload.as_deref()) {
        Ok(id) => {
            with(|a| core::local_imported(a, id));
        }
        Err(e) => message_box(owner, &e),
    }
}

fn load_icon(size: i32) -> HICON {
    unsafe {
        if let Ok(h) = LoadImageW(
            Some(hinstance()),
            PCWSTR(1 as _),
            IMAGE_ICON,
            size,
            size,
            LR_DEFAULTCOLOR,
        ) {
            return HICON(h.0);
        }
        let file = wide(exe_path().with_file_name("Wallpapo.ico"));
        LoadImageW(None, pcwstr(&file), IMAGE_ICON, size, size, LR_LOADFROMFILE)
            .map(|h| HICON(h.0))
            .unwrap_or_default()
    }
}

fn register_classes(small: HICON, large: HICON) {
    let classes: [(PCWSTR, WNDPROC, HBRUSH); 3] = [
        (w!("WallpapoTray"), Some(tray_proc), HBRUSH::default()),
        (w!("WallpapoWallpaper"), Some(wallpaper_proc), unsafe {
            CreateSolidBrush(windows::Win32::Foundation::COLORREF(
                u32::from(BACKGROUND.0)
                    | u32::from(BACKGROUND.1) << 8
                    | u32::from(BACKGROUND.2) << 16,
            ))
        }),
        (w!("WallpapoSettings"), Some(settings_proc), unsafe {
            HBRUSH(GetStockObject(WHITE_BRUSH).0)
        }),
    ];
    for (name, proc, brush) in classes {
        let class = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: proc,
            hInstance: hinstance(),
            lpszClassName: name,
            hbrBackground: brush,
            hIcon: large,
            hIconSm: small,
            hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default(),
            ..Default::default()
        };
        unsafe { RegisterClassExW(&class) };
    }
}

fn signal(command: usize) -> bool {
    let suffix: Vec<u16> = util::profile().suffix.encode_utf16().collect();
    unsafe { instance::instance_signal(suffix.as_ptr(), suffix.len(), command) != 0 }
}

/// Entry point. Command line:
///   --exit / --menu / --settings  signal the running instance
///   --exit-installed              stop the instance running from this executable
///   --autostart                   started at login; do not open settings
///   --legacy / --defview          alternative wallpaper attachment modes
///   <folder>                      theme folder override
pub fn main() -> i32 {
    std::panic::set_hook(Box::new(|info| log(format!("Fatal error: {info}"))));
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--exit") => return i32::from(!signal(0)),
        Some("--menu") => return i32::from(!signal(1)),
        Some("--settings") => return i32::from(!signal(2)),
        Some("--exit-installed") => {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            }
            return system::stop_installed(|| signal(0));
        }
        _ => {}
    }
    let autostart = args.iter().any(|a| a == "--autostart");
    if autostart {
        system::mark_autostart_launch();
    }
    let suffix: Vec<u16> = util::profile().suffix.encode_utf16().collect();
    let started =
        unsafe { instance::instance_start(suffix.as_ptr(), suffix.len(), i32::from(autostart)) };
    if started <= 0 {
        return i32::from(started < 0);
    }
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let exe_dir = exe_path()
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();
    let mut page_dir = exe_dir.join("themes");
    if !page_dir.is_dir() {
        page_dir = exe_dir.join(r"..\..\web");
    }
    let mut attach_mode = 0;
    for a in &args {
        match a.as_str() {
            "--legacy" => attach_mode = 1,
            "--defview" => attach_mode = 2,
            a if !a.starts_with("--") => page_dir = PathBuf::from(a),
            _ => {}
        }
    }
    let page_dir = std::path::absolute(&page_dir).unwrap_or(page_dir);
    let code = run(page_dir, attach_mode, !autostart);
    instance::instance_close();
    code
}

fn run(page_dir: PathBuf, attach_mode: i32, show_settings: bool) -> i32 {
    log(format!(
        "Starting, theme folder: {}{}",
        page_dir.display(),
        if show_settings { "" } else { " (autostart)" }
    ));
    let (small, large) = unsafe {
        (
            load_icon(GetSystemMetrics(SM_CXSMICON)),
            load_icon(GetSystemMetrics(SM_CXICON)),
        )
    };
    register_classes(small, large);
    let title = wide("Wallpapo Tray");
    let Ok(tray) = (unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("WallpapoTray"),
            pcwstr(&title),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(hinstance()),
            None,
        )
    }) else {
        log("Failed to create the tray window");
        return 1;
    };
    let autostart_warning = if show_settings {
        system::blocked_autostart()
    } else {
        None
    };
    let core = Core::new(page_dir, autostart_warning);
    let hotkey_ok = unsafe {
        RegisterHotKey(
            Some(tray),
            1,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            'H' as u32,
        )
    }
    .is_ok();
    log(if hotkey_ok {
        "Hotkey Ctrl+Alt+H registered"
    } else {
        "Hotkey Ctrl+Alt+H could not be registered (possibly used by another program)"
    });
    system::migrate_autostart();
    tray::tray_add(tray.0 as isize, small.0 as isize);
    unsafe {
        let _ = WTSRegisterSessionNotification(tray, 0);
        SetTimer(Some(tray), T_WATCH, 500, None);
        SetTimer(Some(tray), T_ICONS, 400, None);
    }
    let app = App {
        core,
        attach_mode,
        tray,
        small_icon: small,
        form: None,
        extra: Vec::new(),
        settings_window: None,
        restarts: VecDeque::new(),
        next_start: None,
        manual_pause: false,
        exiting: false,
        menu_open: false,
        double_clicked: false,
        reader: IconReader::default(),
        layout: Vec::new(),
        icons_visible: false,
        have_layout: false,
        icon_buffer: vec![Rect::default(); 128],
    };
    STATE.with(|s| *s.borrow_mut() = Some(app));
    with(|a| {
        a.show_welcome_once(hotkey_ok);
        a.start_form();
        if show_settings {
            a.open_settings();
        }
    });
    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    STATE.with(|s| s.borrow_mut().take());
    0
}
