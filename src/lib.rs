#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl Rect {
    fn contains(self, other: Rect) -> bool {
        self.left <= other.left
            && self.top <= other.top
            && self.right >= other.right
            && self.bottom >= other.bottom
    }
    fn center_in(self, screen: Rect) -> bool {
        let x = (i64::from(self.left) + i64::from(self.right)).div_euclid(2);
        let y = (i64::from(self.top) + i64::from(self.bottom)).div_euclid(2);
        (i64::from(screen.left)..i64::from(screen.right)).contains(&x)
            && (i64::from(screen.top)..i64::from(screen.bottom)).contains(&y)
    }
}

#[cfg(windows)]
#[link(name = "user32")]
extern "system" {
    fn GetForegroundWindow() -> isize;
    fn IsWindowVisible(window: isize) -> i32;
    fn IsZoomed(window: isize) -> i32;
    fn GetWindowRect(window: isize, rect: *mut Rect) -> i32;
    fn GetClassNameW(window: isize, name: *mut u16, length: i32) -> i32;
}
#[cfg(windows)]
#[link(name = "dwmapi")]
extern "system" {
    fn DwmGetWindowAttribute(window: isize, attribute: u32, value: *mut u32, size: u32) -> i32;
}

#[cfg(windows)]
#[no_mangle]
pub extern "system" fn desktop_covered(
    screen: Rect,
    wallpaper: isize,
    pause_when_unfocused: i32,
) -> i32 {
    unsafe {
        let fg = GetForegroundWindow();
        if fg == 0 || fg == wallpaper || IsWindowVisible(fg) == 0 {
            return 0;
        }
        let mut cloaked = 0;
        if DwmGetWindowAttribute(fg, 14, &mut cloaked, 4) == 0 && cloaked != 0 {
            return 0;
        }
        let mut name = [0u16; 128];
        let n = GetClassNameW(fg, name.as_mut_ptr(), name.len() as i32);
        if [
            "Progman",
            "WorkerW",
            "Shell_TrayWnd",
            "Shell_SecondaryTrayWnd",
        ]
        .iter()
        .any(|s| name[..n as usize].iter().copied().eq(s.encode_utf16()))
        {
            return 0;
        }
        if pause_when_unfocused != 0 {
            return 1;
        }
        let mut window = screen;
        if GetWindowRect(fg, &mut window) == 0 {
            return 0;
        }
        i32::from(window.contains(screen) || (IsZoomed(fg) != 0 && window.center_in(screen)))
    }
}

#[test]
fn negative_monitor_and_spanning_window() {
    let left = Rect {
        left: -1920,
        top: 0,
        right: 0,
        bottom: 1080,
    };
    let both = Rect {
        right: 1920,
        ..left
    };
    assert!(both.contains(left));
    assert!(!both.center_in(left));
    assert!(left.center_in(left));
}

// Shared by every OS.
pub mod core;
pub mod icons;
pub mod local_theme;
pub mod local_themes;
pub mod settings;
pub mod util;

// Windows host: Win32 windows under the desktop icons, WebView2.
#[cfg(windows)]
pub mod accessibility;
#[cfg(windows)]
pub mod app;
#[cfg(windows)]
pub mod desktop;
#[cfg(windows)]
pub mod instance;
#[cfg(windows)]
pub mod listview;
#[cfg(windows)]
pub mod system;
#[cfg(windows)]
pub mod tray;
#[cfg(windows)]
pub mod webview;

// macOS and Linux host: tao windows at desktop level, wry webviews.
#[cfg(unix)]
#[path = "unix/app.rs"]
pub mod app;
#[cfg(unix)]
#[path = "unix/system.rs"]
pub mod system;
