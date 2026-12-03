//! macOS and Linux services the shared host needs: folders, autostart, opening files,
//! the clipboard, file pickers, the single-instance socket and desktop icon positions.
//! Everything goes through tools the OS already ships (open, osascript, xdg-open, zenity,
//! wl-copy, xclip) instead of extra libraries.

use crate::util::{data_dir, exe_path, home, log, APP};
use std::{
    fs,
    io::{Read, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

/// Shared images and clips: ~/Pictures/Wallpapo.
pub fn share_folder() -> PathBuf {
    let pictures = home().join("Pictures");
    if pictures.is_dir() {
        pictures.join(APP)
    } else {
        data_dir().join("Shared")
    }
}

fn run(program: &str, args: &[&str]) -> bool {
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn output(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Quotes a value for an AppleScript string literal.
#[cfg(target_os = "macos")]
fn applescript_str(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

pub fn open(path: &Path) {
    let program = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    if !run(program, &[&path.to_string_lossy()]) {
        log(format!("Could not open {}", path.display()));
    }
}

/// Shows the file in Finder, or opens its folder on Linux.
pub fn reveal(path: &Path) {
    #[cfg(target_os = "macos")]
    run("open", &["-R", &path.to_string_lossy()]);
    #[cfg(not(target_os = "macos"))]
    open(path.parent().unwrap_or(path));
}

/// Puts a saved share on the clipboard: PNG data for images, the file itself otherwise.
pub fn copy(path: &Path, image: bool) -> bool {
    let p = path.to_string_lossy();
    #[cfg(target_os = "macos")]
    {
        let file = format!("POSIX file {}", applescript_str(&p));
        let script = if image {
            format!("set the clipboard to (read ({file}) as «class PNGf»)")
        } else {
            format!("set the clipboard to ({file})")
        };
        run("osascript", &["-e", &script])
    }
    #[cfg(not(target_os = "macos"))]
    {
        let uri = format!(
            "file://{}",
            crate::util::percent_encode(&p).replace("%2F", "/")
        );
        let (mime, data) = if image {
            ("image/png", fs::read(path).unwrap_or_default())
        } else {
            ("text/uri-list", uri.into_bytes())
        };
        let pipe = |program: &str, args: &[&str]| {
            Command::new(program)
                .args(args)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .and_then(|mut c| {
                    c.stdin.take().map(|mut i| i.write_all(&data)).transpose()?;
                    c.wait()
                })
                .is_ok_and(|s| s.success())
        };
        pipe("wl-copy", &["--type", mime])
            || pipe("xclip", &["-selection", "clipboard", "-t", mime, "-i"])
    }
}

/// Asks for a theme's HTML entry file, or its folder.
pub fn pick_theme(folder: bool) -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    let path = {
        let what = if folder {
            "choose folder with prompt \"Choose a theme folder\""
        } else {
            "choose file of type {\"public.html\"} with prompt \"Choose the theme's HTML file\""
        };
        output("osascript", &["-e", &format!("POSIX path of ({what})")])
    };
    #[cfg(not(target_os = "macos"))]
    let path = if folder {
        output("zenity", &["--file-selection", "--directory"])
            .or_else(|| output("kdialog", &["--getexistingdirectory"]))
    } else {
        output(
            "zenity",
            &["--file-selection", "--file-filter=*.html *.htm"],
        )
        .or_else(|| output("kdialog", &["--getopenfilename", ".", "*.html *.htm"]))
    };
    path.filter(|p| !p.is_empty()).map(PathBuf::from)
}

pub fn message(text: &str) {
    log(text);
    #[cfg(target_os = "macos")]
    run(
        "osascript",
        &[
            "-e",
            &format!(
                "display alert {} message {}",
                applescript_str(APP),
                applescript_str(text)
            ),
        ],
    );
    #[cfg(not(target_os = "macos"))]
    if !run("zenity", &["--warning", "--title", APP, "--text", text]) {
        run("kdialog", &["--title", APP, "--sorry", text]);
    }
}

// ---------------------------------------------------------------- autostart

#[cfg(target_os = "macos")]
fn autostart_file() -> PathBuf {
    home().join("Library/LaunchAgents/com.khasky.wallpapo.plist")
}

#[cfg(not(target_os = "macos"))]
fn autostart_file() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map_or_else(|| home().join(".config"), PathBuf::from)
        .join("autostart/wallpapo.desktop")
}

pub fn is_autostart() -> bool {
    autostart_file().is_file()
}

pub fn set_autostart(on: bool) {
    let file = autostart_file();
    if !on {
        let _ = fs::remove_file(&file);
        return;
    }
    let exe = exe_path();
    #[cfg(target_os = "macos")]
    let text = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>Label</key><string>com.khasky.wallpapo</string>
<key>ProgramArguments</key><array><string>{}</string><string>--autostart</string></array>
<key>RunAtLoad</key><true/>
</dict></plist>
"#,
        xml_escape(&exe.to_string_lossy())
    );
    #[cfg(not(target_os = "macos"))]
    let text = format!(
        "[Desktop Entry]\nType=Application\nName={APP}\nExec=\"{}\" --autostart\nX-GNOME-Autostart-enabled=true\n",
        // An AppImage runs from a temporary mount; autostart must point at the image itself.
        std::env::var("APPIMAGE").unwrap_or_else(|_| exe.to_string_lossy().into_owned())
    );
    let result = fs::create_dir_all(file.parent().unwrap_or(Path::new("/")))
        .and_then(|_| fs::write(&file, text));
    if let Err(e) = result {
        log(format!("Could not enable autostart: {e}"));
    }
}

#[cfg(target_os = "macos")]
fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

// ---------------------------------------------------------------- single instance

fn socket_path() -> PathBuf {
    data_dir().join("instance.sock")
}

/// Sends a command (`settings`, `menu`, `exit`) to the running instance.
pub fn signal(command: &str) -> bool {
    UnixStream::connect(socket_path())
        .and_then(|mut s| s.write_all(command.as_bytes()))
        .is_ok()
}

/// Becomes the running instance; commands from later launches go to `on_command`.
pub fn listen(on_command: impl Fn(String) + Send + 'static) -> std::io::Result<()> {
    let path = socket_path();
    fs::create_dir_all(data_dir())?;
    let _ = fs::remove_file(&path);
    let listener = UnixListener::bind(&path)?;
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut text = String::new();
            if stream.take(64).read_to_string(&mut text).is_ok() {
                on_command(text.trim().to_string());
            }
        }
    });
    Ok(())
}

