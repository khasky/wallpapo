//! Host logic shared by every OS: the persisted settings, the settings-page protocol, the
//! messages sent to theme pages, and saving shared images and clips. Each platform host
//! owns a [`Core`] and implements [`Host`] for the parts only it can do (windows, webviews,
//! the clipboard, autostart).

use crate::{
    local_themes,
    settings::{page_for, Settings, Strings},
    system,
    util::{self, data_url_bytes, log},
    Rect,
};
use serde_json::{json, Map, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub struct Core {
    pub page_dir: PathBuf,
    pub settings: Settings,
    pub strings: Strings,
    pub default_seed: u32,
    pub epoch_ms: i64,
    pub autostart_warning: Option<String>,
    pub last_share: Option<PathBuf>,
    pub save_due: Option<Instant>,
}

/// Results of a share request, delivered by the theme page.
pub enum Share {
    Image(Result<(String, String), String>),
    Video(Result<(String, String, String), String>),
    Progress(f64),
}

/// Which share reply a page message is, before it is parsed.
#[derive(PartialEq, Eq)]
pub enum ShareKind {
    Snapshot,
    Record,
    Progress,
}

pub fn share_kind(msg: &str) -> Option<ShareKind> {
    if msg.starts_with("snapshot|") {
        Some(ShareKind::Snapshot)
    } else if msg.starts_with("record|") {
        Some(ShareKind::Record)
    } else if msg.starts_with("recprogress|") {
        Some(ShareKind::Progress)
    } else {
        None
    }
}

/// Parses the pipe-separated share messages; large data URLs skip JSON.
pub fn parse_share(msg: &str, strings: &Strings) -> Option<Share> {
    if let Some(rest) = msg.strip_prefix("snapshot|") {
        let parts: Vec<&str> = rest.splitn(2, '|').collect();
        return Some(Share::Image(match parts.as_slice() {
            ["error", e] => Err(e.to_string()),
            [thumb, png] => Ok((thumb.to_string(), png.to_string())),
            _ => Err(strings.t("errBadData", &[])),
        }));
    }
    if let Some(p) = msg.strip_prefix("recprogress|") {
        return p.trim().parse().ok().map(Share::Progress);
    }
    if let Some(rest) = msg.strip_prefix("record|") {
        if let Some(e) = rest.strip_prefix("error|") {
            return Some(Share::Video(Err(e.to_string())));
        }
        let parts: Vec<&str> = rest.splitn(3, '|').collect();
        return Some(Share::Video(match parts.as_slice() {
            [mime, poster, video] => Ok((mime.to_string(), poster.to_string(), video.to_string())),
            _ => Err(strings.t("errBadData", &[])),
        }));
    }
    None
}

impl Core {
    pub fn new(page_dir: PathBuf, autostart_warning: Option<String>) -> Self {
        Self {
            settings: Settings::load(),
            strings: Strings::load(&page_dir),
            page_dir,
            default_seed: util::random_below(1_000_000),
            epoch_ms: util::unix_ms(),
            autostart_warning,
            last_share: None,
            save_due: None,
        }
    }

    pub fn t(&self, key: &str) -> String {
        self.strings.t(key, &[])
    }

    pub fn save_soon(&mut self) {
        self.save_due = Some(Instant::now() + Duration::from_millis(600));
    }

    /// Saves when the debounce delay has passed; call from a periodic timer.
    pub fn save_if_due(&mut self) {
        if self.save_due.is_some_and(|t| Instant::now() >= t) {
            self.save_due = None;
            self.settings.save();
        }
    }

    /// Saves now if a save is still pending (on exit).
    pub fn flush(&mut self) {
        if self.save_due.take().is_some() {
            self.settings.save();
        }
    }

    pub fn current_page(&self) -> Option<String> {
        page_for(&self.page_dir, &self.settings.theme)
    }

    /// The `settings` message a theme page receives on start: defaults, seed, saved values.
    pub fn settings_message(&self) -> String {
        let mut values = local_themes::parameter_defaults(&self.settings.theme);
        values.insert("seed".into(), json!(self.default_seed));
        if let Some(Value::Object(p)) = self.settings.params.get(&self.settings.theme) {
            for (k, v) in p {
                values.insert(k.clone(), v.clone());
            }
        }
        json!({"t": "settings", "v": values}).to_string()
    }

    /// Where one wallpaper sits in the virtual screen, for cross-screen sync.
    pub fn layout_message(&self, bounds: Rect, world: Rect, monitors: usize) -> String {
        let multi = self.settings.cross_screen && !self.settings.primary_only && monitors > 1;
        json!({
            "t": "displayLayout", "multi": multi,
            "x": bounds.left - world.left, "y": bounds.top - world.top,
            "w": bounds.right - bounds.left, "h": bounds.bottom - bounds.top,
            "worldW": world.right - world.left, "worldH": world.bottom - world.top,
            "epochMs": self.epoch_ms,
        })
        .to_string()
    }
}

/// What a platform host provides to the shared logic.
pub trait Host {
    fn core(&mut self) -> &mut Core;
    fn core_ref(&self) -> &Core;
    fn has_settings_window(&self) -> bool;
    fn post_settings(&self, json: &str);
    /// Sends a message to every wallpaper page.
    fn broadcast(&mut self, json: &str);
    /// Loads a theme page in every wallpaper.
    fn load_page(&mut self, page: String);
    fn send_layouts(&mut self);
    /// Primary screen size in physical pixels.
    fn screen_size(&self) -> (i32, i32);
    /// The last `icons` message sent to the wallpapers, for the settings preview.
    fn last_icons(&self) -> Option<String>;
    fn import(&mut self, folder: bool, reload: Option<String>);
    /// Asks the primary wallpaper page for a snapshot or a recording.
    fn request_share(&mut self, video: bool) -> Result<(), String>;
    /// Copies a saved share to the clipboard; `image` holds PNG bytes for images.
    fn copy_share(&mut self, path: &Path, image: Option<&[u8]>) -> bool;
    /// URL under which the settings page can play a saved clip.
    fn share_url(&mut self, name: &str) -> String;
    fn open_path(&self, path: &Path);
    fn reveal_path(&self, path: &Path);
    fn autostart(&self) -> bool;
    fn set_autostart(&mut self, on: bool);
}

pub fn on_settings_message(h: &mut impl Host, text: &str) {
    let Ok(Value::Object(m)) = serde_json::from_str::<Value>(text) else {
        return;
    };
    if !h.has_settings_window() {
        return;
    }
    let s = |k: &str| m.get(k).and_then(Value::as_str).map(str::to_string);
    let flag = m.get("v").and_then(Value::as_bool);
    match m.get("t").and_then(Value::as_str).unwrap_or("") {
        "hello" => {
            let (w, hgt) = h.screen_size();
            let autostart = h.autostart();
            let c = h.core_ref();
            let warning = c.autostart_warning.clone();
            let init = json!({
                "t": "init",
                "theme": c.settings.theme,
                "params": c.settings.params,
                "localThemes": local_themes::catalog(),
                "screen": {"w": w, "h": hgt},
                "lowPower": c.settings.low_power,
                "primaryOnly": c.settings.primary_only,
                "crossScreen": c.settings.cross_screen,
                "autostart": autostart,
                "autostartWarn": warning.is_some(),
                "autostartSw": warning.unwrap_or_default(),
                "lang": c.settings.lang,
                "langEff": "en",
                "langSys": "en",
                "platform": std::env::consts::OS,
            })
            .to_string();
            h.post_settings(&init);
            if let Some(icons) = h.last_icons().filter(|i| !i.is_empty()) {
                h.post_settings(&icons);
            }
        }
        "set" => {
            let (Some(theme), Some(key)) = (s("theme"), s("key")) else {
                return;
            };
            let value = m.get("value").cloned().unwrap_or(Value::Null);
            let c = h.core();
            c.settings
                .for_theme(&theme)
                .insert(key.clone(), value.clone());
            c.save_soon();
            if theme == c.settings.theme {
                let mut v = Map::new();
                v.insert(key, value);
                h.broadcast(&json!({"t": "settings", "v": v}).to_string());
            }
        }
        "reset" => {
            let Some(theme) = s("theme") else { return };
            let c = h.core();
            c.settings.params.remove(&theme);
            c.save_soon();
            log(format!("Settings reset: {theme}"));
            if theme == c.settings.theme {
                let defaults = local_themes::parameter_defaults(&theme);
                h.broadcast(&json!({"t": "reset", "v": defaults}).to_string());
            }
        }
        "theme" => {
            let id = s("id");
            let c = h.core();
            let page = id.as_deref().and_then(|id| page_for(&c.page_dir, id));
            let (Some(id), Some(page)) = (id.clone(), page) else {
                let current = c.settings.theme.clone();
                h.post_settings(&json!({"t": "themeChanged", "id": current}).to_string());
                log(format!(
                    "Refused unknown theme: {}",
                    id.unwrap_or("null".into())
                ));
                return;
            };
            if id == c.settings.theme {
                return;
            }
            c.settings.theme = id.clone();
            c.save_soon();
            h.load_page(page);
            log(format!("Theme changed: {id}"));
        }
        t @ ("importLocal" | "reloadLocal") => {
            let reload = (t == "reloadLocal").then(|| h.core().settings.theme.clone());
            h.import(m.get("folder") == Some(&Value::Bool(true)), reload);
        }
        "lowPower" => {
            let Some(v) = flag else { return };
            let c = h.core();
            c.settings.low_power = v;
            c.save_soon();
        }
        "crossScreen" => {
            let Some(v) = flag else { return };
            let c = h.core();
            c.settings.cross_screen = v;
            c.save_soon();
            h.send_layouts();
        }
        "primaryOnly" => {
            let Some(v) = flag else { return };
            let c = h.core();
            c.settings.primary_only = v;
            c.save_soon();
            h.send_layouts();
        }
        "autostartWarnSeen" => h.core().autostart_warning = None,
        "lang" => {
            let Some(v) = s("v") else { return };
            let c = h.core();
            c.settings.lang = v.clone();
            c.save_soon();
            h.post_settings(&json!({"t": "lang", "v": v, "eff": "en", "sys": "en"}).to_string());
        }
        kind @ ("share" | "shareVideo") => {
            if let Err(msg) = h.request_share(kind == "shareVideo") {
                post_share_failure(h, &msg);
            }
        }
        "openShare" => {
            if let Some(p) = h.core().last_share.clone().filter(|p| p.exists()) {
                h.open_path(&p);
            }
        }
        "revealShare" => {
            if let Some(p) = h.core().last_share.clone().filter(|p| p.exists()) {
                h.reveal_path(&p);
            }
        }
        "autostart" => {
            h.set_autostart(flag == Some(true));
            let on = h.autostart();
            h.post_settings(&json!({"t": "autostart", "v": on}).to_string());
        }
        _ => {}
    }
}

/// A local theme was imported (or reloaded): switch to it and refresh the library.
pub fn local_imported(h: &mut impl Host, id: String) {
    let c = h.core();
    c.settings.theme = id.clone();
    c.settings.save();
    if let Some(page) = local_themes::page(&id) {
        h.load_page(page);
    }
    h.post_settings(
        &json!({"t": "localLibrary", "themes": local_themes::catalog(), "theme": id}).to_string(),
    );
}

fn post_share_failure(h: &impl Host, msg: &str) {
    h.post_settings(
        &json!({"t": "shareResult", "ok": false, "path": null, "msg": msg}).to_string(),
    );
}

/// Images and clips go to the platform's Pictures folder (and the clipboard).
fn save_share(h: &mut impl Host, data: &str, ext: &str) -> std::io::Result<(PathBuf, String)> {
    let bytes = data_url_bytes(data)
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, "invalid data"))?;
    let dir = system::share_folder();
    fs::create_dir_all(&dir)?;
    let name = format!("Wallpapo {}{ext}", util::local_time("%Y-%m-%d %H%M%S"));
    let path = dir.join(&name);
    fs::write(&path, &bytes)?;
    h.core().last_share = Some(path.clone());
    let image = (ext == ".png").then_some(bytes.as_slice());
    if !h.copy_share(&path, image) {
        log("Failed to copy the shared file to the clipboard");
    }
    Ok((path, name))
}

