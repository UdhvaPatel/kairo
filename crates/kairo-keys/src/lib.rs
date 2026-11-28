//! Data-folder protection and the master key.
//!
//! - [`secure_dir`]: create the data folder with a PROTECTED DACL (current user + SYSTEM only).
//!   SP-5 found that `%LOCALAPPDATA%` permissions can be widened by third-party software,
//!   so inherited permissions are removed before anything sensitive is written (ADR-0008).
//! - [`load_or_create_master_key`]: random 256-bit key, stored wrapped with Windows DPAPI
//!   (current user). Deleting the wrapped key ([`forget`]) makes all encrypted data unreadable
//!   (crypto-shredding, ADR-0009).
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

use std::io;
use std::path::Path;

pub const MASTER_KEY_FILE: &str = "master.key.dpapi";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(
        "could not unwrap the master key (different Windows user, reset password, or tampered file)"
    )]
    Unwrap,
    #[error("random number generator failed: {0}")]
    Random(String),
    #[error("not supported on this platform yet")]
    Unsupported,
}

/// Create `path` (and parents) and restrict it to the current user + SYSTEM.
pub fn secure_dir(path: &Path) -> Result<(), Error> {
    std::fs::create_dir_all(path)?;
    #[cfg(windows)]
    {
        win::restrict_dir_to_user(path)?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// Load the master key from `dir`, or create and store a new one.
pub fn load_or_create_master_key(dir: &Path) -> Result<[u8; 32], Error> {
    let file = dir.join(MASTER_KEY_FILE);
    if file.exists() {
        let blob = std::fs::read(&file)?;
        let key = unwrap_key(&blob)?;
        return key.try_into().map_err(|_| Error::Unwrap);
    }
    let mut key = [0u8; 32];
    getrandom::fill(&mut key).map_err(|e| Error::Random(e.to_string()))?;
    let blob = wrap_key(&key)?;
    let tmp = dir.join(format!("{MASTER_KEY_FILE}.tmp"));
    std::fs::write(&tmp, &blob)?;
    std::fs::rename(&tmp, &file)?;
    Ok(key)
}

/// Crypto-shred: delete the wrapped master key. All data encrypted with it becomes unreadable.
pub fn forget(dir: &Path) -> Result<(), Error> {
    match std::fs::remove_file(dir.join(MASTER_KEY_FILE)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

/// Small per-user secrets (e.g. a cloud API key), each DPAPI-wrapped in
/// `<dir>/secrets/<name>.dpapi`. Never stored in plain text, logs or command lines.
fn secret_path(dir: &Path, name: &str) -> Result<std::path::PathBuf, Error> {
    let ok = !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    if !ok {
        return Err(Error::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            "secret names use a-z, 0-9 and '-'",
        )));
    }
    Ok(dir.join("secrets").join(format!("{name}.dpapi")))
}

pub fn store_secret(dir: &Path, name: &str, value: &[u8]) -> Result<(), Error> {
    let file = secret_path(dir, name)?;
    if let Some(parent) = file.parent() {
        secure_dir(parent)?;
    }
    let blob = wrap_key(value)?;
    let tmp = file.with_extension("tmp");
    std::fs::write(&tmp, &blob)?;
    std::fs::rename(&tmp, &file)?;
    Ok(())
}

pub fn load_secret(dir: &Path, name: &str) -> Result<Option<Vec<u8>>, Error> {
    let file = secret_path(dir, name)?;
    match std::fs::read(&file) {
        Ok(blob) => Ok(Some(unwrap_key(&blob)?)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Returns whether a secret existed.
pub fn delete_secret(dir: &Path, name: &str) -> Result<bool, Error> {
    match std::fs::remove_file(secret_path(dir, name)?) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

/// Read one line from the console without echoing it (for pasting API keys), so the key
/// never appears on screen, in shell history or in a command line. Falls back to a plain
/// line read when stdin is not a console (piped).
pub fn read_hidden_line() -> io::Result<String> {
    #[cfg(windows)]
    let restore = win::disable_echo();
    let mut line = String::new();
    let r = io::stdin().read_line(&mut line);
    #[cfg(windows)]
    if let Some(mode) = restore {
        win::set_input_mode(mode);
        eprintln!();
    }
    r?;
    Ok(line.trim().to_string())
}

fn wrap_key(key: &[u8]) -> Result<Vec<u8>, Error> {
    #[cfg(windows)]
    {
        win::protect(key)
    }
    #[cfg(not(windows))]
    {
        let _ = key;
        Err(Error::Unsupported)
    }
}

fn unwrap_key(blob: &[u8]) -> Result<Vec<u8>, Error> {
    #[cfg(windows)]
    {
        win::unprotect(blob)
    }
    #[cfg(not(windows))]
    {
        let _ = blob;
        Err(Error::Unsupported)
    }
}

#[cfg(windows)]
mod win {
    //! All `unsafe` in this crate lives here.
    #![allow(unsafe_code)]

    use super::Error;
    use std::ffi::c_void;
    use std::io;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::{BOOL, CloseHandle, HANDLE, LocalFree};
    use windows_sys::Win32::Security::Authorization::{
        ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
        SDDL_REVISION_1, SE_FILE_OBJECT, SetNamedSecurityInfoW,
    };
    use windows_sys::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    };
    use windows_sys::Win32::Security::{
        ACL, DACL_SECURITY_INFORMATION, GetSecurityDescriptorDacl, GetTokenInformation,
        PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, TOKEN_QUERY, TOKEN_USER,
        TokenUser,
    };
    use windows_sys::Win32::System::Console::{
        CONSOLE_MODE, ENABLE_ECHO_INPUT, GetConsoleMode, GetStdHandle, STD_INPUT_HANDLE,
        SetConsoleMode,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    /// Turn off console echo; returns the previous mode, or None if stdin is not a console.
    pub fn disable_echo() -> Option<CONSOLE_MODE> {
        // SAFETY: standard console API on our own stdin handle.
        unsafe {
            let h = GetStdHandle(STD_INPUT_HANDLE);
            let mut mode: CONSOLE_MODE = 0;
            if GetConsoleMode(h, &mut mode) == 0 {
                return None;
            }
            SetConsoleMode(h, mode & !ENABLE_ECHO_INPUT);
            Some(mode)
        }
    }

    pub fn set_input_mode(mode: CONSOLE_MODE) {
        // SAFETY: restoring the mode we read.
        unsafe {
            SetConsoleMode(GetStdHandle(STD_INPUT_HANDLE), mode);
        }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    pub fn current_user_sid() -> io::Result<String> {
        // SAFETY: token query with buffers sized by the first call; handle closed; string freed.
        unsafe {
            let mut token: HANDLE = null_mut();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
                return Err(io::Error::last_os_error());
            }
            let mut len = 0u32;
            GetTokenInformation(token, TokenUser, null_mut(), 0, &mut len);
            let mut buf = vec![0u64; (len as usize).div_ceil(8)];
            let ok = GetTokenInformation(token, TokenUser, buf.as_mut_ptr().cast(), len, &mut len);
            CloseHandle(token);
            if ok == 0 {
                return Err(io::Error::last_os_error());
            }
            let tu = &*(buf.as_ptr().cast::<TOKEN_USER>());
            let mut s: *mut u16 = null_mut();
            if ConvertSidToStringSidW(tu.User.Sid, &mut s) == 0 {
                return Err(io::Error::last_os_error());
            }
            let mut n = 0;
            while *s.add(n) != 0 {
                n += 1;
            }
            let out = String::from_utf16_lossy(std::slice::from_raw_parts(s, n));
            LocalFree(s.cast());
            Ok(out)
        }
    }

    pub fn restrict_dir_to_user(path: &Path) -> io::Result<()> {
        let sddl = wide(&format!(
            "D:P(A;OICI;FA;;;{})(A;OICI;FA;;;SY)",
            current_user_sid()?
        ));
        let wpath: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        // SAFETY: SD allocated by Windows and freed below; DACL points into it.
        unsafe {
            let mut sd: PSECURITY_DESCRIPTOR = null_mut();
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                SDDL_REVISION_1,
                &mut sd,
                null_mut(),
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            let (mut present, mut defaulted): (BOOL, BOOL) = (0, 0);
            let mut dacl: *mut ACL = null_mut();
            let rc = if GetSecurityDescriptorDacl(sd, &mut present, &mut dacl, &mut defaulted) != 0
            {
                SetNamedSecurityInfoW(
                    wpath.as_ptr(),
                    SE_FILE_OBJECT,
                    DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                    null_mut(),
                    null_mut(),
                    dacl,
                    null(),
                )
            } else {
                1
            };
            LocalFree(sd);
            if rc != 0 {
                return Err(io::Error::from_raw_os_error(rc as i32));
            }
        }
        Ok(())
    }

    fn blob_out(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
        // SAFETY: buffer allocated by DPAPI; copied then freed with LocalFree.
        unsafe {
            let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
            LocalFree(out.pbData.cast::<c_void>());
            v
        }
    }

    pub fn protect(data: &[u8]) -> Result<Vec<u8>, Error> {
        let inb = CRYPT_INTEGER_BLOB {
            cbData: data.len() as u32,
            pbData: data.as_ptr() as *mut u8,
        };
        let mut out = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: null_mut(),
        };
        // SAFETY: valid input blob; no UI; output freed in blob_out.
        let ok = unsafe {
            CryptProtectData(
                &inb,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 {
            return Err(Error::Io(io::Error::last_os_error()));
        }
        Ok(blob_out(out))
    }

    pub fn unprotect(data: &[u8]) -> Result<Vec<u8>, Error> {
        let inb = CRYPT_INTEGER_BLOB {
            cbData: data.len() as u32,
            pbData: data.as_ptr() as *mut u8,
        };
        let mut out = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: null_mut(),
        };
        // SAFETY: as above.
        let ok = unsafe {
            CryptUnprotectData(
                &inb,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 {
            return Err(Error::Unwrap);
        }
        Ok(blob_out(out))
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn master_key_round_trip_and_crypto_shred() {
        let d = tempfile::tempdir().unwrap();
        let k1 = load_or_create_master_key(d.path()).unwrap();
        let k2 = load_or_create_master_key(d.path()).unwrap();
        assert_eq!(k1, k2, "same key after reload");
        let blob = std::fs::read(d.path().join(MASTER_KEY_FILE)).unwrap();
        assert!(
            !blob.windows(32).any(|w| w == k1),
            "raw key must not be on disk"
        );
        forget(d.path()).unwrap();
        let k3 = load_or_create_master_key(d.path()).unwrap();
        assert_ne!(k1, k3, "forget() destroys the old key");
    }

    #[test]
    fn tampered_wrapped_key_is_rejected() {
        let d = tempfile::tempdir().unwrap();
        load_or_create_master_key(d.path()).unwrap();
        let p = d.path().join(MASTER_KEY_FILE);
        let mut blob = std::fs::read(&p).unwrap();
        let last = blob.len() - 1;
        blob[last] ^= 1;
        std::fs::write(&p, blob).unwrap();
        assert!(matches!(
            load_or_create_master_key(d.path()),
            Err(Error::Unwrap)
        ));
    }

    #[test]
    fn secrets_round_trip_wrapped_and_validated() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(load_secret(d.path(), "nvidia-api-key").unwrap(), None);
        store_secret(d.path(), "nvidia-api-key", b"nvapi-FAKE-test-value").unwrap();
        assert_eq!(
            load_secret(d.path(), "nvidia-api-key").unwrap().unwrap(),
            b"nvapi-FAKE-test-value"
        );
        let raw = std::fs::read(d.path().join("secrets/nvidia-api-key.dpapi")).unwrap();
        assert!(
            !raw.windows(5).any(|w| w == b"nvapi"),
            "stored wrapped, never plain"
        );
        assert!(store_secret(d.path(), "../escape", b"x").is_err());
        assert!(store_secret(d.path(), "Upper", b"x").is_err());
        assert!(delete_secret(d.path(), "nvidia-api-key").unwrap());
        assert!(!delete_secret(d.path(), "nvidia-api-key").unwrap());
    }

    #[test]
    fn secure_dir_allows_only_user_and_system() {
        let d = tempfile::tempdir().unwrap();
        let target = d.path().join("data");
        secure_dir(&target).unwrap();
        let out = std::process::Command::new("icacls")
            .arg(&target)
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout).to_lowercase();
        let user = std::env::var("USERNAME").unwrap().to_lowercase();
        let aces: Vec<&str> = text.lines().filter(|l| l.contains(":(")).collect();
        assert_eq!(aces.len(), 2, "expected exactly 2 ACEs, got: {aces:?}");
        assert!(aces.iter().any(|l| l.contains(&user)));
        assert!(aces.iter().any(|l| l.contains("system")));
        assert!(
            !text.contains("(i)"),
            "inherited entries must be removed: {text}"
        );
    }
}