// ---------------------------------------------------------------- desktop icons

/// Desktop icon frames in global points (macOS) with the top-left of the main screen as origin.
/// None when the desktop shows no icons or they cannot be read.
#[cfg(target_os = "macos")]
pub fn desktop_icons() -> Option<Vec<[f64; 4]>> {
    const SCRIPT: &str = r#"tell application "Finder"
set s to icon size of icon view options of window of desktop
set out to (s as text)
repeat with p in (get desktop position of every item of desktop)
set out to out & "," & (item 1 of p) & "," & (item 2 of p)
end repeat
return out
end tell"#;
    let text = output("osascript", &["-e", SCRIPT])?;
    let n: Vec<f64> = text
        .split(',')
        .filter_map(|v| v.trim().parse().ok())
        .collect();
    let (&size, points) = n.split_first()?;
    // Finder reports each icon's centre; the label sits below the image.
    let (half, label) = (size / 2.0 + 8.0, 28.0);
    Some(
        points
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&[x, y]| [x - half, y - half, x + half, y + half + label])
            .collect(),
    )
}

/// Linux desktops keep icon positions privately (GNOME's extension, Plasma's containment);
/// none is read yet, so themes run without icon adaptation.
#[cfg(not(target_os = "macos"))]
pub fn desktop_icons() -> Option<Vec<[f64; 4]>> {
    None
}
