//! Wallpapo host for macOS and Linux. The settings protocol, persistence and sharing live in
//! [`crate::core`], shared with Windows; this file only provides the windows:
//!   - one borderless window per monitor at desktop level (below Finder's icons on macOS;
//!     a desktop-type window on Linux/X11), showing the theme page in WKWebView/WebKitGTK;
//!   - the settings window (settings.html) and a tray menu.
//!
//! Pages talk to the host through the same `chrome.webview` API as on Windows, provided
//! by a small shim, and are served from the custom `wallpapo://` scheme.

use crate::{
    core::{self, Core, Host, ShareKind},
    local_themes, system,
    util::{self, exe_path, log, percent_decode},
    Rect,
};
use serde_json::json;
use std::{
    borrow::Cow,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use tao::{
    dpi::{PhysicalPosition, PhysicalSize},
    event::{Event, StartCause, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget},
    window::{Window, WindowBuilder},
};
use tray_icon::{
    menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem},
    Icon, TrayIcon, TrayIconBuilder,
};
use wry::{
    http::{header::CONTENT_TYPE, Request, Response},
    WebView, WebViewBuilder,
};

/// Gives pages the WebView2 messaging API they already use on Windows.
const SHIM: &str = r#"(() => {
  const listeners = [];
  window.chrome = window.chrome || {};
  window.chrome.webview = {
    postMessage: m => window.ipc.postMessage(typeof m === 'string' ? m : JSON.stringify(m)),
    addEventListener: (type, f) => { if (type === 'message') listeners.push(f); },
    removeEventListener: (type, f) => { const i = listeners.indexOf(f); if (i >= 0) listeners.splice(i, 1); },
  };
  window.__wallpapoPush = data => listeners.slice().forEach(f => f({ data }));
})();"#;

#[derive(Debug)]
enum UserEvent {
    Ipc(Target, String),
    Command(String),
    Menu(String),
    Icons(Option<Vec<[f64; 4]>>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    Wallpaper(usize),
    Settings,
}

struct Wallpaper {
    _window: Window,
    web: WebView,
    /// Physical pixels in the virtual screen.
    bounds: Rect,
    scale: f64,
    primary: bool,
    snapshot_pending: bool,
    record_pending: bool,
}

struct App {
    core: Core,
    proxy: EventLoopProxy<UserEvent>,
    wallpapers: Vec<Wallpaper>,
    settings: Option<(Window, WebView)>,
    /// Icon frames in global points, as the OS reported them.
    icons: Option<Vec<[f64; 4]>>,
    paused: bool,
    pause_item: CheckMenuItem,
    _tray: Option<TrayIcon>,
}

fn post(web: &WebView, json: &str) {
    let arg = serde_json::to_string(json).unwrap_or_default();
    if let Err(e) = web.evaluate_script(&format!(
        "window.__wallpapoPush && window.__wallpapoPush({arg})"
    )) {
        log(format!("Could not post to a page: {e}"));
    }
}

fn url(page: &str) -> String {
    format!("{}://app.local/{page}", local_themes::SCHEME)
}

// ---------------------------------------------------------------- resources

fn respond(status: u16, mime: &str, body: Vec<u8>) -> Response<Cow<'static, [u8]>> {
    Response::builder()
        .status(status)
        .header(CONTENT_TYPE, mime)
        .header("Cache-Control", "no-store")
        .header("Access-Control-Allow-Origin", "*")
        .body(Cow::<[u8]>::Owned(body))
        .unwrap_or_else(|_| Response::new(Cow::<[u8]>::Borrowed(&[])))
}

/// A file under `root` named by a URL path; any part that is not a plain name is refused.
fn file_in(root: &Path, path: &str) -> Option<(PathBuf, &'static str)> {
    let rel = percent_decode(path.trim_start_matches('/'));
    let parts: Vec<&str> = rel.split('/').collect();
    if parts.iter().any(|p| !local_themes::valid_part(p)) {
        return None;
    }
    let file = parts
        .iter()
        .fold(root.to_path_buf(), |p, part| p.join(part));
    Some((
        file,
        local_themes::mime(&rel).unwrap_or("application/octet-stream"),
    ))
}

