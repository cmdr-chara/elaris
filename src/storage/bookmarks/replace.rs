// SPDX-License-Identifier: GPL-3.0-only

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use tempfile::TempDir;

use super::create_private_atomic;

/// Stages a synced replacement in a private sibling directory. That directory
/// doubles as the recovery location for the exact file displaced by the swap.
pub(super) struct PreparedSave(TempDir);

impl PreparedSave {
    pub(super) fn new(path: &Path, bytes: &[u8]) -> io::Result<Self> {
        let parent = path
            .parent()
            .ok_or_else(|| io::Error::other("Missing bookmarks folder"))?;
        let mut builder = tempfile::Builder::new();
        builder.prefix("bookmarks-recovery-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(fs::Permissions::from_mode(0o700));
        }
        let dir = builder.tempdir_in(parent)?;
        create_private_atomic(&dir.path().join("bookmarks.toml"), bytes, "bookmarks")?;
        Ok(Self(dir))
    }

    /// Swaps rather than overwrites. Only discard the displaced entry when its
    /// contents still match the snapshot read by the browser.
    pub(super) fn commit(self, path: &Path, expected: &str) -> io::Result<Option<PathBuf>> {
        let staged = self.0.path().join("bookmarks.toml");
        if let Err(error) = swap(&staged, path) {
            let displaced = staged.with_extension("displaced");
            if fs::symlink_metadata(&displaced).is_err() {
                return Err(error);
            }
            // A partial swap moved the old file aside; keep it rather than delete it with the directory.
            let recovery_dir = self.0.keep();
            if let Ok(directory) = File::open(recovery_dir) {
                let _ = directory.sync_all();
            }
            return Err(io::Error::new(
                error.kind(),
                format!(
                    "{error}; the previous bookmarks file was kept at {}",
                    displaced.display()
                ),
            ));
        }
        // Never recursively delete what the other writer put at the destination.
        let recovery_dir = self.0.keep();
        if let Some(parent) = path.parent()
            && let Ok(directory) = File::open(parent)
        {
            let _ = directory.sync_all();
        }
        if fs::symlink_metadata(&staged).is_ok_and(|metadata| metadata.is_file())
            && fs::read_to_string(&staged).is_ok_and(|contents| contents == expected)
            && fs::remove_file(&staged).is_ok()
        {
            let _ = fs::remove_dir(&recovery_dir);
            return Ok(None);
        }
        if let Ok(directory) = File::open(recovery_dir) {
            let _ = directory.sync_all();
        }
        Ok(Some(staged))
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn swap(staged: &Path, target: &Path) -> io::Result<()> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    let staged = CString::new(staged.as_os_str().as_bytes())?;
    let target = CString::new(target.as_os_str().as_bytes())?;
    // SAFETY: The two NUL-terminated paths remain valid throughout the call.
    let result = unsafe {
        #[cfg(target_os = "linux")]
        {
            libc::renameat2(
                libc::AT_FDCWD,
                staged.as_ptr(),
                libc::AT_FDCWD,
                target.as_ptr(),
                libc::RENAME_EXCHANGE,
            )
        }
        #[cfg(target_os = "macos")]
        {
            libc::renamex_np(staged.as_ptr(), target.as_ptr(), libc::RENAME_SWAP)
        }
    };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(windows)]
use crate::platform::windows::files::swap;

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn swap(_: &Path, _: &Path) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "This platform does not support safe bookmark replacement",
    ))
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos", windows)))]
mod tests {
    use super::*;

    #[test]
    fn the_exact_overlapping_editor_save_is_recoverable() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("bookmarks.toml");
        fs::write(&target, "loaded snapshot").unwrap();
        let prepared = PreparedSave::new(&target, b"browser edit").unwrap();

        let editor = dir.path().join("editor.tmp");
        fs::write(&editor, b"external edit\xff").unwrap();
        fs::rename(&editor, &target).unwrap();

        let recovery = prepared
            .commit(&target, "loaded snapshot")
            .unwrap()
            .unwrap();
        assert_eq!(fs::read(&recovery).unwrap(), b"external edit\xff");
        assert_eq!(fs::read_to_string(&target).unwrap(), "browser edit");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(recovery.parent().unwrap())
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o700);
        }
    }

    #[test]
    fn the_normal_save_does_not_leave_a_recovery_copy() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("bookmarks.toml");
        fs::write(&target, "loaded snapshot").unwrap();
        let prepared = PreparedSave::new(&target, b"browser edit").unwrap();
        assert_eq!(prepared.commit(&target, "loaded snapshot").unwrap(), None);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[cfg(windows)]
    #[test]
    fn a_save_beyond_max_path_succeeds() {
        let dir = tempfile::tempdir().unwrap();
        let parent = dir.path().join("a".repeat(150)).join("b".repeat(150));
        fs::create_dir_all(&parent).unwrap();
        let target = parent.join("bookmarks.toml");
        fs::write(&target, "loaded snapshot").unwrap();
        let prepared = PreparedSave::new(&target, b"browser edit").unwrap();
        assert_eq!(prepared.commit(&target, "loaded snapshot").unwrap(), None);
        assert_eq!(fs::read_to_string(&target).unwrap(), "browser edit");
    }

    #[test]
    fn an_external_delete_is_not_undone_by_the_browser() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("bookmarks.toml");
        fs::write(&target, "loaded snapshot").unwrap();
        let prepared = PreparedSave::new(&target, b"browser edit").unwrap();
        fs::remove_file(&target).unwrap();
        assert!(prepared.commit(&target, "loaded snapshot").is_err());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
