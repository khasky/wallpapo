#[cfg(windows)]
use std::os::windows::ffi::OsStrExt;
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::OnceLock,
};
#[cfg(windows)]
use windows::{
    core::{GUID, PCWSTR},
    Win32::{
        Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE},
        System::{
            Com::CoCreateGuid,
            SystemInformation::{GetLocalTime, GetSystemTimeAsFileTime},
        },
        UI::{
            Shell::{SHGetKnownFolderPath, KF_FLAG_DEFAULT},
            WindowsAndMessaging::{MessageBoxW, MB_ICONWARNING, MB_OK},
        },
    },
};

pub const APP: &str = "Wallpapo";

/// NUL-terminated UTF-16 for Win32 calls.
#[cfg(windows)]
pub fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}

#[cfg(windows)]
pub fn pcwstr(w: &[u16]) -> PCWSTR {
    PCWSTR(w.as_ptr())
}

pub struct Profile {
    pub data_dir: PathBuf,
    pub isolated: bool,
    /// Distinguishes kernel object names of isolated profiles used for testing.
    pub suffix: String,
}

pub fn profile() -> &'static Profile {
    static PROFILE: OnceLock<Profile> = OnceLock::new();
    PROFILE.get_or_init(|| {
        let custom = std::env::var_os("WALLPAPO_PROFILE_DIR").filter(|v| !v.is_empty());
        match custom {
            Some(dir) => {
                let dir = std::path::absolute(PathBuf::from(dir)).unwrap_or_default();
                let key = dir.to_string_lossy().to_uppercase();
                let hash = sha256(key.as_bytes());
                let hex: String = hash.iter().map(|b| format!("{b:02X}")).collect();
                Profile {
                    data_dir: dir,
                    isolated: true,
                    suffix: format!("_Preview_{}", &hex[..24]),
                }
            }
            None => Profile {
                data_dir: default_data_dir(),
                isolated: false,
                suffix: "_Preview".into(),
            },
        }
    })
}

/// %LOCALAPPDATA%\\Wallpapo, ~/Library/Application Support/Wallpapo or $XDG_DATA_HOME/wallpapo.
fn default_data_dir() -> PathBuf {
    #[cfg(windows)]
    return known_folder(&windows::Win32::UI::Shell::FOLDERID_LocalAppData)
        .unwrap_or_default()
        .join(APP);
    #[cfg(target_os = "macos")]
    return home().join("Library/Application Support").join(APP);
    #[cfg(all(unix, not(target_os = "macos")))]
    return std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map_or_else(|| home().join(".local/share"), PathBuf::from)
        .join("wallpapo");
}

#[cfg(unix)]
pub fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
}

pub fn data_dir() -> &'static Path {
    &profile().data_dir
}

pub fn log_path() -> PathBuf {
    data_dir().join("host.log")
}

pub fn log(msg: impl AsRef<str>) {
    let _ = fs::create_dir_all(data_dir());
    if let Ok(mut f) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path())
    {
        let _ = write!(
            f,
            "{} {}\r\n",
            local_time("%Y-%m-%d %H:%M:%S"),
            msg.as_ref()
        );
    }
}

/// Formats the local time with %Y %m %d %H %M %S placeholders.
pub fn local_time(pattern: &str) -> String {
    let [y, mo, d, h, mi, s] = now_fields();
    pattern
        .replace("%Y", &format!("{y:04}"))
        .replace("%m", &format!("{mo:02}"))
        .replace("%d", &format!("{d:02}"))
        .replace("%H", &format!("{h:02}"))
        .replace("%M", &format!("{mi:02}"))
        .replace("%S", &format!("{s:02}"))
}

#[cfg(windows)]
fn now_fields() -> [i64; 6] {
    let t = unsafe { GetLocalTime() };
    [t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond].map(i64::from)
}

/// UTC elsewhere: the time zone database is not worth a dependency for log stamps.
#[cfg(not(windows))]
fn now_fields() -> [i64; 6] {
    civil(unix_ms().div_euclid(1000))
}

/// Calendar fields of a Unix time (proleptic Gregorian, UTC).
#[cfg_attr(windows, allow(dead_code))]
fn civil(secs: i64) -> [i64; 6] {
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    [y, m, d, rem / 3600, rem % 3600 / 60, rem % 60]
}

/// Current UTC time as a Windows FILETIME value (100 ns since 1601).
#[cfg(windows)]
pub fn file_time_now() -> i64 {
    let ft = unsafe { GetSystemTimeAsFileTime() };
    (i64::from(ft.dwHighDateTime) << 32) | i64::from(ft.dwLowDateTime)
}

/// .NET DateTime ticks start at year 1; kept for compatibility with older stamp files.
pub const DOTNET_TICKS_AT_FILETIME_EPOCH: i64 = 504_911_232_000_000_000;

pub fn unix_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// 32 lowercase hex digits, like .NET Guid.ToString("N").
pub fn guid_n() -> String {
    format!("{:032x}", random_u128())
}

pub fn random_below(n: u32) -> u32 {
    (random_u128() % u128::from(n)) as u32
}

#[cfg(windows)]
fn random_u128() -> u128 {
    let g: GUID = unsafe { CoCreateGuid() }.unwrap_or_default();
    g.to_u128()
}