/// wallpapo://app.local/* is the theme folder, wallpapo://share.local/* the shared clips,
/// and wallpapo://<id>.themes.local/* an imported theme (served by the shared code).
fn serve(page_dir: &Path, request: &Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
    let uri = request.uri().to_string();
    let method = request.method().as_str();
    let Some(u) = util::parse_url(&uri) else {
        return respond(403, "text/plain", Vec::new());
    };
    let root = match u.host.as_str() {
        "app.local" => Some(page_dir.to_path_buf()),
        "share.local" => Some(system::share_folder()),
        _ => None,
    };
    if let Some(root) = root {
        return match file_in(&root, u.path).and_then(|(f, m)| Some((std::fs::read(f).ok()?, m))) {
            Some((bytes, mime)) if method == "GET" => respond(200, mime, bytes),
            _ => respond(404, "text/plain", Vec::new()),
        };
    }
    let Some(r) = local_themes::serve(page_dir, &uri, method) else {
        return respond(404, "text/plain", Vec::new());
    };
    let mut builder = Response::builder().status(r.status as u16);
    for line in r.headers.split("\r\n") {
        if let Some((k, v)) = line.split_once(": ") {
            builder = builder.header(k, v);
        }
    }
    let body = match r.body {
        Some(local_themes::Body::Bytes(b)) => b,
        Some(local_themes::Body::File(f)) => std::fs::read(f).unwrap_or_default(),
        None => Vec::new(),
    };
    builder
        .body(Cow::<[u8]>::Owned(body))
        .unwrap_or_else(|_| Response::new(Cow::<[u8]>::Borrowed(&[])))
}

fn build_web(
    window: &Window,
    page: &str,
    target: Target,
    proxy: &EventLoopProxy<UserEvent>,
    page_dir: &Path,
    transparent: bool,
) -> wry::Result<WebView> {
    let (p, dir) = (proxy.clone(), page_dir.to_path_buf());
    let builder = WebViewBuilder::new()
        .with_url(url(page))
        .with_transparent(transparent)
        .with_initialization_script(SHIM)
        .with_custom_protocol(local_themes::SCHEME.into(), move |_id, request| {
            serve(&dir, &request)
        })
        .with_ipc_handler(move |request: Request<String>| {
            let _ = p.send_event(UserEvent::Ipc(target, request.into_body()));
        })
        .with_navigation_handler(|u: String| {
            u.starts_with(&format!("{}://", local_themes::SCHEME))
                || u.starts_with("about:")
                || u.starts_with("data:")
                || u.starts_with("blob:")
        });
    #[cfg(target_os = "linux")]
    {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        let vbox = window.default_vbox().ok_or(wry::Error::MessageSender)?;
        builder.build_gtk(vbox)
    }
    #[cfg(not(target_os = "linux"))]
    builder.build(window)
}

// ---------------------------------------------------------------- desktop-level windows

#[cfg(target_os = "macos")]
fn to_desktop(window: &Window) {
    use objc2::{msg_send, runtime::AnyObject};
    use tao::platform::macos::WindowExtMacOS;
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGWindowLevelForKey(key: i32) -> i32;
    }
    const DESKTOP_WINDOW_LEVEL_KEY: i32 = 2;
    // canJoinAllSpaces | stationary | ignoresCycle
    const BEHAVIOR: usize = 1 | 16 | 64;
    unsafe {
        let ns = &*(window.ns_window() as *const AnyObject);
        let level = CGWindowLevelForKey(DESKTOP_WINDOW_LEVEL_KEY) as isize;
        let _: () = msg_send![ns, setLevel: level];
        let _: () = msg_send![ns, setCollectionBehavior: BEHAVIOR];
    }
    let _ = window.set_ignore_cursor_events(true);
}

