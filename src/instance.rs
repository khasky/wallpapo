use std::{cell::RefCell, ptr};
type Handle = isize;
const COMMANDS: [&str; 3] = ["Exit", "Menu", "Settings"];

#[link(name = "kernel32")]
extern "system" {
    fn CreateMutexW(attributes: *const u8, owner: i32, name: *const u16) -> Handle;
    fn CreateEventW(attributes: *const u8, manual: i32, initial: i32, name: *const u16) -> Handle;
    fn OpenEventW(access: u32, inherit: i32, name: *const u16) -> Handle;
    fn SetEvent(event: Handle) -> i32;
    fn WaitForSingleObject(object: Handle, milliseconds: u32) -> u32;
    fn CloseHandle(object: Handle) -> i32;
    fn GetLastError() -> u32;
}

#[link(name = "user32")]
extern "system" {
    fn AllowSetForegroundWindow(process: u32) -> i32;
}

struct Owned(Handle);
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

struct Session {
    events: Vec<Owned>,
    _singleton: Owned,
}

thread_local! { static ACTIVE: RefCell<Option<Session>> = const { RefCell::new(None) }; }

// The managed host supplies the normalized profile suffix as counted UTF-16.
unsafe fn name(suffix: *const u16, length: usize, object: &str) -> Vec<u16> {
    let units = unsafe { std::slice::from_raw_parts(suffix, length) };
    format!("Local\\Wallpapo_{object}")
        .encode_utf16()
        .chain(units.iter().copied())
        .chain([0])
        .collect()
}

fn signal(handle: Handle) -> i32 {
    unsafe {
        AllowSetForegroundWindow(u32::MAX);
        SetEvent(handle)
    }
}

/// # Safety
/// suffix must reference length initialized UTF-16 code units.
#[no_mangle]
pub unsafe extern "system" fn instance_start(
    suffix: *const u16,
    length: usize,
    silent: i32,
) -> i32 {
    let mut events = Vec::with_capacity(COMMANDS.len());
    for cmd in COMMANDS {
        let key = unsafe { name(suffix, length, cmd) };
        let handle = unsafe { CreateEventW(ptr::null(), 0, 0, key.as_ptr()) };
        if handle == 0 {
            return -1;
        }
        events.push(Owned(handle));
    }
    // Create events before the mutex so a simultaneous second launch can signal immediately.
    let key = unsafe { name(suffix, length, "Singleton") };
    let handle = unsafe { CreateMutexW(ptr::null(), 0, key.as_ptr()) };
    let exists = unsafe { GetLastError() } == 183;
    if handle == 0 {
        return -1;
    }
    let singleton = Owned(handle);
    if exists {
        if silent == 0 {
            signal(events[2].0);
        }
        return 0;
    }
    ACTIVE.with(|state| {
        *state.borrow_mut() = Some(Session {
            events,
            _singleton: singleton,
        })
    });
    1
}

/// # Safety
/// suffix must reference length initialized UTF-16 code units.
#[no_mangle]
pub unsafe extern "system" fn instance_signal(
    suffix: *const u16,
    length: usize,
    command: usize,
) -> i32 {
    let Some(cmd) = COMMANDS.get(command) else {
        return 0;
    };
    let key = unsafe { name(suffix, length, cmd) };
    let handle = unsafe { OpenEventW(2, 0, key.as_ptr()) };
    if handle == 0 {
        return 0;
    }
    let event = Owned(handle);
    signal(event.0)
}

#[no_mangle]
pub extern "system" fn instance_poll() -> u32 {
    ACTIVE.with(|s| {
        s.borrow().as_ref().map_or(0, |session| {
            session.events.iter().enumerate().fold(0, |flags, (i, h)| {
                if unsafe { WaitForSingleObject(h.0, 0) } == 0 {
                    flags | (1 << i)
                } else {
                    flags
                }
            })
        })
    })
}

#[no_mangle]
pub extern "system" fn instance_close() {
    ACTIVE.with(|s| s.borrow_mut().take());
}
