//! Keeps private keys out of Time Machine, where a copy would stay long after the original is gone.

use std::{io, path::Path};

/// The mark that `tmutil addexclusion` sets. It stays with the file when it is moved.
#[cfg(target_os = "macos")]
const MARK: &std::ffi::CStr = c"com.apple.metadata:com_apple_backup_excludeItem";
/// The text `com.apple.backupd` as a binary property list.
#[cfg(target_os = "macos")]
const BY: &[u8] = b"bplist00_\x10\x11com.apple.backupd\x08\0\0\0\0\0\0\x01\x01\0\0\0\0\0\0\0\x01\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\x1c";

#[cfg(target_os = "macos")]
pub fn exclude(file: &Path) -> io::Result<()> {
    let path = std::ffi::CString::new(file.as_os_str().as_encoded_bytes())?;
    // SAFETY: both names end with a zero and the length of the value is passed along.
    let set = unsafe { libc::setxattr(path.as_ptr(), MARK.as_ptr(), BY.as_ptr().cast(), BY.len(), 0, libc::XATTR_NOFOLLOW) };
    (set == 0).then_some(()).ok_or_else(io::Error::last_os_error)
}

#[cfg(not(target_os = "macos"))]
pub fn exclude(_: &Path) -> io::Result<()> {
    Ok(())
}