#[cfg(target_os = "linux")]
fn to_desktop(window: &Window) {
    use gtk::prelude::*;
    use tao::platform::unix::WindowExtUnix;
    let g = window.gtk_window();
    g.set_type_hint(gtk::gdk::WindowTypeHint::Desktop);
    g.set_keep_below(true);
    g.set_accept_focus(false);
    g.set_skip_taskbar_hint(true);
    g.set_skip_pager_hint(true);
    g.stick();
}

fn tray_icon() -> Option<Icon> {
    Icon::from_rgba(include_bytes!("../../res/tray-64.rgba").to_vec(), 64, 64).ok()
}

impl App {
    fn virtual_screen(&self) -> Rect {
        self.wallpapers.iter().fold(Rect::default(), |a, w| {
            if a == Rect::default() {
                return w.bounds;
            }
            Rect {
                left: a.left.min(w.bounds.left),
                top: a.top.min(w.bounds.top),
                right: a.right.max(w.bounds.right),
                bottom: a.bottom.max(w.bounds.bottom),
            }
        })
    }

    fn start_wallpapers(&mut self, target: &EventLoopWindowTarget<UserEvent>) {
        self.wallpapers.clear();
        let Some(page) = self.core.current_page() else {
            let path = self.core.page_dir.display().to_string();
            system::message(&self.core.strings.t("errNoPage", &[("path", &path)]));
            return;
        };
        let primary = target.primary_monitor();
        for monitor in target.available_monitors() {
            let is_primary = primary.as_ref().is_some_and(|p| p.name() == monitor.name());
            if self.core.settings.primary_only && !is_primary {
                continue;
            }
            let (pos, size) = (monitor.position(), monitor.size());
            let window = match WindowBuilder::new()
                .with_title("Wallpapo")
                .with_decorations(false)
                .with_resizable(false)
                .with_visible(false)
                .with_focused(false)
                .with_position(PhysicalPosition::new(pos.x, pos.y))
                .with_inner_size(PhysicalSize::new(size.width, size.height))
                .build(target)
            {
                Ok(w) => w,
                Err(e) => {
                    log(format!("Could not create a wallpaper window: {e}"));
                    continue;
                }
            };
            to_desktop(&window);
            window.set_visible(true);
            let index = self.wallpapers.len();
            let page = format!(
                "{page}{}wallpaper=1",
                if page.contains('?') { '&' } else { '?' }
            );
            match build_web(
                &window,
                &page,
                Target::Wallpaper(index),
                &self.proxy,
                &self.core.page_dir,
                false,
            ) {
                Ok(web) => self.wallpapers.push(Wallpaper {
                    _window: window,
                    web,
                    bounds: Rect {
                        left: pos.x,
                        top: pos.y,
                        right: pos.x + size.width as i32,
                        bottom: pos.y + size.height as i32,
                    },
                    scale: monitor.scale_factor(),
                    primary: is_primary,
                    snapshot_pending: false,
                    record_pending: false,
                }),
                Err(e) => log(format!("Could not create a webview: {e}")),
            }
        }
        log(format!("Wallpapers started: {}", self.wallpapers.len()));
    }

    /// `icons` message for one wallpaper: global points to physical pixels of that monitor.
    fn icons_message(&self, w: &Wallpaper) -> String {
        let Some(icons) = &self.icons else {
            return json!({"t": "icons", "vis": false, "r": []}).to_string();
        };
        let (ox, oy) = (
            f64::from(w.bounds.left) / w.scale,
            f64::from(w.bounds.top) / w.scale,
        );
        let r: Vec<[i32; 4]> = icons
            .iter()
            .map(|[l, t, r, b]| {
                [l - ox, t - oy, r - ox, b - oy].map(|v| (v * w.scale).round() as i32)
            })
            .filter(|[l, t, r, b]| {
                *r > 0
                    && *b > 0
                    && *l < w.bounds.right - w.bounds.left
                    && *t < w.bounds.bottom - w.bounds.top
            })
            .collect();
        json!({"t": "icons", "vis": true, "r": r}).to_string()
    }

