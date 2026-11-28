//! Cloud "files on demand" placeholders (ADR-0010).
//!
//! SP-7 proved that *opening* an online-only OneDrive file for read downloads it, and that
//! `FILE_FLAG_OPEN_NO_RECALL` is ignored. Therefore **every** content read in Kairo must go
//! through [`open_for_read`], which re-checks attributes with an attribute-only query first.

use std::fs::File;
use std::io;
use std::path::Path;

pub const FILE_ATTRIBUTE_OFFLINE: u32 = 0x0000_1000;
pub const FILE_ATTRIBUTE_RECALL_ON_OPEN: u32 = 0x0004_0000;
pub const FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;

pub fn is_cloud_placeholder(attrs: u32) -> bool {
    attrs
        & (FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS
            | FILE_ATTRIBUTE_RECALL_ON_OPEN
            | FILE_ATTRIBUTE_OFFLINE)
        != 0
}

#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    #[error("online-only cloud file; reading it would download it")]
    CloudPlaceholder,
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// Windows attributes without opening the file for data access (safe, per SP-7).
pub fn attributes(path: &Path) -> io::Result<u32> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        Ok(std::fs::metadata(path)?.file_attributes())
    }
    #[cfg(not(windows))]
    {
        std::fs::metadata(path).map(|_| 0)
    }
}

/// The only sanctioned way to open a file for content reads in Kairo.
pub fn open_for_read(path: &Path) -> Result<File, OpenError> {
    if is_cloud_placeholder(attributes(path)?) {
        return Err(OpenError::CloudPlaceholder);
    }
    Ok(File::open(path)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn onedrive_online_only_attributes() {
        assert!(is_cloud_placeholder(0x0050_0020)); // observed in SP-7
        assert!(!is_cloud_placeholder(0x0000_0020)); // after download
        assert!(is_cloud_placeholder(FILE_ATTRIBUTE_OFFLINE));
        assert!(is_cloud_placeholder(FILE_ATTRIBUTE_RECALL_ON_OPEN));
    }

    #[test]
    fn opens_normal_local_files() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.txt");
        std::fs::write(&p, b"hello").unwrap();
        assert!(open_for_read(&p).is_ok());
    }
}
