// SPDX-License-Identifier: MIT
//! Performing renames safely: two phases through temporary names (so swaps and case-only
//! changes work), rollback on failure, and a journal for undo.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use windows::Win32::Storage::FileSystem::{MOVE_FILE_FLAGS, MoveFileExW};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Journal {
    /// (renamed-to, original) pairs of the last batch.
    pub done: Vec<(PathBuf, PathBuf)>,
}

fn long(p: &Path) -> Vec<u16> {
    let s = p.display().to_string();
    lbf_win::wide(&if s.starts_with(r"\\") { s } else { format!(r"\\?\{s}") })
}

fn mv(a: &Path, b: &Path) -> Result<(), String> {
    let (wa, wb) = (long(a), long(b));
    // SAFETY: NUL-terminated paths; no flags = fail if the target exists.
    unsafe { MoveFileExW(windows::core::PCWSTR(wa.as_ptr()), windows::core::PCWSTR(wb.as_ptr()), MOVE_FILE_FLAGS(0)) }.map_err(|e| e.message())
}

/// Renames every (from, to). Returns the journal of what was done and errors per item.
pub fn rename_all(pairs: &[(PathBuf, PathBuf)]) -> (Journal, Vec<(PathBuf, String)>) {
    let mut errors = Vec::new();
    let tag = std::process::id();
    // Phase 1: move every source to a unique temporary name in its folder.
    let mut staged: Vec<(PathBuf, PathBuf, PathBuf)> = Vec::new(); // (from, tmp, to)
    for (i, (from, to)) in pairs.iter().enumerate() {
        let tmp = from.with_file_name(format!(".lbfrename-{tag}-{i}.tmp"));
        match mv(from, &tmp) {
            Ok(()) => staged.push((from.clone(), tmp, to.clone())),
            Err(e) => errors.push((from.clone(), e)),
        }
    }
    // Phase 2: temporary → final; on failure put the original name back.
    let mut journal = Journal::default();
    for (from, tmp, to) in staged {
        match mv(&tmp, &to) {
            Ok(()) => journal.done.push((to, from)),
            Err(e) => {
                let _ = mv(&tmp, &from);
                errors.push((from, e));
            }
        }
    }
    (journal, errors)
}

/// Reverses a journal (renamed → original).
pub fn undo(j: &Journal) -> (Journal, Vec<(PathBuf, String)>) {
    let pairs: Vec<(PathBuf, PathBuf)> = j.done.iter().map(|(now, was)| (now.clone(), was.clone())).collect();
    rename_all(&pairs)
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
        let (j, errs) = rename_all(&pairs);
        assert!(errs.is_empty(), "{errs:?}");
        assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), "B");
        assert_eq!(std::fs::read_to_string(d.join("b.txt")).unwrap(), "A");
        let names: Vec<String> = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert!(names.contains(&"photo.jpg".to_string()));
        let (_, errs) = undo(&j);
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
        let (_, errs) = rename_all(&[(d.join("x.txt"), d.join("y.txt"))]);
        assert_eq!(errs.len(), 1);
        assert_eq!(std::fs::read_to_string(d.join("x.txt")).unwrap(), "X");
        assert_eq!(std::fs::read_to_string(d.join("y.txt")).unwrap(), "Y");
        let _ = std::fs::remove_dir_all(&d);
    }
}
