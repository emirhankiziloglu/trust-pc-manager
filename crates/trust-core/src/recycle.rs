//! Recycle Bin: send, empty, size, and restore of exactly what we sent.

use std::path::{Path, PathBuf};
use windows::Win32::UI::Shell::*;
use windows::core::PCWSTR;

use crate::util::{from_ms, wide};
use crate::{Error, Result};

/// Moves files or folders to the Recycle Bin. When Windows cannot recycle something (too big,
/// drive without a bin) it asks the user itself before deleting for good.
/// Returns the paths that are really gone.
pub fn send(paths: &[PathBuf]) -> Result<Vec<PathBuf>> {
    let mut gone = vec![];
    for chunk in paths.chunks(200) {
        let mut list: Vec<u16> = vec![];
        for p in chunk.iter().filter(|p| p.is_absolute()) {
            list.extend(wide(p));
        }
        if list.is_empty() {
            continue;
        }
        list.push(0);
        let mut op = SHFILEOPSTRUCTW {
            wFunc: FO_DELETE,
            pFrom: PCWSTR(list.as_ptr()),
            fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING | FOF_NOERRORUI).0 as u16,
            ..Default::default()
        };
        unsafe { SHFileOperationW(&mut op) };
        gone.extend(chunk.iter().filter(|p| std::fs::symlink_metadata(p).is_err()).cloned());
    }
    Ok(gone)
}

/// (items, bytes) over all drives.
pub fn size() -> Result<(u64, u64)> {
    let mut info = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    unsafe { SHQueryRecycleBinW(PCWSTR::null(), &mut info)? };
    Ok((info.i64NumItems.max(0) as u64, info.i64Size.max(0) as u64))
}

pub fn empty() -> Result<()> {
    if size()?.0 == 0 {
        return Ok(());
    }
    unsafe { SHEmptyRecycleBinW(None, PCWSTR::null(), SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND)? };
    Ok(())
}

struct BinItem {
    original: PathBuf,
    deleted: std::time::SystemTime,
    info: PathBuf,
    data: PathBuf,
}

/// Parses a `$I` file: version, size, deletion FILETIME, then the original path.
fn parse_info(bytes: &[u8]) -> Option<(PathBuf, std::time::SystemTime)> {
    let u64_at = |i: usize| Some(u64::from_le_bytes(bytes.get(i..i + 8)?.try_into().ok()?));
    let name = match u64_at(0)? {
        1 => bytes.get(24..)?,
        2 => bytes.get(28..)?,
        _ => return None,
    };
    let units: Vec<u16> = name.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    let ms = (u64_at(16)? / 10_000).checked_sub(11_644_473_600_000)?;
    Some((PathBuf::from(crate::util::from_wide(&units)), from_ms(ms)))
}

fn bin_items(drive: &Path) -> Vec<BinItem> {
    let mut out = vec![];
    // Only our own SID folder is readable, the others fail and are skipped.
    let Ok(sids) = std::fs::read_dir(drive.join("$Recycle.Bin")) else { return out };
    for sid in sids.flatten() {
        let Ok(files) = std::fs::read_dir(sid.path()) else { continue };
        for f in files.flatten() {
            let name = f.file_name().to_string_lossy().into_owned();
            let Some(tail) = name.strip_prefix("$I") else { continue };
            let data = sid.path().join(format!("$R{tail}"));
            let Some((original, deleted)) = std::fs::read(f.path()).ok().and_then(|b| parse_info(&b)) else { continue };
            if std::fs::symlink_metadata(&data).is_ok() {
                out.push(BinItem { original, deleted, info: f.path(), data });
            }
        }
    }
    out
}

/// Puts items back where they were. Never overwrites a file that exists there now.
/// `since` (ms) skips older deletions of the same path. Returns what could not be restored.
pub fn restore(paths: &[PathBuf], since: u64) -> Result<Vec<PathBuf>> {
    let mut drives: Vec<PathBuf> = paths.iter().filter_map(|p| p.ancestors().last().map(Into::into)).collect();
    drives.sort();
    drives.dedup();
    let mut items: Vec<BinItem> = drives.iter().flat_map(|d| bin_items(d)).collect();
    items.sort_by_key(|i| std::cmp::Reverse(i.deleted));
    // $I times are whole-ish seconds on some systems: allow a small margin.
    let since = from_ms(since.saturating_sub(120_000));
    let mut failed = vec![];
    for p in paths {
        let hit = items.iter().find(|i| crate::safety::same_path(&i.original, p) && i.deleted >= since);
        let ok = hit.is_some_and(|i| {
            if std::fs::symlink_metadata(p).is_ok() {
                return false;
            }
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let moved = std::fs::rename(&i.data, p).is_ok();
            if moved {
                let _ = std::fs::remove_file(&i.info);
            }
            moved
        });
        if !ok {
            failed.push(p.clone());
        }
    }
    if !paths.is_empty() && failed.len() == paths.len() {
        return Err(Error::NotFound(failed[0].display().to_string()));
    }
    Ok(failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn send_and_restore_a_real_file() {
        let tmp = tempfile::tempdir().unwrap();
        // tempdir may be an 8.3 path, the bin stores the long one.
        let dir = crate::safety::strip_verbatim(&std::fs::canonicalize(tmp.path()).unwrap());
        let file = dir.join("geri al ş.txt");
        std::fs::write(&file, "merhaba").unwrap();
        let t = crate::util::now_ms();
        assert_eq!(send(std::slice::from_ref(&file)).unwrap(), std::slice::from_ref(&file));
        assert!(!file.exists());
        assert!(restore(std::slice::from_ref(&file), t).unwrap().is_empty());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "merhaba");
        // Nothing left to restore, and an existing file is not overwritten.
        assert!(restore(std::slice::from_ref(&file), t).is_err());
    }

    #[test]
    fn garbage_info_is_ignored() {
        assert!(parse_info(&[]).is_none());
        assert!(parse_info(&[2, 0, 0, 0, 0, 0, 0, 0, 1]).is_none());
        assert!(parse_info(&[9u8; 64]).is_none());
    }
}
