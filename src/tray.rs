use std::ptr;

#[repr(C)]
struct Notification {
    size: u32,
    window: isize,
    id: u32,
    flags: u32,
    message: u32,
    icon: isize,
    tip: [u16; 128],
    state: u32,
    state_mask: u32,
    info: [u16; 256],
    timeout: u32,
    title: [u16; 64],
    info_flags: u32,
    guid: [u8; 16],
    balloon_icon: isize,
}

impl Notification {
    fn new(window: isize) -> Self {
        // This Win32 structure consists exclusively of integer fields.
        let mut data: Self = unsafe { std::mem::zeroed() };
        data.size = std::mem::size_of::<Self>() as u32;
        data.window = window;
        data.id = 1;
        data
    }
}

#[link(name = "shell32")]
extern "system" {
    fn Shell_NotifyIconW(command: u32, data: *const Notification) -> i32;
}
#[repr(C)]
struct Point {
    x: i32,
    y: i32,
}
#[link(name = "user32")]
extern "system" {
    fn CreatePopupMenu() -> isize;
    fn AppendMenuW(menu: isize, flags: u32, id: usize, text: *const u16) -> i32;
    fn DestroyMenu(menu: isize) -> i32;
    fn SetMenuDefaultItem(menu: isize, id: u32, position: u32) -> i32;
    fn TrackPopupMenu(
        menu: isize,
        flags: u32,
        x: i32,
        y: i32,
        reserved: i32,
        owner: isize,
        rect: *const u8,
    ) -> u32;
    fn GetCursorPos(point: *mut Point) -> i32;
    fn SetForegroundWindow(window: isize) -> i32;
    fn PostMessageW(window: isize, msg: u32, w: usize, l: isize) -> i32;
}

#[no_mangle]
pub extern "system" fn tray_add(window: isize, icon: isize) -> i32 {
    let mut data = Notification::new(window);
    data.flags = 7; // NIF_MESSAGE | NIF_ICON | NIF_TIP
    data.message = 0x8001;
    data.icon = icon;
    for (out, ch) in data.tip.iter_mut().zip("Wallpapo".encode_utf16()) {
        *out = ch;
    }
    unsafe { Shell_NotifyIconW(0, &data) }
}

#[no_mangle]
pub extern "system" fn tray_remove(window: isize) {
    unsafe {
        Shell_NotifyIconW(2, &Notification::new(window));
    }
}

/// # Safety
/// Text pointers must reference NUL-terminated UTF-16 strings for the duration of this call.
#[no_mangle]
pub unsafe extern "system" fn tray_notify(window: isize, title: *const u16, message: *const u16) {
    unsafe fn text<const N: usize>(target: &mut [u16; N], source: *const u16) {
        if source.is_null() {
            return;
        }
        for (i, out) in target.iter_mut().take(N - 1).enumerate() {
            let ch = unsafe { *source.add(i) };
            if ch == 0 {
                break;
            }
            *out = ch;
        }
    }
    let mut data = Notification::new(window);
    unsafe {
        text(&mut data.title, title);
        text(&mut data.info, message);
    }
    data.flags = 16;
    data.info_flags = 1;
    data.timeout = 10000;
    unsafe {
        Shell_NotifyIconW(1, &data);
    }
}

/// # Safety
/// Each label must be NUL-terminated UTF-16 and valid for this call.
#[no_mangle]
pub unsafe extern "system" fn tray_menu(
    window: isize,
    paused: i32,
    autostart: i32,
    settings: *const u16,
    pause: *const u16,
    reload: *const u16,
    login: *const u16,
    exit: *const u16,
) -> u32 {
    unsafe {
        let menu = CreatePopupMenu();
        if menu == 0 {
            return 0;
        }
        for (index, label) in [settings, pause, reload, login, exit]
            .into_iter()
            .enumerate()
        {
            if index == 4 {
                AppendMenuW(menu, 0x800, 0, ptr::null());
            }
            let checked = (index == 1 && paused != 0) || (index == 3 && autostart != 0);
            AppendMenuW(menu, if checked { 8 } else { 0 }, index + 1, label);
        }
        SetMenuDefaultItem(menu, 1, 0);
        let mut p = Point { x: 0, y: 0 };
        GetCursorPos(&mut p);
        SetForegroundWindow(window);
        let command = TrackPopupMenu(menu, 0x100 | 2, p.x, p.y, 0, window, ptr::null());
        PostMessageW(window, 0, 0, 0);
        DestroyMenu(menu);
        command
    }
}
