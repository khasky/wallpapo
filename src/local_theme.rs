use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
#[cfg(windows)]
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;

const MEDIA: u64 = 100 * 1024 * 1024;
const STATIC: u64 = 20 * 1024 * 1024;
const MAX_FILES: usize = 160;
#[cfg(windows)]
const REPARSE: u32 = 0x400;
/// Opens the link itself instead of following it, so a link swapped in after the check is refused.
#[cfg(windows)]
const NO_FOLLOW: u32 = 0x20_0000;
#[cfg(target_os = "linux")]
const NO_FOLLOW: i32 = 0o400_000;
#[cfg(target_os = "macos")]
const NO_FOLLOW: i32 = 0x100;

/// Links (reparse points) are never followed out of the theme folder.
fn linked(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    return meta.file_attributes() & REPARSE != 0;
    #[cfg(unix)]
    return meta.file_type().is_symlink();
}

/// Hidden entries: the hidden attribute on Windows, a leading dot elsewhere.
fn hidden(meta: &fs::Metadata, name: &str) -> bool {
    #[cfg(windows)]
    {
        let _ = name;
        meta.file_attributes() & 2 != 0
    }
    #[cfg(unix)]
    {
        let _ = meta;
        name.starts_with('.')
    }
}

fn allowed_name(name: &str) -> bool {
    if name.is_empty()
        || name.starts_with('.')
        || name.ends_with('.')
        || name.eq_ignore_ascii_case("node_modules")
        || !name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
    {
        return false;
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    !matches!(stem.as_str(), "NUL" | "CON" | "AUX" | "PRN")
        && !(stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit())
}
fn limit(path: &Path) -> Option<u64> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "mp4" | "webm" => Some(MEDIA),
        "html" | "htm" | "js" | "mjs" | "css" | "json" | "png" | "jpg" | "jpeg" | "webp"
        | "gif" | "svg" | "ico" | "avif" | "woff" | "woff2" | "ttf" | "otf" | "glsl" | "vert"
        | "frag" | "txt" => Some(STATIC),
        _ => None,
    }
}
#[derive(Default)]
struct Budget {
    files: usize,
    bytes: u64,
    dirs: usize,
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn copy_tree(source: &Path, dest: &Path, budget: &mut Budget, depth: usize) -> io::Result<()> {
    if depth > 32 || budget.dirs >= 1024 {
        return Err(invalid("too many directories"));
    }
    budget.dirs += 1;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let filename = entry.file_name();
        let Some(name) = filename.to_str() else {
            continue;
        };
        if !allowed_name(name) {
            continue;
        }
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)?;
        if linked(&meta) || hidden(&meta, name) {
            continue;
        }
        let target = dest.join(name);
        if meta.is_dir() {
            fs::create_dir(&target)?;
            copy_tree(&path, &target, budget, depth + 1)?;
            continue;
        }
        let Some(cap) = limit(&path) else { continue };
        if !meta.is_file() {
            continue;
        }
        if budget.files >= MAX_FILES {
            return Err(invalid("too many files"));
        }
        let input = OpenOptions::new()
            .read(true)
            .custom_flags(NO_FOLLOW)
            .open(&path)?;
        let meta = input.metadata()?;
        if linked(&meta) {
            continue;
        }
        let permitted = cap.min(MEDIA - budget.bytes);
        if meta.len() > permitted {
            return Err(invalid("theme exceeds size limit"));
        }
        let mut out = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(target)?;
        let n = io::copy(&mut input.take(permitted + 1), &mut out)?;
        if n > permitted {
            return Err(invalid("theme grew beyond size limit"));
        }
        budget.files += 1;
        budget.bytes += n;
    }
    Ok(())
}

// The caller supplies a fresh revision directory. Only a complete revision
// can be referenced from the catalog; an existing revision is never replaced.
pub(crate) fn snapshot(entry: &Path, destination: &Path) -> io::Result<()> {
    let name = entry
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| invalid("invalid entry"))?;
    if !allowed_name(name)
        || !matches!(
            entry
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase()
                .as_str(),
            "htm" | "html"
        )
    {
        return Err(invalid("select an HTML entry"));
    }
    let source = entry
        .parent()
        .ok_or_else(|| invalid("missing source folder"))?;
    if linked(&fs::symlink_metadata(source)?) || linked(&fs::symlink_metadata(entry)?) {
        return Err(invalid("linked entry"));
    }
    let parent = destination
        .parent()
        .ok_or_else(|| invalid("missing destination folder"))?;
    let root = source.canonicalize()?;
    if parent.canonicalize()?.starts_with(&root) {
        return Err(invalid("destination inside source"));
    }
    fs::create_dir(destination)?;
    let result = copy_tree(&root, destination, &mut Budget::default(), 0)
        .and_then(|_| File::open(destination.join(name)).map(drop));
    if result.is_err() {
        let _ = fs::remove_dir_all(destination);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    #[test]
    fn preserves_previous_revision_when_reload_exceeds_limit() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!(
                "import-test-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
        let input = root.join("source");
        fs::create_dir_all(&input).unwrap();
        let entry = input.join("index.html");
        fs::write(&entry, "v1").unwrap();
        fs::write(input.join("install.exe"), "ignored").unwrap();
        fs::create_dir(input.join(".git")).unwrap();
        let v1 = root.join("v1");
        snapshot(&entry, &v1).unwrap();
        assert!(!v1.join("install.exe").exists() && !v1.join(".git").exists());
        fs::write(&entry, "v2").unwrap();
        let v2 = root.join("v2");
        snapshot(&entry, &v2).unwrap();
        assert_eq!(fs::read_to_string(v2.join("index.html")).unwrap(), "v2");
        File::create(input.join("large.png"))
            .unwrap()
            .set_len(STATIC + 1)
            .unwrap();
        assert!(snapshot(&entry, &root.join("v3")).is_err());
        assert!(!root.join("v3").exists());
        assert_eq!(fs::read_to_string(v1.join("index.html")).unwrap(), "v1");
        fs::remove_dir_all(root).unwrap();
    }
}
