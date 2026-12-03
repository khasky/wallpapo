//! Imported themes: each import is copied into an immutable revision folder under
//! %LOCALAPPDATA%\Wallpapo\custom-themes and served from https://<id>.themes.local/
//! with an offline Content-Security-Policy.

use crate::util::{data_dir, guid_n, parse_url, percent_decode};
use serde_json::{json, Map, Value};
use std::{
    collections::HashSet,
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

const DOMAIN: &str = ".themes.local";
/// URL scheme of the app's virtual hosts: WebView2 maps https hosts; WebKit uses a custom scheme.
pub const SCHEME: &str = if cfg!(windows) { "https" } else { "wallpapo" };
const MAX_FILES: usize = 160;
const TOTAL: u64 = 100 << 20;

fn root() -> PathBuf {
    data_dir().join("custom-themes")
}

pub fn mime(path: &str) -> Option<&'static str> {
    let ext = path.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match ext.as_str() {
        "html" | "htm" => "text/html",
        "js" | "mjs" => "text/javascript",
        "json" => "application/json",
        "css" => "text/css",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "ico" => "image/x-icon",
        "avif" => "image/avif",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "txt" | "vert" | "frag" | "glsl" => "text/plain",
        _ => return None,
    })
}

fn valid_id(id: &str) -> bool {
    id.strip_prefix("local-").is_some_and(|h| {
        h.len() == 32
            && h.bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    })
}

pub fn valid_part(part: &str) -> bool {
    let mut bytes = part.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    if !(first.is_ascii_alphanumeric() || first == b'_' || first == b'-')
        || !bytes.all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
        || part.ends_with('.')
        || part.eq_ignore_ascii_case("node_modules")
    {
        return false;
    }
    let stem = part.split('.').next().unwrap_or("").to_ascii_lowercase();
    let reserved = matches!(stem.as_str(), "con" | "prn" | "aux" | "nul")
        || (stem.len() == 4
            && (stem.starts_with("com") || stem.starts_with("lpt"))
            && stem.as_bytes()[3].is_ascii_digit());
    !reserved
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_str(&fs::read_to_string(path).ok()?).ok()
}

fn descriptor(id: &str) -> Option<Value> {
    if !valid_id(id) {
        return None;
    }
    read_json(&root().join(format!("{id}.json")))
}

pub fn page(id: &str) -> Option<String> {
    descriptor(id).map(|_| format!("local-theme.html?theme={id}"))
}

pub fn parameter_defaults(id: &str) -> Map<String, Value> {
    let mut values = Map::new();
    let Some(d) = descriptor(id) else {
        return values;
    };
    for group in d["card"]["groups"].as_array().into_iter().flatten() {
        for param in group["params"].as_array().into_iter().flatten() {
            if let Some(key) = param["key"].as_str() {
                values.insert(key.into(), param["default"].clone());
            }
        }
    }
    values
}

pub fn catalog() -> Vec<Value> {
    let Ok(entries) = fs::read_dir(root()) else {
        return Vec::new();
    };
    let mut ids: Vec<String> = entries
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| n.strip_suffix(".json").map(str::to_string))
        .filter(|n| n.starts_with("local-"))
        .collect();
    ids.sort();
    ids.iter()
        .filter_map(|id| descriptor(id).map(|mut d| d["card"].take()))
        .collect()
}

fn is_html(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("html") || e.eq_ignore_ascii_case("htm"))
}

fn select_entry(folder: &Path) -> io::Result<PathBuf> {
    for name in ["index.html", "index.htm"] {
        if folder.join(name).is_file() {
            return Ok(folder.join(name));
        }
    }
    let pages: Vec<PathBuf> = fs::read_dir(folder)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && is_html(p))
        .collect();
    match pages.as_slice() {
        [one] => Ok(one.clone()),
        _ => Err(io::Error::other(
            "Select the entry HTML file or provide index.html.",
        )),
    }
}

fn limit_error() -> io::Error {
    io::Error::other("Theme exceeds import limits.")
}

