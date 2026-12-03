use crate::Rect;
use std::{ffi::CStr, ptr, thread, time::Duration};

type Hwnd = isize;

thread_local! {
    static WALLPAPERS: std::cell::RefCell<Vec<Hwnd>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Attachment {
    pub parent: Hwnd,
    pub anchor: Hwnd,
    pub shell: Hwnd,
}

#[repr(C)]
struct Point {
    x: i32,
    y: i32,
}

#[link(name = "user32")]
extern "system" {
    fn FindWindowExA(parent: Hwnd, after: Hwnd, class: *const i8, title: *const i8) -> Hwnd;
    fn EnumWindows(callback: extern "system" fn(Hwnd, isize) -> i32, context: isize) -> i32;
    fn SendMessageTimeoutW(
        window: Hwnd,
        msg: u32,
        w: usize,
        l: isize,
        flags: u32,
        ms: u32,
        result: *mut usize,
    ) -> isize;
    fn GetWindowLongW(window: Hwnd, index: i32) -> i32;
    fn SetWindowLongW(window: Hwnd, index: i32, value: i32) -> i32;
    fn SetLayeredWindowAttributes(window: Hwnd, color: u32, alpha: u8, flags: u32) -> i32;
    fn SetParent(window: Hwnd, parent: Hwnd) -> Hwnd;
    fn GetParent(window: Hwnd) -> Hwnd;
    fn GetWindow(window: Hwnd, command: u32) -> Hwnd;
    fn IsWindow(window: Hwnd) -> i32;
    fn RedrawWindow(window: Hwnd, rect: *const Rect, region: isize, flags: u32) -> i32;
    fn ScreenToClient(window: Hwnd, point: *mut Point) -> i32;
    fn SetWindowPos(window: Hwnd, after: Hwnd, x: i32, y: i32, w: i32, h: i32, flags: u32) -> i32;
}

fn child(parent: Hwnd, after: Hwnd, class: &CStr) -> Hwnd {
    unsafe { FindWindowExA(parent, after, class.as_ptr(), ptr::null()) }
}

extern "system" fn locate_icons(window: Hwnd, context: isize) -> i32 {
    if child(window, 0, c"SHELLDLL_DefView") == 0 {
        return 1;
    }
    unsafe {
        *(context as *mut Hwnd) = window;
    }
    0
}

fn icon_host() -> Hwnd {
    let shell = child(0, 0, c"Progman");
    if shell != 0 && child(shell, 0, c"SHELLDLL_DefView") != 0 {
        return shell;
    }
    let mut host: Hwnd = 0;
    unsafe {
        EnumWindows(locate_icons, (&mut host as *mut Hwnd) as isize);
    }
    host
}

pub(super) fn icon_list() -> Hwnd {
    let host = icon_host();
    if host == 0 {
        return 0;
    }
    let view = child(host, 0, c"SHELLDLL_DefView");
    if view == 0 {
        return 0;
    }
    child(view, 0, c"SysListView32")
}

fn classic_worker() -> Hwnd {
    let host = icon_host();
    if host == 0 {
        0
    } else {
        child(0, host, c"WorkerW")
    }
}

fn ensure_worker(shell: Hwnd, find: impl Fn() -> Hwnd) -> Hwnd {
    let existing = find();
    if existing != 0 {
        return existing;
    }
    let mut result = 0;
    // Explorer creates the wallpaper layer asynchronously.
    unsafe {
        SendMessageTimeoutW(shell, 0x052c, 0xd, 1, 2, 1000, &mut result);
    }
    for _ in 0..20 {
        let worker = find();
        if worker != 0 {
            return worker;
        }
        thread::sleep(Duration::from_millis(100));
    }
    find()
}

fn wallpaper_layer(mode: i32) -> Option<Attachment> {
    let shell = child(0, 0, c"Progman");
    if shell == 0 {
        return None;
    }
    let icons = child(shell, 0, c"SHELLDLL_DefView");
    let (parent, anchor) = if icons == 0 {
        (ensure_worker(shell, classic_worker), 0)
    } else {
        let worker = ensure_worker(shell, || child(shell, 0, c"WorkerW"));
        let list = child(icons, 0, c"SysListView32");
        match mode {
            1 => (worker, 0),
            2 if list != 0 => (icons, list),
            _ => (shell, icons),
        }
    };
    (parent != 0).then_some(Attachment {
        parent,
        anchor,
        shell,
    })
}

#[no_mangle]
pub extern "system" fn attach_wallpaper(window: Hwnd, screen: Rect, mode: i32) -> Attachment {
    let Some(layer) = wallpaper_layer(mode) else {
        return Attachment::default();
    };
    let mut pos = Point {
        x: screen.left,
        y: screen.top,
    };
    unsafe {
        if ScreenToClient(layer.parent, &mut pos) == 0 {
            return Attachment::default();
        }
        let style = GetWindowLongW(window, -16);
        let ex = GetWindowLongW(window, -20);
        if layer.anchor != 0 {
            SetWindowLongW(window, -20, ex | 0x80000);
            if SetLayeredWindowAttributes(window, 0, 255, 2) == 0 {
                SetWindowLongW(window, -20, ex);
                return Attachment::default();
            }
        }
        let original_parent = GetParent(window);
        const POPUP_CAPTION_FRAME: i32 = (0x80000000u32 | 0xc00000 | 0x40000) as i32;
        const CHILD_VISIBLE: i32 = 0x40000000 | 0x10000000;
        SetWindowLongW(window, -16, style & !POPUP_CAPTION_FRAME | CHILD_VISIBLE);
        SetParent(window, layer.parent);
        if GetParent(window) == layer.parent
            && SetWindowPos(
                window,
                layer.anchor,
                pos.x,
                pos.y,
                screen.right - screen.left,
                screen.bottom - screen.top,
                0x10 | 0x20 | 0x40,
            ) != 0
        {
            WALLPAPERS.with(|windows| windows.borrow_mut().push(window));
            return layer;
        }
        SetParent(window, original_parent);
        SetWindowLongW(window, -16, style);
        SetWindowLongW(window, -20, ex);
    }
    Attachment::default()
}

#[no_mangle]
pub extern "system" fn maintain_wallpaper(window: Hwnd, layer: Attachment) {
    if window == 0 || layer.anchor == 0 {
        return;
    }
    unsafe {
        if IsWindow(layer.anchor) == 0 || GetParent(window) != layer.parent {
            return;
        }
        let mut sibling = GetWindow(layer.anchor, 2);
        while sibling != window && WALLPAPERS.with(|windows| windows.borrow().contains(&sibling)) {
            sibling = GetWindow(sibling, 2);
        }
        const REORDER: u32 = 0x01 | 0x02 | 0x10;
        if sibling != window {
            SetWindowPos(window, layer.anchor, 0, 0, 0, 0, REORDER);
        }
        if layer.parent == layer.shell {
            // A replacement wallpaper surface may be above the icons. Move just
            // those surfaces; rotating multiple bottom workers can loop forever.
            let mut sibling = GetWindow(layer.anchor, 3);
            while sibling != 0 {
                let previous = GetWindow(sibling, 3);
                let mut name = [0u16; 64];
                let len = super::GetClassNameW(sibling, name.as_mut_ptr(), 64);
                if name[..len as usize]
                    .iter()
                    .copied()
                    .eq("WorkerW".encode_utf16())
                {
                    SetWindowPos(sibling, 1, 0, 0, 0, 0, REORDER);
                }
                sibling = previous;
            }
        }
    }
}

#[no_mangle]
pub extern "system" fn forget_wallpaper(window: Hwnd) {
    WALLPAPERS.with(|windows| windows.borrow_mut().retain(|&w| w != window));
}

#[no_mangle]
pub extern "system" fn detach_wallpaper(window: Hwnd, layer: Attachment) {
    forget_wallpaper(window);
    unsafe {
        if window != 0 && layer.parent != 0 && GetParent(window) == layer.parent {
            SetParent(window, 0);
        }
        if layer.parent != 0 && IsWindow(layer.parent) != 0 {
            RedrawWindow(layer.parent, ptr::null(), 0, 0x01 | 0x04 | 0x80 | 0x100);
        }
    }
}
