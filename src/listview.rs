//! Fallback icon reader: asks the desktop ListView for item rectangles through
//! cross-process messages when Active Accessibility is unavailable.

use crate::{desktop::icon_list, Rect};
use std::ffi::c_void;
use windows::Win32::{
    Foundation::{CloseHandle, HANDLE, HWND, LPARAM, POINT, WPARAM},
    Graphics::Gdi::ClientToScreen,
    System::{
        Diagnostics::Debug::{ReadProcessMemory, WriteProcessMemory},
        Memory::{
            VirtualAllocEx, VirtualFreeEx, MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE,
        },
        Threading::{OpenProcess, PROCESS_VM_OPERATION, PROCESS_VM_READ, PROCESS_VM_WRITE},
    },
    UI::WindowsAndMessaging::{GetWindowThreadProcessId, IsWindow, IsWindowVisible, SendMessageW},
};

const LVM_GETITEMCOUNT: u32 = 0x1004;
const LVM_GETITEMRECT: u32 = 0x100E;

pub struct IconReader {
    list: HWND,
    process: HANDLE,
    memory: *mut c_void,
}

impl Default for IconReader {
    fn default() -> Self {
        Self {
            list: HWND::default(),
            process: HANDLE::default(),
            memory: std::ptr::null_mut(),
        }
    }
}

impl IconReader {
    fn open(&mut self) -> bool {
        self.close();
        self.list = HWND(icon_list() as _);
        if self.list.is_invalid() {
            return false;
        }
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(self.list, Some(&mut pid));
            let Ok(p) = OpenProcess(
                PROCESS_VM_OPERATION | PROCESS_VM_READ | PROCESS_VM_WRITE,
                false,
                pid,
            ) else {
                return false;
            };
            self.process = p;
            self.memory = VirtualAllocEx(p, None, 64, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
        }
        !self.memory.is_null()
    }

    /// Icon rectangles in screen coordinates and whether icons are visible.
    pub fn read(&mut self) -> Option<(Vec<Rect>, bool)> {
        unsafe {
            if (self.list.is_invalid()
                || self.memory.is_null()
                || !IsWindow(Some(self.list)).as_bool())
                && !self.open()
            {
                return None;
            }
            if !IsWindowVisible(self.list).as_bool() {
                return Some((Vec::new(), false));
            }
            let count = SendMessageW(self.list, LVM_GETITEMCOUNT, None, None).0;
            let mut origin = POINT::default();
            let _ = ClientToScreen(self.list, &mut origin);
            let mut result = Vec::new();
            for i in 0..count {
                // left = LVIR_BOUNDS: icon and label together.
                let mut r = Rect {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                };
                let size = std::mem::size_of::<Rect>();
                if WriteProcessMemory(
                    self.process,
                    self.memory,
                    (&r as *const Rect).cast(),
                    size,
                    None,
                )
                .is_err()
                {
                    self.close();
                    return None;
                }
                SendMessageW(
                    self.list,
                    LVM_GETITEMRECT,
                    Some(WPARAM(i as usize)),
                    Some(LPARAM(self.memory as isize)),
                );
                if ReadProcessMemory(
                    self.process,
                    self.memory,
                    (&mut r as *mut Rect).cast(),
                    size,
                    None,
                )
                .is_err()
                {
                    self.close();
                    return None;
                }
                result.push(Rect {
                    left: r.left + origin.x,
                    right: r.right + origin.x,
                    top: r.top + origin.y,
                    bottom: r.bottom + origin.y,
                });
            }
            Some((result, true))
        }
    }

    fn close(&mut self) {
        unsafe {
            if !self.memory.is_null() && !self.process.is_invalid() {
                let _ = VirtualFreeEx(self.process, self.memory, 0, MEM_RELEASE);
            }
            if !self.process.is_invalid() {
                let _ = CloseHandle(self.process);
            }
        }
        self.memory = std::ptr::null_mut();
        self.process = HANDLE::default();
    }
}

impl Drop for IconReader {
    fn drop(&mut self) {
        self.close();
    }
}