    fn send_icons(&self) {
        for w in &self.wallpapers {
            post(&w.web, &self.icons_message(w));
        }
        if let (Some((_, web)), Some(w)) =
            (&self.settings, self.wallpapers.iter().find(|w| w.primary))
        {
            post(web, &self.icons_message(w));
        }
    }

    fn page_ready(&mut self, index: usize) {
        let Some(w) = self.wallpapers.get(index) else {
            return;
        };
        let world = self.virtual_screen();
        post(&w.web, &self.core.settings_message());
        post(
            &w.web,
            &self
                .core
                .layout_message(w.bounds, world, self.wallpapers.len()),
        );
        post(&w.web, &self.icons_message(w));
        post(
            &w.web,
            &json!({"t": "fps", "v": if self.core.settings.low_power { 20 } else { 30 }})
                .to_string(),
        );
        post(&w.web, &json!({"t": "pause", "v": self.paused}).to_string());
    }

    fn wallpaper_message(&mut self, index: usize, msg: String) {
        let Some(kind) = core::share_kind(&msg) else {
            if msg == "ready" {
                self.page_ready(index);
            }
            return;
        };
        let Some(w) = self.wallpapers.get_mut(index) else {
            return;
        };
        match kind {
            ShareKind::Snapshot if w.snapshot_pending => w.snapshot_pending = false,
            ShareKind::Record if w.record_pending => w.record_pending = false,
            ShareKind::Progress => {}
            _ => return,
        }
        if !w.primary {
            return;
        }
        if let Some(result) = core::parse_share(&msg, &self.core.strings) {
            core::share_result(self, result);
        }
    }

    fn open_settings(&mut self, target: &EventLoopWindowTarget<UserEvent>) {
        if let Some((window, _)) = &self.settings {
            window.set_visible(true);
            window.set_focus();
            return;
        }
        let window = match WindowBuilder::new()
            .with_title("Wallpapo")
            .with_inner_size(tao::dpi::LogicalSize::new(1280.0, 800.0))
            .with_min_inner_size(tao::dpi::LogicalSize::new(900.0, 600.0))
            .build(target)
        {
            Ok(w) => w,
            Err(e) => return log(format!("Could not create the settings window: {e}")),
        };
        match build_web(
            &window,
            "settings.html",
            Target::Settings,
            &self.proxy,
            &self.core.page_dir,
            false,
        ) {
            Ok(web) => self.settings = Some((window, web)),
            Err(e) => system::message(
                &self
                    .core
                    .strings
                    .t("errSettings", &[("msg", &e.to_string())]),
            ),
        }
    }

    fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
        self.pause_item.set_checked(paused);
        self.broadcast(&json!({"t": "pause", "v": paused}).to_string());
    }

    fn exit(&mut self) {
        self.core.flush();
        self.settings = None;
        self.wallpapers.clear();
        log("Exit");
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
        self.settings.is_some()
    }
    fn post_settings(&self, json: &str) {
        if let Some((_, web)) = &self.settings {
            post(web, json);
        }
    }
    fn broadcast(&mut self, json: &str) {
        for w in &self.wallpapers {
            post(&w.web, json);
        }
    }
    fn load_page(&mut self, page: String) {
        let sep = if page.contains('?') { '&' } else { '?' };
        for w in &self.wallpapers {
            if let Err(e) = w.web.load_url(&url(&format!("{page}{sep}wallpaper=1"))) {
                log(format!("Could not load {page}: {e}"));
            }
        }
    }
    fn send_layouts(&mut self) {
        let world = self.virtual_screen();
        for w in &self.wallpapers {
            post(
                &w.web,
                &self
                    .core
                    .layout_message(w.bounds, world, self.wallpapers.len()),
            );
        }
    }
    fn screen_size(&self) -> (i32, i32) {
        self.wallpapers
            .iter()
            .find(|w| w.primary)
            .map_or((1920, 1080), |w| {
                (
                    w.bounds.right - w.bounds.left,
                    w.bounds.bottom - w.bounds.top,
                )
            })
    }
    fn last_icons(&self) -> Option<String> {
        self.wallpapers
            .iter()
            .find(|w| w.primary)
            .map(|w| self.icons_message(w))
    }
    fn import(&mut self, folder: bool, reload: Option<String>) {
        let source = match &reload {
            Some(_) => None,
            None => match system::pick_theme(folder) {
                Some(p) => Some(p),
                None => return,
            },
        };
        match local_themes::import(source.as_deref(), reload.as_deref()) {
            Ok(id) => core::local_imported(self, id),
            Err(e) => system::message(&e),
        }
    }
    fn request_share(&mut self, video: bool) -> Result<(), String> {
        let strings = &self.core.strings;
        let Some(w) = self.wallpapers.iter_mut().find(|w| w.primary) else {
            return Err(strings.t("errNotReady", &[]));
        };
        let pending = if video {
            &mut w.record_pending
        } else {
            &mut w.snapshot_pending
        };
        if *pending {
            return Err(strings.t(
                if video {
                    "errBusyVideo"
                } else {
                    "errBusyImage"
                },
                &[],
            ));
        }
        *pending = true;
        post(
            &w.web,
            &json!({"t": if video { "record" } else { "snapshot" }}).to_string(),
        );
        Ok(())
    }
    fn copy_share(&mut self, path: &Path, image: Option<&[u8]>) -> bool {
        system::copy(path, image.is_some())
    }
    fn share_url(&mut self, name: &str) -> String {
        format!(
            "{}://share.local/{}",
            local_themes::SCHEME,
            util::percent_encode(name)
        )
    }
    fn open_path(&self, path: &Path) {
        system::open(path);
    }
    fn reveal_path(&self, path: &Path) {
        system::reveal(path);
    }
    fn autostart(&self) -> bool {
        system::is_autostart()
    }
    fn set_autostart(&mut self, on: bool) {
        system::set_autostart(on);
    }
}

pub fn main() -> i32 {
    std::panic::set_hook(Box::new(|info| log(format!("Fatal error: {info}"))));
    let args: Vec<String> = std::env::args().skip(1).collect();
    let command = match args.first().map(String::as_str) {
        Some("--exit") => Some("exit"),
        Some("--menu" | "--settings") => Some("settings"),
        _ => None,
    };
    if let Some(c) = command {
        return i32::from(!system::signal(c));
    }
    let autostart = args.iter().any(|a| a == "--autostart");
    if system::signal(if autostart { "noop" } else { "settings" }) {
        return 0;
    }
    let mut page_dir = themes_dir();
    for a in &args {
        if !a.starts_with("--") {
            page_dir = PathBuf::from(a);
        }
    }
    let page_dir = std::path::absolute(&page_dir).unwrap_or(page_dir);
    log(format!("Starting, theme folder: {}", page_dir.display()));
    run(page_dir, !autostart)
}