fn unpack(archive: &Path, stage: &Path) -> io::Result<PathBuf> {
    let mut zip = zip::ZipArchive::new(fs::File::open(archive)?).map_err(io::Error::other)?;
    let (mut remaining, mut files) = (TOTAL, 0usize);
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(io::Error::other)?;
        let name = entry.name().to_string();
        let parts: Vec<&str> = name.split('/').collect();
        if parts.iter().any(|p| !valid_part(p)) || mime(parts[parts.len() - 1]).is_none() {
            continue;
        }
        let lower = name.to_ascii_lowercase();
        let max = if lower.ends_with(".mp4") || lower.ends_with(".webm") {
            100 << 20
        } else {
            20 << 20
        };
        files += 1;
        let size = entry.size();
        if files > MAX_FILES || size > remaining.min(max) {
            return Err(limit_error());
        }
        let file = parts
            .iter()
            .fold(stage.to_path_buf(), |p, part| p.join(part));
        fs::create_dir_all(file.parent().unwrap())?;
        let mut out = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&file)?;
        let mut buf = vec![0u8; 81920];
        let mut written = 0u64;
        loop {
            let n = entry.read(&mut buf)?;
            if n == 0 {
                break;
            }
            written += n as u64;
            if written > size {
                return Err(io::Error::from(io::ErrorKind::InvalidData));
            }
            out.write_all(&buf[..n])?;
        }
        remaining -= written;
    }
    let dirs: Vec<PathBuf> = fs::read_dir(stage)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .collect();
    if let [only] = dirs.as_slice() {
        if only.is_dir() {
            return select_entry(only);
        }
    }
    select_entry(stage)
}

/// Strips markup-significant and control characters and limits the length.
fn text(value: &Value, length: usize) -> String {
    let s: String = value
        .as_str()
        .unwrap_or("")
        .chars()
        .filter(|c| !matches!(c, '<' | '>' | '&' | '"' | '\'') && (*c as u32) >= 0x20)
        .collect();
    s.trim().chars().take(length).collect()
}

fn number(d: &Value, key: &str, fallback: f64) -> f64 {
    d.get(key)
        .and_then(Value::as_f64)
        .filter(|n| n.is_finite())
        .unwrap_or(fallback)
}

fn valid_key(key: &str) -> bool {
    let b = key.as_bytes();
    !b.is_empty()
        && b.len() <= 40
        && b[0].is_ascii_alphabetic()
        && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_')
}