pub fn share_result(h: &mut impl Host, share: Share) {
    match share {
        Share::Progress(p) => h.post_settings(&json!({"t": "recProgress", "p": p}).to_string()),
        Share::Image(Err(e)) => {
            log(format!("Share image failed: {e}"));
            let msg = if e.is_empty() {
                h.core().t("errNoImage")
            } else {
                e
            };
            post_share_failure(h, &msg);
        }
        Share::Image(Ok((thumb, png))) => match save_share(h, &png, ".png") {
            Ok((path, _)) => {
                log(format!("Share image saved: {}", path.display()));
                h.post_settings(
                    &json!({"t": "shareResult", "ok": true, "thumb": thumb, "path": path})
                        .to_string(),
                );
            }
            Err(e) => {
                log(format!("Failed to save share image: {e}"));
                post_share_failure(h, &e.to_string());
            }
        },
        Share::Video(Err(e)) => {
            log(format!("Share clip failed: {e}"));
            let msg = if e.is_empty() {
                h.core().t("errNoVideo")
            } else {
                e
            };
            post_share_failure(h, &msg);
        }
        Share::Video(Ok((mime, poster, video))) => {
            let ext = if mime == "video/webm" {
                ".webm"
            } else {
                ".mp4"
            };
            match save_share(h, &video, ext) {
                Ok((path, name)) => {
                    log(format!("Share clip saved: {}", path.display()));
                    let url = h.share_url(&name);
                    h.post_settings(
                        &json!({
                            "t": "shareResult", "ok": true, "kind": "video", "thumb": poster,
                            "path": path, "url": url,
                        })
                        .to_string(),
                    );
                }
                Err(e) => {
                    log(format!("Failed to save share clip: {e}"));
                    post_share_failure(h, &e.to_string());
                }
            }
        }
    }
}
