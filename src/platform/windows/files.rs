// SPDX-License-Identifier: GPL-3.0-only

use std::path::Path;
use std::{fs, io};

/// Windows has no exchange, so the target is replaced atomically, its old file kept as a
/// backup beside the staged one, and the backup then takes the staged name.
pub(crate) fn swap(staged: &Path, target: &Path) -> io::Result<()> {
    use windows_sys::Win32::Storage::FileSystem::{
        MOVEFILE_WRITE_THROUGH, MoveFileExW, REPLACEFILE_WRITE_THROUGH, ReplaceFileW,
    };
    /// The target was moved to the backup name, but the replacement did not take its place.
    const ERROR_UNABLE_TO_MOVE_REPLACEMENT_2: i32 = 1177;

    let displaced = staged.with_extension("displaced");
    let (staged_w, target_w, displaced_w) = (
        verbatim_wide(staged)?,
        verbatim_wide(target)?,
        verbatim_wide(&displaced)?,
    );
    // SAFETY: The three NUL-terminated paths remain valid throughout the call.
    let replaced = unsafe {
        ReplaceFileW(
            target_w.as_ptr(),
            staged_w.as_ptr(),
            displaced_w.as_ptr(),
            REPLACEFILE_WRITE_THROUGH,
            std::ptr::null(),
            std::ptr::null(),
        )
    };
    if replaced == 0 {
        let error = io::Error::last_os_error();
        if error.raw_os_error() == Some(ERROR_UNABLE_TO_MOVE_REPLACEMENT_2) {
            // Put the old file back, unless another writer has already created the target.
            // SAFETY: Both NUL-terminated paths remain valid throughout the call.
            unsafe {
                MoveFileExW(
                    displaced_w.as_ptr(),
                    target_w.as_ptr(),
                    MOVEFILE_WRITE_THROUGH,
                )
            };
        }
        return Err(error);
    }
    fs::rename(&displaced, staged)
}

/// Win32 calls do not get the long-path handling of `std::fs`, so paths are passed as
/// NUL-terminated extended-length paths, which are not limited to `MAX_PATH`.
fn verbatim_wide(path: &Path) -> io::Result<Vec<u16>> {
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Component, Prefix};

    let absolute = std::path::absolute(path)?;
    let wide = absolute.as_os_str().encode_wide();
    let verbatim: Vec<u16> = match absolute.components().next() {
        Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_)) => {
            r"\\?\".encode_utf16().chain(wide).collect()
        }
        Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::UNC(..)) => {
            r"\\?\UNC".encode_utf16().chain(wide.skip(1)).collect()
        }
        _ => wide.collect(),
    };
    Ok(verbatim.into_iter().chain([0]).collect())
}
