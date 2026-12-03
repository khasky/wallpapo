use crate::util::{data_dir, log};
use serde_json::{json, Map, Value};
use std::{fs, path::Path};

/// User settings: current theme plus the parameters the user changed per theme.
/// Stored in %LOCALAPPDATA%\Wallpapo\settings.json.
pub struct Settings {
    pub primary_only: bool,
    pub low_power: bool,
    pub cross_screen: bool,
    pub theme: String,
    pub lang: String,
    pub params: Map<String, Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            primary_only: false,
            low_power: false,
            cross_screen: false,
            theme: "beach".into(),
            lang: "auto".into(),
            params: Map::new(),
        }
    }
}

impl Settings {
    fn path() -> std::path::PathBuf {
        data_dir().join("settings.json")
    }

    pub fn load() -> Self {
        let mut s = Self::default();
        let path = Self::path();
        if !path.exists() {
            return s;
        }
        match fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|t| serde_json::from_str::<Value>(&t).map_err(|e| e.to_string()))
        {
            Ok(Value::Object(root)) => {
                let flag = |k: &str| root.get(k).and_then(Value::as_bool);
                s.low_power = flag("lowPower").unwrap_or(false);
                s.cross_screen = flag("crossScreen").unwrap_or(false);
                s.primary_only = flag("primaryOnly").unwrap_or(false);
                if let Some(t) = root.get("theme").and_then(Value::as_str) {
                    s.theme = t.into();
                }
                if let Some(t) = root.get("lang").and_then(Value::as_str) {
                    s.lang = t.into();
                }
                if let Some(Value::Object(p)) = root.get("params") {
                    s.params = p
                        .iter()
                        .filter(|(_, v)| v.is_object())
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect();
                }
                log(format!("Settings loaded: theme {}", s.theme));
            }
            Ok(_) => {}
            Err(e) => log(format!("Failed to read settings (using defaults): {e}")),
        }
        s
    }

    pub fn save(&self) {
        let value = json!({
            "version": 1,
            "crossScreen": self.cross_screen,
            "lowPower": self.low_power,
            "primaryOnly": self.primary_only,
            "theme": self.theme,
            "lang": self.lang,
            "params": self.params,
        });
        let result = fs::create_dir_all(data_dir()).and_then(|_| {
            let path = Self::path();
            let tmp = path.with_extension("json.tmp");
            fs::write(&tmp, value.to_string())?;
            fs::rename(tmp, path)
        });
        if let Err(e) = result {
            log(format!("Failed to save settings: {e}"));
        }
    }

    pub fn for_theme(&mut self, theme: &str) -> &mut Map<String, Value> {
        let entry = self
            .params
            .entry(theme.to_string())
            .or_insert_with(|| Value::Object(Map::new()));
        if !entry.is_object() {
            *entry = Value::Object(Map::new());
        }
        entry.as_object_mut().unwrap()
    }
}

/// Host strings (tray menu, notifications, error dialogs) from i18n/en.json.
#[derive(Default)]
pub struct Strings(Map<String, Value>);

impl Strings {
    pub fn load(page_dir: &Path) -> Self {
        let file = page_dir.join("i18n").join("en.json");
        match fs::read_to_string(&file)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        {
            Some(Value::Object(mut root)) => match root.remove("host") {
                Some(Value::Object(host)) => Self(host),
                _ => Self::default(),
            },
            _ => {
                log(format!("Failed to read language file {}", file.display()));
                Self::default()
            }
        }
    }

    /// Looks up a string and replaces {name} placeholders.
    pub fn t(&self, key: &str, vars: &[(&str, &str)]) -> String {
        let mut s = self
            .0
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or(key)
            .to_string();
        for (k, v) in vars {
            s = s.replace(&format!("{{{k}}}"), v);
        }
        s
    }
}

/// Page of a built-in theme from themes.json, or of an imported local theme.
pub fn page_for(page_dir: &Path, id: &str) -> Option<String> {
    if id.starts_with("local-") {
        return crate::local_themes::page(id);
    }
    let text = match fs::read_to_string(page_dir.join("themes.json")) {
        Ok(t) => t,
        Err(e) => {
            log(format!("Failed to read themes.json: {e}"));
            return None;
        }
    };
    let root: Value = serde_json::from_str(&text).ok()?;
    root.get("themes")?
        .as_array()?
        .iter()
        .find(|t| {
            t.get("id").and_then(Value::as_str) == Some(id)
                && t.get("status").and_then(Value::as_str) == Some("ready")
        })?
        .get("page")?
        .as_str()
        .map(str::to_string)
}