#[cfg(unix)]
fn random_u128() -> u128 {
    let mut b = [0u8; 16];
    if fs::File::open("/dev/urandom")
        .and_then(|mut f| std::io::Read::read_exact(&mut f, &mut b))
        .is_err()
    {
        b = (unix_ms() as u128 ^ u128::from(std::process::id()) << 64).to_le_bytes();
    }
    u128::from_le_bytes(b)
}

#[cfg(windows)]
pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut out = [0u8; 32];
    unsafe {
        let _ = BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut out);
    }
    out
}

#[cfg(not(windows))]
pub fn sha256(data: &[u8]) -> [u8; 32] {
    sha256_soft(data)
}

/// FIPS 180-4 SHA-256; the OS hash is used on Windows, this one elsewhere.
#[cfg_attr(windows, allow(dead_code))]
fn sha256_soft(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    for block in msg.chunks(64) {
        let mut w = [0u32; 64];
        for (i, c) in block.chunks(4).enumerate() {
            w[i] = u32::from_be_bytes([c[0], c[1], c[2], c[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let mut v = h;
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7]
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            let t2 = s0.wrapping_add(maj);
            v = [
                t1.wrapping_add(t2),
                v[0],
                v[1],
                v[2],
                v[3].wrapping_add(t1),
                v[4],
                v[5],
                v[6],
            ];
        }
        for (a, b) in h.iter_mut().zip(v) {
            *a = a.wrapping_add(b);
        }
    }
    let mut out = [0u8; 32];
    for (o, v) in out.chunks_mut(4).zip(h) {
        o.copy_from_slice(&v.to_be_bytes());
    }
    out
}

#[test]
fn portable_helpers_match_reference() {
    for input in [&b""[..], b"abc", &[7u8; 200]] {
        assert_eq!(sha256_soft(input), sha256(input));
    }
    assert_eq!(
        sha256_soft(b"abc")[..4],
        [0xba, 0x78, 0x16, 0xbf],
        "FIPS 180-4 test vector"
    );
    assert_eq!(civil(0), [1970, 1, 1, 0, 0, 0]);
    assert_eq!(civil(951_782_400 + 3661), [2000, 2, 29, 1, 1, 1]);
}

#[cfg(windows)]
pub fn known_folder(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as _));
        s.map(PathBuf::from)
    }
}

pub fn exe_path() -> PathBuf {
    std::env::current_exe().unwrap_or_default()
}

#[cfg(windows)]
pub fn message_box(owner: windows::Win32::Foundation::HWND, text: &str) {
    let text = wide(text);
    let title = wide(APP);
    unsafe {
        MessageBoxW(
            Some(owner),
            pcwstr(&text),
            pcwstr(&title),
            MB_OK | MB_ICONWARNING,
        );
    }
}

pub fn base64_decode(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in input.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b'\r' | b'\n' | b' ' => continue,
            _ => return None,
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Some(out)
}

/// Decodes the payload of a data URL, or a bare base64 string.
pub fn data_url_bytes(s: &str) -> Option<Vec<u8>> {
    base64_decode(s.split_once(',').map_or(s, |(_, b)| b))
}

pub fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && bytes[i + 1].is_ascii_hexdigit()
            && bytes[i + 2].is_ascii_hexdigit()
        {
            out.push(u8::from_str_radix(&s[i + 1..i + 3], 16).unwrap_or(0));
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn percent_encode(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

#[derive(Debug, PartialEq)]
pub struct Url<'a> {
    pub scheme: String,
    pub host: String,
    pub default_port: bool,
    /// Authority with scheme, e.g. "https://a.local".
    pub origin: String,
    /// Path without query or fragment, still percent-encoded.
    pub path: &'a str,
}

pub fn parse_url(url: &str) -> Option<Url<'_>> {
    let (scheme, rest) = url.split_once(':')?;
    let scheme = scheme.to_ascii_lowercase();
    let Some(rest) = rest.strip_prefix("//") else {
        return Some(Url {
            scheme,
            host: String::new(),
            default_port: true,
            origin: String::new(),
            path: "",
        });
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    if authority.contains('@') {
        return None;
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) if p.bytes().all(|c| c.is_ascii_digit()) => (h, Some(p)),
        _ => (authority, None),
    };
    let default_port = match port {
        None | Some("") => true,
        Some(p) => scheme == "https" && p.trim_start_matches('0') == "443",
    };
    let after = &rest[end..];
    let path_end = after.find(['?', '#']).unwrap_or(after.len());
    let host = host.to_ascii_lowercase();
    let origin = if default_port {
        format!("{scheme}://{host}")
    } else {
        format!("{scheme}://{authority}")
    };
    Some(Url {
        scheme,
        host,
        default_port,
        origin,
        path: if path_end == 0 {
            "/"
        } else {
            &after[..path_end]
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decodes_base64_and_urls() {
        assert_eq!(data_url_bytes("data:x;base64,aGk=").unwrap(), b"hi");
        assert_eq!(percent_decode("a%20b%2"), "a b%2");
        let u = parse_url("https://Local-1.themes.local/a%20b/c.js?x#y").unwrap();
        assert_eq!(u.host, "local-1.themes.local");
        assert!(u.default_port);
        assert_eq!(u.path, "/a%20b/c.js");
        assert_eq!(u.origin, "https://local-1.themes.local");
        assert!(!parse_url("https://x.local:8443/").unwrap().default_port);
        assert_eq!(parse_url("data:text/plain,hi").unwrap().scheme, "data");
    }
}