/// themes/ beside the binary, Contents/Resources/themes in a macOS bundle, the repository's
/// web/ in development, or /usr/lib/<package>/themes for a Linux install.
fn themes_dir() -> PathBuf {
    let exe = exe_path();
    let dir = exe.parent().map(Path::to_path_buf).unwrap_or_default();
    // Linux packages put resources under /usr/lib/<name>; the exact name is the packager's.
    let libs = std::fs::read_dir(dir.join("../lib"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path().join("themes"));
    [
        dir.join("themes"),
        dir.join("../Resources/themes"),
        dir.join("../../web"),
    ]
    .into_iter()
    .chain(libs)
    .find(|d| d.join("themes.json").is_file())
    .unwrap_or_else(|| dir.join("themes"))
}

fn run(page_dir: PathBuf, show_settings: bool) -> i32 {
    #[cfg(target_os = "macos")]
    let event_loop = {
        use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
        let mut l = EventLoopBuilder::<UserEvent>::with_user_event().build();
        l.set_activation_policy(ActivationPolicy::Accessory);
        l
    };
    #[cfg(not(target_os = "macos"))]
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let p = proxy.clone();
    if let Err(e) = system::listen(move |c| {
        let _ = p.send_event(UserEvent::Command(c));
    }) {
        log(format!("Single-instance socket unavailable: {e}"));
    }
    let p = std::sync::Mutex::new(proxy.clone());
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
        if let Ok(p) = p.lock() {
            let _ = p.send_event(UserEvent::Menu(e.id.0));
        }
    })));
    let p = proxy.clone();
    std::thread::spawn(move || loop {
        if p.send_event(UserEvent::Icons(system::desktop_icons()))
            .is_err()
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(1500));
    });

    let core = Core::new(page_dir, None);
    let menu = Menu::new();
    let settings_item = MenuItem::with_id("settings", core.t("traySettings"), true, None);
    let pause_item = CheckMenuItem::with_id("pause", core.t("trayPause"), true, false, None);
    let exit_item = MenuItem::with_id("exit", core.t("trayExit"), true, None);
    let _ = menu.append_items(&[
        &settings_item,
        &pause_item,
        &PredefinedMenuItem::separator(),
        &exit_item,
    ]);
    let mut app = App {
        core,
        proxy,
        wallpapers: Vec::new(),
        settings: None,
        icons: None,
        paused: false,
        pause_item,
        _tray: None,
    };

    event_loop.run(move |event, target, flow| {
        *flow = ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(500));
        match event {
            Event::NewEvents(StartCause::Init) => {
                // The tray must be created once the event loop runs (GTK and AppKit both need it).
                app._tray = TrayIconBuilder::new()
                    .with_menu(Box::new(menu.clone()))
                    .with_tooltip("Wallpapo")
                    .with_icon(
                        tray_icon().unwrap_or_else(|| Icon::from_rgba(vec![0; 4], 1, 1).unwrap()),
                    )
                    .build()
                    .map_err(|e| log(format!("Tray icon unavailable: {e}")))
                    .ok();
                app.start_wallpapers(target);
                if show_settings {
                    app.open_settings(target);
                }
            }
            Event::NewEvents(StartCause::ResumeTimeReached { .. }) => app.core.save_if_due(),
            Event::UserEvent(UserEvent::Ipc(Target::Settings, msg)) => {
                core::on_settings_message(&mut app, &msg)
            }
            Event::UserEvent(UserEvent::Ipc(Target::Wallpaper(i), msg)) => {
                app.wallpaper_message(i, msg)
            }
            Event::UserEvent(UserEvent::Icons(icons)) => {
                if icons != app.icons {
                    app.icons = icons;
                    app.send_icons();
                }
            }
            Event::UserEvent(UserEvent::Command(c) | UserEvent::Menu(c)) => match c.as_str() {
                "settings" => app.open_settings(target),
                "pause" => app.set_paused(!app.paused),
                "exit" => {
                    app.exit();
                    *flow = ControlFlow::Exit;
                }
                _ => {}
            },
            Event::WindowEvent {
                window_id,
                event: WindowEvent::CloseRequested,
                ..
            } => {
                if app
                    .settings
                    .as_ref()
                    .is_some_and(|(w, _)| w.id() == window_id)
                {
                    app.settings = None;
                    app.core.flush();
                }
            }
            Event::WindowEvent {
                event: WindowEvent::ScaleFactorChanged { .. },
                ..
            } => {
                // A monitor was added, removed or rescaled: rebuild the wallpapers to match.
                app.start_wallpapers(target);
            }
            _ => {}
        }
    })
}
