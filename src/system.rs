//! Win32 services used by the host: monitors, autostart, clipboard, dialogs and processes.

use crate::util::{
    data_dir, exe_path, file_time_now, log, pcwstr, profile, wide, DOTNET_TICKS_AT_FILETIME_EPOCH,
};
use crate::Rect;
use std::{
    fs,
    path::{Path, PathBuf},
};
use windows::{
    core::{Interface, BOOL, HSTRING, PCWSTR, PWSTR},
    Win32::{
        Foundation::{CloseHandle, HANDLE, HGLOBAL, HWND, LPARAM, MAX_PATH, RECT},
        Graphics::{
            Gdi::{
                EnumDisplayMonitors, GetMonitorInfoW, BITMAPINFOHEADER, BI_RGB, HDC, HMONITOR,
                MONITORINFO,
            },
            Imaging::{
                CLSID_WICImagingFactory, GUID_WICPixelFormat32bppBGRA, IWICImagingFactory,
                WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom,
                WICDecodeMetadataCacheOnDemand,
            },
        },
        System::{
            Com::{CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ},
            DataExchange::{
                CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW,
                SetClipboardData,
            },
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
                TH32CS_SNAPPROCESS,
            },
            Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE},
            Ole::{CF_DIB, CF_HDROP},
            Registry::{
                RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ,
                RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
            },
            RemoteDesktop::{
                WTSFreeMemory, WTSQuerySessionInformationW, WTSSessionInfo,
                WTS_CURRENT_SERVER_HANDLE, WTS_CURRENT_SESSION,
            },
            Threading::{
                OpenProcess, QueryFullProcessImageNameW, WaitForSingleObject, PROCESS_NAME_WIN32,
                PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
            },
        },
        UI::{
            Shell::{
                Common::COMDLG_FILTERSPEC, FOLDERID_Pictures, FOLDERID_Startup, FileOpenDialog,
                IFileOpenDialog, IShellLinkW, ShellExecuteW, ShellLink, DROPFILES,
                FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
            },
            WindowsAndMessaging::{
                GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
                SM_YVIRTUALSCREEN, SW_SHOWNORMAL,
            },
        },
    },
};

// ---------------------------------------------------------------- monitors

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Monitor {
    pub bounds: Rect,
    pub primary: bool,
}

pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        let list = unsafe { &mut *(data.0 as *mut Vec<Monitor>) };
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if unsafe { GetMonitorInfoW(m, &mut info) }.as_bool() {
            let r = info.rcMonitor;
            list.push(Monitor {
                bounds: Rect {
                    left: r.left,
                    top: r.top,
                    right: r.right,
                    bottom: r.bottom,
                },
                primary: info.dwFlags & 1 != 0,
            });
        }
        true.into()
    }
    let mut list: Vec<Monitor> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut list as *mut _ as isize));
    }
    list
}

pub fn primary_monitor() -> Option<Rect> {
    monitors().into_iter().find(|m| m.primary).map(|m| m.bounds)
}

pub fn virtual_screen() -> Rect {
    unsafe {
        let (x, y) = (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
        );
        Rect {
            left: x,
            top: y,
            right: x + GetSystemMetrics(SM_CXVIRTUALSCREEN),
            bottom: y + GetSystemMetrics(SM_CYVIRTUALSCREEN),
        }
    }
}

// ---------------------------------------------------------------- registry

pub fn reg_string(key: &str, name: &str) -> Option<String> {
    let (key, name) = (wide(key), wide(name));
    let mut buf = vec![0u16; 2048];
    let mut size = (buf.len() * 2) as u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            pcwstr(&key),
            pcwstr(&name),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    r.is_ok().then(|| {
        let len = (size as usize / 2).saturating_sub(1);
        String::from_utf16_lossy(&buf[..len])
    })
}

pub fn reg_dword(key: &str, name: &str) -> Option<u32> {
    let (key, name) = (wide(key), wide(name));
    let mut value = 0u32;
    let mut size = 4u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            pcwstr(&key),
            pcwstr(&name),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut value as *mut u32).cast()),
            Some(&mut size),
        )
    };
    r.is_ok().then_some(value)
}

// ---------------------------------------------------------------- autostart

pub const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub const RUN_NAME: &str = "Wallpapo";

fn shortcut_path() -> Option<PathBuf> {
    crate::util::known_folder(&FOLDERID_Startup).map(|p| p.join("Wallpapo.lnk"))
}

fn run_command() -> String {
    format!("\"{}\" --autostart", exe_path().display())
}

