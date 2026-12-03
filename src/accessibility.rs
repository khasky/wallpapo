use crate::{desktop::icon_list, Rect};
use std::{ffi::c_void, ptr};

#[repr(C)]
struct Guid(u32, u16, u16, [u8; 8]);
const ACCESSIBLE: Guid = Guid(
    0x618736e0,
    0x3c3d,
    0x11cf,
    [0x81, 0x0c, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71],
);

// A VARIANT with VT_I4 stores the child ID in the first word of its union.
// BRECORD (two pointers) determines the union size on Win64.
#[repr(C)]
struct ChildId {
    tag: u16,
    reserved: [u16; 3],
    data: [usize; 2],
}

#[repr(C)]
struct Accessible {
    methods: *const Methods,
}
#[repr(C)]
struct Methods {
    query: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut Accessible) -> u32,
    dispatch: [usize; 4],
    parent: usize,
    count: unsafe extern "system" fn(*mut Accessible, *mut i32) -> i32,
    child_to_select: [usize; 13],
    location: unsafe extern "system" fn(
        *mut Accessible,
        *mut i32,
        *mut i32,
        *mut i32,
        *mut i32,
        ChildId,
    ) -> i32,
}
#[link(name = "oleacc")]
extern "system" {
    fn AccessibleObjectFromWindow(
        window: isize,
        object: u32,
        iid: *const Guid,
        result: *mut *mut c_void,
    ) -> i32;
}

struct List(*mut Accessible);
impl Drop for List {
    fn drop(&mut self) {
        unsafe {
            ((*(*self.0).methods).release)(self.0);
        }
    }
}

// Negative return values distinguish an inaccessible list from hidden icons.
/// # Safety
/// For nonzero capacity the caller must supply space for that many rectangles.
#[no_mangle]
pub unsafe extern "system" fn read_desktop_icons(buffer: *mut Rect, capacity: usize) -> i32 {
    let hwnd = icon_list();
    if hwnd == 0 {
        return -1;
    }
    if unsafe { super::IsWindowVisible(hwnd) } == 0 {
        return -2;
    }
    let mut raw = ptr::null_mut();
    let hr = unsafe { AccessibleObjectFromWindow(hwnd, 0xffff_fffc, &ACCESSIBLE, &mut raw) };
    if hr < 0 || raw.is_null() {
        return if hr < 0 { hr } else { -3 };
    }
    let list = List(raw.cast());
    let methods = unsafe { &*(*list.0).methods };
    let mut count = 0;
    if unsafe { (methods.count)(list.0, &mut count) } < 0 || count < 0 {
        return -4;
    }
    if count as usize > capacity {
        return count;
    }
    let mut written = 0;
    for index in 0..count {
        let id = ChildId {
            tag: 3,
            reserved: [0; 3],
            data: [index as usize + 1, 0],
        };
        let (mut x, mut y, mut w, mut h) = (0, 0, 0, 0);
        if unsafe { (methods.location)(list.0, &mut x, &mut y, &mut w, &mut h, id) } != 0
            || w <= 0
            || h <= 0
        {
            // MSAA may include a non-item child (for example a hidden list header).
            continue;
        }
        unsafe {
            buffer.add(written).write(Rect {
                left: x,
                top: y,
                right: x.saturating_add(w),
                bottom: y.saturating_add(h),
            });
        }
        written += 1;
    }
    if written == 0 && count != 0 {
        -5
    } else {
        written as i32
    }
}
