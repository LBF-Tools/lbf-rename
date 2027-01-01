// SPDX-License-Identifier: MIT
//! Performing renames safely: two phases through temporary names (so swaps and case-only
//! changes work), rollback on failure, and a journal for undo.
//!
//! Folders and things inside them can be renamed together: the deepest names change first, so that every path is
//! still valid when its turn comes, and undo goes the other way.

use lbf_core::settings as cfg;
use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};
use windows::Win32::Storage::FileSystem::{MOVE_FILE_FLAGS, MoveFileExW};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Journal {
    /// (renamed-to, original) pairs of the last batch, in the order they were done.
    pub done: Vec<(PathBuf, PathBuf)>,
}

/// What a batch has under temporary names, written before it starts. Still there at the next start: the batch was
/// cut off (power failure, crash) and [`recover`] puts the original names back.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Pending {
    /// (temporary, original).
    staged: Vec<(PathBuf, PathBuf)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    /// For renaming.
    DeepestFirst,
    /// For undoing.
    ShallowestFirst,
}

fn long(p: &Path) -> Vec<u16> {
    let s = p.display().to_string().replace('/', "\\");
    lbf_win::wide(&match s.strip_prefix(r"\\") {
        Some(r) if r.starts_with(r"?\") || r.starts_with(r".\") => s,
        Some(share) => format!(r"\\?\UNC\{share}"),
        None => format!(r"\\?\{s}"),
    })
}

fn mv(a: &Path, b: &Path) -> Result<(), String> {
    let (wa, wb) = (long(a), long(b));
    // SAFETY: NUL-terminated paths; no flags = fail if the target exists.
    unsafe { MoveFileExW(windows::core::PCWSTR(wa.as_ptr()), windows::core::PCWSTR(wb.as_ptr()), MOVE_FILE_FLAGS(0)) }.map_err(|e| e.message())
}

/// Gives a file its original name back or, when another file has it now, a free one next to it: `name (2).txt`.
/// Never leaves the temporary name.
fn restore(tmp: &Path, original: &Path) -> Option<PathBuf> {
    if mv(tmp, original).is_ok() {
        return Some(original.to_path_buf());
    }
    let stem = original.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = original.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (2..1000).map(|n| original.with_file_name(format!("{stem} ({n}){ext}"))).find(|p| mv(tmp, p).is_ok())
}

/// Renames every (from, to). Returns the journal of what was done and errors per item. `pending` is a file that
/// remembers the temporary names while the batch runs.
pub fn rename_all(pairs: &[(PathBuf, PathBuf)], order: Order, pending: Option<&Path>) -> (Journal, Vec<(PathBuf, String)>) {
    let mut errors = Vec::new();
    let mut journal = Journal::default();
    let depth = |p: &Path| p.components().filter(|c| matches!(c, Component::Normal(_))).count();
    let mut depths: Vec<usize> = pairs.iter().map(|(f, _)| depth(f)).collect();
    depths.sort_unstable();
    depths.dedup();
    if order == Order::DeepestFirst {
        depths.reverse();
    }
    let tag = std::process::id();
    for level in depths {
        let batch: Vec<(PathBuf, PathBuf, PathBuf)> = pairs
            .iter()
            .enumerate()
            .filter(|(_, (from, _))| depth(from) == level)
            .map(|(i, (from, to))| (from.clone(), from.with_file_name(format!(".lbfrename-{tag}-{i}.tmp")), to.clone()))
            .collect();
        if let Some(p) = pending {
            let staged = batch.iter().map(|(from, tmp, _)| (tmp.clone(), from.clone())).collect();
            if let Err(e) = cfg::save(p, &Pending { staged }) {
                // Without the note a power failure could cost names: better not to start.
                errors.extend(batch.iter().map(|(from, _, _)| (from.clone(), e.to_string())));
                continue;
            }
        }
        // Nothing in this batch has the new name now: one step is enough. (Fails if the disk has it after all.)
        let sources: std::collections::HashSet<String> = batch.iter().map(|(from, _, _)| from.display().to_string().to_lowercase()).collect();
        // Phase 1: the others to a unique temporary name in their folder.
        let mut staged = Vec::new();
        for (from, tmp, to) in batch {
            if !sources.contains(&to.display().to_string().to_lowercase()) {
                match mv(&from, &to) {
                    Ok(()) => journal.done.push((to, from)),
                    Err(e) => errors.push((from, e)),
                }
                continue;
            }
            match mv(&from, &tmp) {
                Ok(()) => staged.push((from, tmp, to)),
                Err(e) => errors.push((from, e)),
            }
        }
        // Phase 2: temporary → final. What fails gets its name back after the others are through, when that name has
        // become free or is known to be taken.
        let mut failed = Vec::new();
        for (from, tmp, to) in staged {
            match mv(&tmp, &to) {
                Ok(()) => journal.done.push((to, from)),
                Err(e) => failed.push((from, tmp, e)),
            }
        }
        for (from, tmp, e) in failed {
            match restore(&tmp, &from) {
                Some(p) if p == from => errors.push((from, e)),
                Some(p) => {
                    errors.push((from.clone(), format!("{e} → {}", p.file_name().unwrap_or_default().to_string_lossy())));
                    journal.done.push((p, from));
                }
                None => errors.push((from, format!("{e} → {}", tmp.display()))),
            }
        }
    }
    if let Some(p) = pending {
        let _ = std::fs::remove_file(p);
    }
    (journal, errors)
}

/// Keeps the journal of the last batch for "Undo". If that fails, an older one must not be undone in its place.
pub fn keep_journal(file: &Path, j: &Journal) {
    if cfg::save(file, j).is_err() {
        // It is not replaced because another program held it before: read it again, then it is.
        let _: Journal = cfg::load(file);
        if cfg::save(file, j).is_err() {
            let _ = std::fs::remove_file(file);
        }
    }
}

/// Reverses a journal (renamed → original).
pub fn undo(j: &Journal, pending: Option<&Path>) -> (Journal, Vec<(PathBuf, String)>) {
    rename_all(&j.done, Order::ShallowestFirst, pending)
}

/// After a batch that was cut off: gives files still under a temporary name their original one. Returns how many.
pub fn recover(pending: &Path) -> usize {
    if !pending.exists() {
        return 0;
    }
    let p: Pending = cfg::load(pending);
    if p.staged.is_empty() && cfg::save(pending, &p).is_err() {
        return 0; // another program holds the note: next time
    }
    let n = p.staged.iter().filter(|(tmp, from)| tmp.exists() && restore(tmp, from).is_some()).count();
    let _ = std::fs::remove_file(pending);
    n
}

/// Where a path is after a batch: renamed itself, or inside a folder that was.
pub fn relocate(path: &Path, j: &Journal) -> PathBuf {
    let mut p = path.to_path_buf();
    // Every level of a path is renamed at most once in a batch: after a swap, 1 → 2 must not go on to 2 → 1.
    let mut settled = Vec::new();
    for (now, was) in &j.done {
        let level = was.components().count();
        if !settled.contains(&level)
            && let Ok(rest) = p.strip_prefix(was).map(Path::to_path_buf)
        {
            p = if rest.as_os_str().is_empty() { now.clone() } else { now.join(rest) };
            settled.push(level);
        }
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swap_case_only_and_undo() {
        let d = std::env::temp_dir().join(format!("lbfrename-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("a.txt"), "A").unwrap();
        std::fs::write(d.join("b.txt"), "B").unwrap();
        std::fs::write(d.join("photo.JPG"), "P").unwrap();
        // Swap a and b, and change only the case of photo.JPG.
        let pairs = vec![(d.join("a.txt"), d.join("b.txt")), (d.join("b.txt"), d.join("a.txt")), (d.join("photo.JPG"), d.join("photo.jpg"))];
        let (j, errs) = rename_all(&pairs, Order::DeepestFirst, None);
        assert!(errs.is_empty(), "{errs:?}");
        assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), "B");
        assert_eq!(std::fs::read_to_string(d.join("b.txt")).unwrap(), "A");
        let names: Vec<String> = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert!(names.contains(&"photo.jpg".to_string()));
        let (_, errs) = undo(&j, None);
        assert!(errs.is_empty());
        assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), "A");
        let names: Vec<String> = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert!(names.contains(&"photo.JPG".to_string()));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn existing_target_is_not_overwritten() {
        let d = std::env::temp_dir().join(format!("lbfrename-test2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("x.txt"), "X").unwrap();
        std::fs::write(d.join("y.txt"), "Y").unwrap();
        let (_, errs) = rename_all(&[(d.join("x.txt"), d.join("y.txt"))], Order::DeepestFirst, None);
        assert_eq!(errs.len(), 1);
        assert_eq!(std::fs::read_to_string(d.join("x.txt")).unwrap(), "X");
        assert_eq!(std::fs::read_to_string(d.join("y.txt")).unwrap(), "Y");
        let _ = std::fs::remove_dir_all(&d);
    }
}
#[cfg(test)]
mod nested_and_failing {
    use super::*;
    fn dir(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lbfrename-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    fn names(d: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }
    #[test]
    fn folder_and_file_inside_it() {
        let d = dir("nest");
        std::fs::create_dir_all(d.join("Old")).unwrap();
        std::fs::write(d.join("Old/a.txt"), "A").unwrap();
        let (j, e) = rename_all(&[(d.join("Old"), d.join("New")), (d.join("Old/a.txt"), d.join("Old/b.txt"))], Order::DeepestFirst, None);
        assert!(e.is_empty(), "{e:?}");
        assert_eq!(names(&d.join("New")), ["b.txt"]);
        let (_, e) = undo(&j, None);
        assert!(e.is_empty(), "{e:?}");
        assert_eq!(names(&d.join("Old")), ["a.txt"]);
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn no_file_is_left_with_a_temporary_name() {
        // c exists, so b cannot become c and keeps its name, so a cannot become b: both are reported, nothing changes.
        let d = dir("chain");
        for n in ["a", "b", "c"] {
            std::fs::write(d.join(n), n).unwrap();
        }
        let (_, e) = rename_all(&[(d.join("a"), d.join("b")), (d.join("b"), d.join("c"))], Order::DeepestFirst, None);
        assert_eq!(e.len(), 2);
        assert_eq!(names(&d), ["a", "b", "c"]);
        for n in ["a", "b", "c"] {
            assert_eq!(std::fs::read_to_string(d.join(n)).unwrap(), n);
        }
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn a_batch_that_was_cut_off_is_repaired() {
        let d = dir("cut");
        let pending = d.join("pending.toml");
        std::fs::write(d.join(".lbfrename-1-0.tmp"), "A").unwrap();
        std::fs::write(d.join("نامه.txt"), "other").unwrap();
        std::fs::write(d.join(".lbfrename-1-1.tmp"), "B").unwrap();
        let staged = vec![
            (d.join(".lbfrename-1-0.tmp"), d.join("a.txt")),
            (d.join(".lbfrename-1-1.tmp"), d.join("نامه.txt")),
            (d.join(".lbfrename-1-2.tmp"), d.join("c")),
        ];
        cfg::save(&pending, &Pending { staged }).unwrap();
        // A backup program holds the note: it has to survive.
        use std::os::windows::fs::OpenOptionsExt;
        let lock = std::fs::OpenOptions::new().read(true).share_mode(4).open(&pending).unwrap(); // may be deleted, not read
        assert_eq!(recover(&pending), 0);
        drop(lock);
        assert_eq!(recover(&pending), 2);
        assert_eq!(names(&d), ["a.txt", "نامه (2).txt", "نامه.txt"]);
        assert_eq!(recover(&pending), 0);
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn undo_is_always_for_the_last_batch() {
        use std::os::windows::fs::OpenOptionsExt;
        let d = dir("journal");
        let file = d.join("undo.toml");
        let journal = |n: &str| Journal { done: vec![(d.join(n), d.join("before"))] };
        keep_journal(&file, &journal("one"));
        let lock = std::fs::OpenOptions::new().read(true).share_mode(0).open(&file).unwrap();
        assert!(cfg::load::<Journal>(&file).done.is_empty());
        drop(lock);
        keep_journal(&file, &journal("two"));
        assert_eq!(cfg::load::<Journal>(&file).done, journal("two").done);
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn the_note_is_gone_after_a_batch_and_paths_are_followed() {
        let d = dir("follow");
        let pending = d.join("pending.toml");
        std::fs::create_dir_all(d.join("Old").join("sub")).unwrap();
        for f in ["a.txt", "b.txt"] {
            std::fs::write(d.join("Old").join(f), f).unwrap();
        }
        let pairs =
            [(d.join("Old"), d.join("New")), (d.join("Old").join("a.txt"), d.join("Old").join("x.txt")), (d.join("Old").join("sub"), d.join("Old").join("s"))];
        let (j, e) = rename_all(&pairs, Order::DeepestFirst, Some(&pending));
        assert!(e.is_empty() && !pending.exists(), "{e:?}");
        assert_eq!(relocate(&d.join("Old").join("a.txt"), &j), d.join("New").join("x.txt"));
        assert_eq!(relocate(&d.join("Old").join("b.txt"), &j), d.join("New").join("b.txt"));
        assert_eq!(relocate(&d.join("Old").join("sub"), &j), d.join("New").join("s"));
        assert!(d.join("New").join("s").is_dir());
        let (back, e) = undo(&j, Some(&pending));
        assert!(e.is_empty(), "{e:?}");
        assert_eq!(relocate(&d.join("New").join("x.txt"), &back), d.join("Old").join("a.txt"));
        // Swapped names must not be followed twice.
        let swap = Journal { done: vec![(d.join("2"), d.join("1")), (d.join("1"), d.join("2"))] };
        assert_eq!(relocate(&d.join("1").join("f"), &swap), d.join("2").join("f"));
        assert_eq!((relocate(&d.join("1"), &swap), relocate(&d.join("2"), &swap)), (d.join("2"), d.join("1")));
        let _ = std::fs::remove_dir_all(&d);
    }
}