pub fn run_value() -> String {
    if profile().isolated {
        return String::new();
    }
    reg_string(RUN_KEY, RUN_NAME).unwrap_or_default()
}

fn set_run_value() -> windows::core::Result<()> {
    let (key, name, value) = (wide(RUN_KEY), wide(RUN_NAME), wide(run_command()));
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            pcwstr(&key),
            pcwstr(&name),
            REG_SZ.0,
            Some(value.as_ptr().cast()),
            (value.len() * 2) as u32,
        )
        .ok()
    }
}

fn delete_run_value() {
    let (key, name) = (wide(RUN_KEY), wide(RUN_NAME));
    unsafe {
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, pcwstr(&key), pcwstr(&name));
    }
}

fn shell_link() -> windows::core::Result<IShellLinkW> {
    unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) }
}

fn shortcut_enabled() -> bool {
    let Some(path) = shortcut_path().filter(|p| p.exists()) else {
        return false;
    };
    (|| -> windows::core::Result<bool> {
        let link = shell_link()?;
        let file: IPersistFile = link.cast()?;
        unsafe {
            file.Load(&HSTRING::from(path.as_os_str()), STGM_READ)?;
            let mut target = [0u16; MAX_PATH as usize];
            link.GetPath(&mut target, std::ptr::null_mut(), 0)?;
            let mut args = [0u16; 1024];
            link.GetArguments(&mut args)?;
            let s = |b: &[u16]| {
                String::from_utf16_lossy(&b[..b.iter().position(|&c| c == 0).unwrap_or(b.len())])
            };
            Ok(
                s(&target).eq_ignore_ascii_case(&exe_path().to_string_lossy())
                    && s(&args).to_ascii_lowercase().contains("--autostart"),
            )
        }
    })()
    .unwrap_or(false)
}

fn create_shortcut() -> bool {
    let Some(path) = shortcut_path() else {
        return false;
    };
    let result = (|| -> windows::core::Result<()> {
        let link = shell_link()?;
        let exe = exe_path();
        unsafe {
            link.SetPath(&HSTRING::from(exe.as_os_str()))?;
            link.SetArguments(&HSTRING::from("--autostart"))?;
            if let Some(dir) = exe.parent() {
                link.SetWorkingDirectory(&HSTRING::from(dir.as_os_str()))?;
            }
            link.SetIconLocation(&HSTRING::from(exe.as_os_str()), 0)?;
            link.SetDescription(&HSTRING::from("Wallpapo"))?;
            link.cast::<IPersistFile>()?
                .Save(&HSTRING::from(path.as_os_str()), true)
        }
    })();
    if let Err(e) = &result {
        log(format!("Failed to create the Startup folder shortcut: {e}"));
    }
    result.is_ok() && path.exists()
}

pub fn is_autostart() -> bool {
    shortcut_enabled()
        || run_value()
            .to_lowercase()
            .contains(&exe_path().to_string_lossy().to_lowercase())
}

pub fn set_autostart(on: bool) {
    if profile().isolated {
        return;
    }
    if on {
        let shortcut = create_shortcut();
        if shortcut {
            delete_run_value();
        } else if let Err(e) = set_run_value() {
            log(format!("Failed to enable autostart: {e}"));
            return;
        }
        stamp(&enabled_stamp());
        log(if shortcut {
            "Autostart enabled (Startup folder)"
        } else {
            "Autostart enabled (Run key fallback)"
        });
    } else {
        delete_run_value();
        if let Some(p) = shortcut_path() {
            let _ = fs::remove_file(p);
        }
        log(if is_autostart() {
            "Failed to disable autostart; the entry still exists"
        } else {
            "Autostart disabled"
        });
    }
}

/// Moves a legacy Run entry to the Startup folder, or repairs its arguments.
pub fn migrate_autostart() {
    if !is_autostart() || run_value().is_empty() {
        return;
    }
    if create_shortcut() {
        delete_run_value();
        log("Autostart moved to the current user's Startup folder");
    } else if !run_value().contains("--autostart") {
        let _ = set_run_value();
    }
}

// ---- Detects a login where autostart was blocked (for example by security software).

fn launched_stamp() -> PathBuf {
    data_dir().join("autostart.last")
}
fn enabled_stamp() -> PathBuf {
    data_dir().join("autostart.enabled")
}

/// Stamps are .NET ticks for compatibility with earlier releases.
fn stamp(path: &Path) {
    let _ = fs::create_dir_all(data_dir());
    let _ = fs::write(
        path,
        (file_time_now() + DOTNET_TICKS_AT_FILETIME_EPOCH).to_string(),
    );
}