fn groups(manifest: &Value) -> Vec<Value> {
    let mut used: HashSet<String> = [
        "seed",
        "brightness",
        "adaptive",
        "constructor",
        "prototype",
        "__proto__",
    ]
    .map(String::from)
    .into();
    let mut groups = Vec::new();
    let list = |v: &Value, k: &str| {
        v.get(k)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    for g in list(manifest, "groups")
        .iter()
        .filter(|g| g.is_object())
        .take(8)
    {
        let mut params = Vec::new();
        for p in list(g, "params").iter().filter(|p| p.is_object()).take(16) {
            let key = p.get("key").and_then(Value::as_str).unwrap_or("");
            if !valid_key(key) || !used.insert(key.into()) {
                continue;
            }
            let label = p.get("label").cloned().unwrap_or(json!(key));
            let mut dest = json!({
                "key": key,
                "label": text(&label, 60),
                "hint": text(p.get("hint").unwrap_or(&Value::Null), 160),
            });
            let options: Vec<String> = list(p, "options")
                .iter()
                .filter(|o| o.is_string())
                .map(|o| text(o, 60))
                .take(12)
                .collect();
            let (mut min, mut max, mut step) = (
                number(p, "min", 0.0),
                number(p, "max", 100.0),
                number(p, "step", 1.0),
            );
            if options.len() >= 2 {
                min = 0.0;
                max = (options.len() - 1) as f64;
                step = 1.0;
                dest["options"] = json!(options);
            }
            if max <= min || step <= 0.0 {
                continue;
            }
            dest["min"] = json!(min);
            dest["max"] = json!(max);
            dest["step"] = json!(step);
            dest["default"] = json!(number(p, "default", min).clamp(min, max));
            dest["unit"] = json!(text(p.get("unit").unwrap_or(&Value::Null), 12));
            dest["format"] = json!(text(p.get("format").unwrap_or(&Value::Null), 16));
            params.push(dest);
        }
        if !params.is_empty() {
            groups.push(json!({
                "name": text(g.get("name").unwrap_or(&Value::Null), 60),
                "params": params,
            }));
        }
    }
    groups
}

fn html_title(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let start = lower.find("<title")?;
    let open = start + lower[start..].find('>')? + 1;
    let close = open + html[open..].find('<')?;
    Some(html[open..close].to_string())
}

/// Imports a folder, HTML file or ZIP archive, or re-imports `reload` from its
/// original source. Returns the theme ID. A failed reload keeps the previous revision.
pub fn import(source: Option<&Path>, reload: Option<&str>) -> Result<String, String> {
    import_inner(source, reload).map_err(|e| e.to_string())
}

fn import_inner(source: Option<&Path>, reload: Option<&str>) -> io::Result<String> {
    let prior = reload.and_then(descriptor);
    if reload.is_some() && prior.is_none() {
        return Err(io::Error::other("Unknown local theme."));
    }
    let source: PathBuf = match &prior {
        Some(p) => PathBuf::from(p["source"].as_str().unwrap_or_default()),
        None => source
            .ok_or_else(|| io::Error::other("No source"))?
            .to_path_buf(),
    };
    let source = std::path::absolute(source)?;
    let id = reload.map_or_else(|| format!("local-{}", guid_n()), str::to_string);
    let revision = guid_n();
    let root = root();
    let folder = root.join(&id);
    fs::create_dir_all(&folder)?;
    let dest = folder.join(&revision);
    let descriptor_path = root.join(format!("{id}.json"));
    let draft = root.join(format!("{id}.json.{revision}.tmp"));
    let mut stage = None;
    let result = (|| -> io::Result<()> {
        let mut entry = source.clone();
        if source.is_dir() {
            entry = select_entry(&source)?;
        } else if source
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
        {
            let tmp = root.join(format!("unpack-{revision}"));
            fs::create_dir_all(&tmp)?;
            stage = Some(tmp.clone());
            entry = unpack(&source, &tmp)?;
        }
        crate::local_theme::snapshot(&entry, &dest).map_err(|_| {
            io::Error::other("Import failed. Check the entry file, filenames and size limits.")
        })?;
        let entry_name = entry
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_string();
        let manifest_path = dest.join("wallpapo.json");
        let mut manifest = if manifest_path.exists() {
            read_json(&manifest_path)
        } else {
            None
        };
        let mut thumbnail = "thumb.webp".to_string();
        let preview_catalog = dest.join("themes.json");
        if manifest.is_none() && preview_catalog.exists() {
            manifest = read_json(&preview_catalog)
                .and_then(|c| c.get("themes").and_then(Value::as_array).cloned())
                .and_then(|items| {
                    items.into_iter().find(|item| {
                        item.get("page")
                            .and_then(Value::as_str)
                            .is_some_and(|p| p.eq_ignore_ascii_case(&entry_name))
                    })
                });
            if let Some(pid) = manifest
                .as_ref()
                .and_then(|m| m.get("id"))
                .and_then(Value::as_str)
            {
                if valid_part(pid) {
                    thumbnail = format!("thumbs/{pid}.webp");
                }
            }
        }
        let manifest = manifest.unwrap_or(Value::Null);
        let named = manifest
            .get("title")
            .or_else(|| manifest.get("name"))
            .cloned()
            .unwrap_or(Value::Null);
        let mut title = text(&named, 40);
        if title.is_empty() {
            let html = fs::read_to_string(dest.join(&entry_name)).unwrap_or_default();
            let fallback = entry
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_string();
            title = text(&json!(html_title(&html).unwrap_or(fallback)), 40);
        }
        let mut card = json!({
            "id": id,
            "page": format!("local-theme.html?theme={id}"),
            "status": "ready",
            "adaptive": manifest.get("adaptive") != Some(&Value::Bool(false)),
            "name": title,
            "groups": groups(&manifest),
            "local": true,
        });
        if fs::metadata(dest.join(&thumbnail)).is_ok_and(|m| m.is_file() && m.len() <= 2 << 20) {
            card["thumb"] = json!(format!(
                "url({SCHEME}://{id}{DOMAIN}/{thumbnail}?v={revision}) center / cover"
            ));
        }
        let record = json!({
            "source": source.to_string_lossy(),
            "revision": revision,
            "entry": entry_name,
            "card": card,
        });
        fs::write(&draft, record.to_string())?;
        fs::rename(&draft, &descriptor_path)?;
        Ok(())
    })();
    if result.is_err() && dest.exists() {
        let _ = fs::remove_dir_all(&dest);
    }
    let _ = fs::remove_file(&draft);
    if let Some(tmp) = stage {
        let _ = fs::remove_dir_all(tmp);
    }
    result.map(|_| id)
}

pub enum Body {
    Bytes(Vec<u8>),
    File(PathBuf),
}

pub struct Response {
    pub status: i32,
    pub reason: &'static str,
    pub headers: String,
    pub body: Option<Body>,
}

fn forbidden() -> Response {
    Response {
        status: 403,
        reason: "Forbidden",
        headers: "Cache-Control: no-store".into(),
        body: None,
    }
}

/// Decides a WebView2 resource request. None lets the request through
/// (inline data and the app's own virtual hosts); everything else is either
/// served from an imported theme or refused.
pub fn serve(page_dir: &Path, uri: &str, method: &str) -> Option<Response> {
    let Some(u) = parse_url(uri) else {
        return Some(forbidden());
    };
    if matches!(u.scheme.as_str(), "data" | "blob" | "about") {
        return None;
    }
    if u.scheme == SCHEME && u.default_port && (u.host == "app.local" || u.host == "share.local") {
        return None;
    }
    Some(serve_theme(page_dir, &u, method).unwrap_or_else(forbidden))
}

fn serve_theme(page_dir: &Path, u: &crate::util::Url, method: &str) -> Option<Response> {
    if u.scheme != SCHEME || !u.default_port || method != "GET" {
        return None;
    }
    let id = u.host.strip_suffix(DOMAIN)?;
    let desc = descriptor(id)?;
    let mut rel = percent_decode(u.path.trim_start_matches('/'));
    if rel.is_empty() {
        rel = desc["entry"].as_str()?.to_string();
    }
    let parts: Vec<&str> = rel.split('/').collect();
    if parts.iter().any(|p| !valid_part(p)) {
        return None;
    }
    let kind = mime(&rel)?;
    let revision = root().join(id).join(desc["revision"].as_str()?);
    let mut file = parts.iter().fold(revision, |p, part| p.join(part));
    if !file.is_file() && (rel == "share.js" || rel == "scene-clock.js") {
        file = page_dir.join(&rel);
    }
    let mut headers = format!(
        "Content-Type: {kind}\r\nX-Content-Type-Options: nosniff\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *"
    );
    let body = if is_html(&file) {
        let o = &u.origin;
        headers.push_str(&format!(
            "\r\nContent-Security-Policy: sandbox allow-scripts; default-src 'none'; script-src 'unsafe-inline' {o}; style-src 'unsafe-inline' {o}; img-src data: blob: {o}; media-src blob: {o}; font-src {o}; connect-src {o}; form-action 'none'; base-uri 'none'; worker-src 'none'"
        ));
        let bridge = fs::read_to_string(page_dir.join("local-bridge.js"))
            .ok()?
            .replace("https://app.local", &format!("{SCHEME}://app.local"));
        let mut html = fs::read_to_string(&file).ok()?;
        html.insert_str(doctype_end(&html), &format!("<script>{bridge}</script>"));
        Body::Bytes(html.into_bytes())
    } else {
        if !file.is_file() {
            return None;
        }
        Body::File(file)
    };
    Some(Response {
        status: 200,
        reason: "OK",
        headers,
        body: Some(body),
    })
}

fn doctype_end(html: &str) -> usize {
    let trimmed = html.trim_start();
    let offset = html.len() - trimmed.len();
    if trimmed.len() >= 9 && trimmed[..9].eq_ignore_ascii_case("<!doctype") {
        if let Some(end) = trimmed.find('>') {
            return offset + end + 1;
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_names_and_markup() {
        assert!(valid_part("scene-1.js") && valid_part("_a"));
        assert!(!valid_part(".git") && !valid_part("a.") && !valid_part("COM1.txt"));
        assert!(!valid_part("node_modules") && !valid_part("") && !valid_part("a b"));
        assert_eq!(text(&json!(" <b>Hi\u{1}&'\" "), 40), "bHi");
        assert_eq!(doctype_end("  <!DOCTYPE html><p>"), 17);
        assert_eq!(doctype_end("<p>"), 0);
        assert_eq!(
            html_title("<TITLE id=x>Lake</title>").as_deref(),
            Some("Lake")
        );
        assert!(valid_id("local-0123456789abcdef0123456789abcdef"));
        assert!(!valid_id("local-0123456789ABCDEF0123456789abcdef"));
    }

    #[test]
    fn sanitizes_parameter_groups() {
        let m = json!({"groups": [{"name": "Main", "params": [
            {"key": "speed", "min": 1, "max": 9, "default": 50},
            {"key": "seed"},
            {"key": "mode", "options": ["a", "b"]},
            {"key": "bad", "min": 5, "max": 1}
        ]}]});
        let g = groups(&m);
        let p = g[0]["params"].as_array().unwrap();
        assert_eq!(p.len(), 2);
        assert_eq!(p[0]["default"], json!(9.0));
        assert_eq!(p[1]["max"], json!(1.0));
    }

    #[test]
    fn passes_app_hosts_and_refuses_the_network() {
        let dir = Path::new(".");
        let app = format!("{SCHEME}://app.local/settings.html");
        assert!(serve(dir, &app, "GET").is_none());
        assert!(serve(dir, "data:text/plain,x", "GET").is_none());
        assert_eq!(
            serve(dir, "https://offline.invalid/pixel", "GET")
                .unwrap()
                .status,
            403
        );
        assert_eq!(serve(dir, "http://app.local/x", "GET").unwrap().status, 403);
    }
}