fn read_stamp(path: &Path) -> i64 {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| s.trim().parse::<i64>().ok())
        .map_or(i64::MIN, |t| t - DOTNET_TICKS_AT_FILETIME_EPOCH)
}

pub fn mark_autostart_launch() {
    stamp(&launched_stamp());
}

/// FILETIME of this session's logon.
fn logon_time() -> Option<i64> {
    unsafe {
        let mut buf = PWSTR::null();
        let mut bytes = 0u32;
        WTSQuerySessionInformationW(
            Some(WTS_CURRENT_SERVER_HANDLE),
            WTS_CURRENT_SESSION,
            WTSSessionInfo,
            &mut buf,
            &mut bytes,
        )
        .ok()?;
        // WTSINFOW.LogonTime sits at byte offset 200.
        let value =
            (bytes >= 216).then(|| (buf.0 as *const u8).add(200).cast::<i64>().read_unaligned());
        WTSFreeMemory(buf.0.cast());
        value.filter(|&t| t > 0)
    }
}

fn process_names() -> Vec<(u32, String)> {
    let mut out = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return out;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut ok = Process32FirstW(snap, &mut entry).is_ok();
        while ok {
            let n = &entry.szExeFile;
            let len = n.iter().position(|&c| c == 0).unwrap_or(n.len());
            out.push((entry.th32ProcessID, String::from_utf16_lossy(&n[..len])));
            ok = Process32NextW(snap, &mut entry).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}

fn security_software() -> String {
    const KNOWN: [(&str, &str); 7] = [
        ("HipsTray.exe", "Huorong Security"),
        ("HipsDaemon.exe", "Huorong Security"),
        ("360Tray.exe", "360 Total Security"),
        ("360sd.exe", "360 Antivirus"),
        ("QQPCTray.exe", "Tencent PC Manager"),
        ("kxetray.exe", "Kingsoft Antivirus"),
        ("2345SafeTray.exe", "2345 Security Guard"),
    ];
    let running = process_names();
    KNOWN
        .iter()
        .find(|(exe, _)| running.iter().any(|(_, n)| n.eq_ignore_ascii_case(exe)))
        .map_or(String::new(), |(_, name)| name.to_string())
}

/// None when autostart is fine; otherwise the name of the running security
/// software that probably blocked it ("" when unknown).
pub fn blocked_autostart() -> Option<String> {
    if !is_autostart() {
        return None;
    }
    let logon = logon_time()?;
    const MINUTE: i64 = 600_000_000;
    if file_time_now() - logon < 3 * MINUTE
        || read_stamp(&enabled_stamp()) > logon
        || read_stamp(&launched_stamp()) > logon
    {
        return None;
    }
    let software = security_software();
    log(format!(
        "Autostart did not run at this login{}",
        if software.is_empty() {
            String::new()
        } else {
            format!("; running security software: {software}")
        }
    ));
    Some(software)
}

// ---------------------------------------------------------------- processes

/// Asks the instance started from this exact executable to exit, waiting up to 10 seconds.
pub fn stop_installed(signal: impl Fn() -> bool) -> i32 {
    let exe = exe_path();
    let name = exe
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let me = std::process::id();
    for (pid, n) in process_names() {
        if pid == me || !n.eq_ignore_ascii_case(&name) {
            continue;
        }
        unsafe {
            let Ok(h) = OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                false,
                pid,
            ) else {
                return 1;
            };
            let mut buf = [0u16; 32768];
            let mut len = buf.len() as u32;
            let same = QueryFullProcessImageNameW(
                h,
                PROCESS_NAME_WIN32,
                PWSTR(buf.as_mut_ptr()),
                &mut len,
            )
            .is_ok()
                && String::from_utf16_lossy(&buf[..len as usize])
                    .eq_ignore_ascii_case(&exe.to_string_lossy());
            let result = if !same {
                0
            } else if !signal() || WaitForSingleObject(h, 10_000).0 != 0 {
                1
            } else {
                0
            };
            let _ = CloseHandle(h);
            if result != 0 {
                return result;
            }
        }
    }
    0
}

pub fn shell_open(file: &str, params: Option<&str>) {
    let (file, verb) = (wide(file), wide("open"));
    let params = params.map(wide);
    unsafe {
        ShellExecuteW(
            None,
            pcwstr(&verb),
            pcwstr(&file),
            params.as_ref().map_or(PCWSTR::null(), |p| pcwstr(p)),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

// ---------------------------------------------------------------- dialogs

/// Lets the user pick a theme folder, or an HTML/ZIP file.
pub fn pick_theme(owner: HWND, folder: bool) -> Option<PathBuf> {
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let options = dialog.GetOptions().ok()?;
        let extra = if folder {
            FOS_PICKFOLDERS
        } else {
            FOS_FILEMUSTEXIST
        };
        dialog
            .SetOptions(options | extra | FOS_FORCEFILESYSTEM)
            .ok()?;
        let (name, spec) = (wide("Theme HTML or ZIP"), wide("*.html;*.htm;*.zip"));
        if !folder {
            dialog
                .SetFileTypes(&[COMDLG_FILTERSPEC {
                    pszName: pcwstr(&name),
                    pszSpec: pcwstr(&spec),
                }])
                .ok()?;
        }
        dialog.Show(Some(owner)).ok()?;
        let item = dialog.GetResult().ok()?;
        let path = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let text = path.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(path.0 as _));
        text.map(PathBuf::from)
    }
}

// ---------------------------------------------------------------- sharing

pub fn share_folder() -> PathBuf {
    crate::util::known_folder(&FOLDERID_Pictures)
        .unwrap_or_else(|| data_dir().to_path_buf())
        .join("Wallpapo")
}

fn global(bytes: &[u8]) -> Option<HGLOBAL> {
    unsafe {
        let h = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).ok()?;
        let p = GlobalLock(h);
        if p.is_null() {
            return None;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), p.cast(), bytes.len());
        let _ = GlobalUnlock(h);
        Some(h)
    }
}

/// Bottom-up 32-bit DIB decoded from PNG bytes through WIC.
pub fn png_to_dib(png: &[u8]) -> Option<Vec<u8>> {
    unsafe {
        let wic: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let stream = wic.CreateStream().ok()?;
        stream.InitializeFromMemory(png).ok()?;
        let decoder = wic
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let converter = wic.CreateFormatConverter().ok()?;
        converter
            .Initialize(
                &frame,
                &GUID_WICPixelFormat32bppBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;
        let (mut w, mut h) = (0u32, 0u32);
        converter.GetSize(&mut w, &mut h).ok()?;
        let stride = w as usize * 4;
        let mut pixels = vec![0u8; stride * h as usize];
        converter
            .CopyPixels(std::ptr::null(), stride as u32, &mut pixels)
            .ok()?;
        let header = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: h as i32,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            biSizeImage: pixels.len() as u32,
            ..Default::default()
        };
        let mut dib = std::slice::from_raw_parts(
            (&header as *const BITMAPINFOHEADER).cast::<u8>(),
            header.biSize as usize,
        )
        .to_vec();
        for row in pixels.chunks(stride).rev() {
            dib.extend_from_slice(row);
        }
        Some(dib)
    }
}

fn with_clipboard(owner: HWND, fill: impl FnOnce()) -> bool {
    unsafe {
        if OpenClipboard(Some(owner)).is_err() {
            return false;
        }
        let _ = EmptyClipboard();
        fill();
        let _ = CloseClipboard();
    }
    true
}

/// Puts the image on the clipboard as a bitmap (for chat apps) and PNG (for browsers and Office).
pub fn copy_image(owner: HWND, png: &[u8]) -> bool {
    let dib = png_to_dib(png);
    with_clipboard(owner, || unsafe {
        if let Some(h) = dib.as_deref().and_then(global) {
            let _ = SetClipboardData(CF_DIB.0.into(), Some(HANDLE(h.0)));
        }
        let format = RegisterClipboardFormatW(&HSTRING::from("PNG"));
        if let Some(h) = global(png) {
            let _ = SetClipboardData(format, Some(HANDLE(h.0)));
        }
    })
}

/// Puts a file on the clipboard so it can be pasted into a chat window.
pub fn copy_file(owner: HWND, path: &Path) -> bool {
    let header = DROPFILES {
        pFiles: std::mem::size_of::<DROPFILES>() as u32,
        fWide: true.into(),
        ..Default::default()
    };
    let mut bytes = unsafe {
        std::slice::from_raw_parts(
            (&header as *const DROPFILES).cast::<u8>(),
            std::mem::size_of::<DROPFILES>(),
        )
    }
    .to_vec();
    for unit in wide(path.as_os_str()).into_iter().chain([0]) {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    with_clipboard(owner, || unsafe {
        if let Some(h) = global(&bytes) {
            let _ = SetClipboardData(CF_HDROP.0.into(), Some(HANDLE(h.0)));
        }
    })
}
