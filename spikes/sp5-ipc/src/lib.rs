//! SP-5 shared code: protocol, framing, paths and the user-only pipe ACL.

use serde::{Deserialize, Serialize};
use std::io;
use std::path::PathBuf;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub const PROTOCOL_VERSION: u32 = 1;
/// Frames larger than this are rejected (protects the core from memory DoS).
pub const MAX_FRAME: u32 = 1024 * 1024;

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Request {
    Hello { token: String, protocol: u32 },
    Ping { seq: u64 },
    Status,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Response {
    Welcome {
        server_version: String,
    },
    Pong {
        seq: u64,
    },
    Status {
        indexed: u64,
        uptime_ms: u64,
        clients_served: u64,
        daemon_pid: u32,
    },
    Error {
        code: String,
        message: String,
    },
}

/// Length-prefixed (u32 little-endian) JSON frame.
pub async fn write_frame<W: AsyncWrite + Unpin, T: Serialize>(
    w: &mut W,
    msg: &T,
) -> io::Result<()> {
    let body = serde_json::to_vec(msg).map_err(io::Error::other)?;
    let len = u32::try_from(body.len()).map_err(|_| io::Error::other("frame too large"))?;
    if len > MAX_FRAME {
        return Err(io::Error::other("frame too large"));
    }
    let mut buf = Vec::with_capacity(4 + body.len());
    buf.extend_from_slice(&len.to_le_bytes());
    buf.extend_from_slice(&body);
    w.write_all(&buf).await?;
    w.flush().await
}

pub async fn read_frame<R: AsyncRead + Unpin, T: for<'de> Deserialize<'de>>(
    r: &mut R,
) -> io::Result<T> {
    let mut len_buf = [0u8; 4];
    r.read_exact(&mut len_buf).await?;
    let len = u32::from_le_bytes(len_buf);
    if len > MAX_FRAME {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "frame exceeds MAX_FRAME",
        ));
    }
    let mut body = vec![0u8; len as usize];
    r.read_exact(&mut body).await?;
    serde_json::from_slice(&body).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

/// Constant-time comparison so token checks don't leak timing information.
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

pub fn new_token() -> io::Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| io::Error::other(e.to_string()))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("Kairo").join("spike5")
}

pub fn token_path() -> PathBuf {
    data_dir().join("session.token")
}

#[cfg(windows)]
pub mod win {
    //! Windows-specific security helpers. `unsafe` is confined to this module.
    #![allow(unsafe_code)]

    use std::ffi::c_void;
    use std::io;
    use std::ptr;
    use windows_sys::Win32::Foundation::{CloseHandle, LocalFree, HANDLE};
    use windows_sys::Win32::Security::Authorization::{
        ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
        SDDL_REVISION_1,
    };
    use windows_sys::Win32::Security::{
        GetTokenInformation, TokenUser, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY,
        TOKEN_USER,
    };
    use windows_sys::Win32::System::Pipes::GetNamedPipeClientProcessId;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    fn from_wide(p: *const u16) -> String {
        // SAFETY: p is a valid NUL-terminated wide string returned by Windows.
        unsafe {
            let mut len = 0;
            while *p.add(len) != 0 {
                len += 1;
            }
            String::from_utf16_lossy(std::slice::from_raw_parts(p, len))
        }
    }

    /// SID string of the user running this process, e.g. "S-1-5-21-...".
    pub fn current_user_sid() -> io::Result<String> {
        // SAFETY: standard token query; buffers sized by the first call; handles closed.
        unsafe {
            let mut token: HANDLE = ptr::null_mut();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
                return Err(io::Error::last_os_error());
            }
            let mut len = 0u32;
            GetTokenInformation(token, TokenUser, ptr::null_mut(), 0, &mut len);
            // u64 buffer guarantees alignment for TOKEN_USER.
            let mut buf = vec![0u64; (len as usize).div_ceil(8)];
            let ok = GetTokenInformation(
                token,
                TokenUser,
                buf.as_mut_ptr().cast::<c_void>(),
                len,
                &mut len,
            );
            CloseHandle(token);
            if ok == 0 {
                return Err(io::Error::last_os_error());
            }
            let tu = &*(buf.as_ptr().cast::<TOKEN_USER>());
            let mut s: *mut u16 = ptr::null_mut();
            if ConvertSidToStringSidW(tu.User.Sid, &mut s) == 0 {
                return Err(io::Error::last_os_error());
            }
            let out = from_wide(s);
            LocalFree(s.cast::<c_void>());
            Ok(out)
        }
    }

    /// Security attributes whose DACL grants access ONLY to the current user.
    /// `D:P` = protected DACL (no inherited entries). No Everyone, no Anonymous,
    /// no Administrators. The default Medium mandatory label also blocks
    /// low-integrity processes (our sandboxed parse workers) from writing to it.
    pub struct UserOnlySecurity {
        sd: PSECURITY_DESCRIPTOR,
        attrs: SECURITY_ATTRIBUTES,
    }

    impl UserOnlySecurity {
        pub fn new() -> io::Result<Self> {
            let sid = current_user_sid()?;
            let sddl = format!("D:P(A;;GA;;;{sid})");
            let wide: Vec<u16> = sddl.encode_utf16().chain(Some(0)).collect();
            let mut sd: PSECURITY_DESCRIPTOR = ptr::null_mut();
            // SAFETY: valid NUL-terminated SDDL; sd freed in Drop with LocalFree.
            let ok = unsafe {
                ConvertStringSecurityDescriptorToSecurityDescriptorW(
                    wide.as_ptr(),
                    SDDL_REVISION_1,
                    &mut sd,
                    ptr::null_mut(),
                )
            };
            if ok == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Self {
                sd,
                attrs: SECURITY_ATTRIBUTES {
                    nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
                    lpSecurityDescriptor: sd,
                    bInheritHandle: 0,
                },
            })
        }

        pub fn as_raw(&mut self) -> *mut c_void {
            (&mut self.attrs as *mut SECURITY_ATTRIBUTES).cast::<c_void>()
        }
    }

    impl Drop for UserOnlySecurity {
        fn drop(&mut self) {
            // SAFETY: sd was allocated by ConvertStringSecurityDescriptorToSecurityDescriptorW.
            unsafe {
                LocalFree(self.sd);
            }
        }
    }

    /// Replace a directory's DACL with a PROTECTED one: current user + SYSTEM only,
    /// inherited by all files/subfolders. Removes any permissions inherited from
    /// %LOCALAPPDATA% (which third-party software may have widened).
    pub fn restrict_dir_to_user(path: &std::path::Path) -> io::Result<()> {
        use windows_sys::Win32::Foundation::BOOL;
        use windows_sys::Win32::Security::Authorization::{SetNamedSecurityInfoW, SE_FILE_OBJECT};
        use windows_sys::Win32::Security::{
            GetSecurityDescriptorDacl, ACL, DACL_SECURITY_INFORMATION,
            PROTECTED_DACL_SECURITY_INFORMATION,
        };

        let sid = current_user_sid()?;
        let sddl = format!("D:P(A;OICI;FA;;;{sid})(A;OICI;FA;;;SY)");
        let wide: Vec<u16> = sddl.encode_utf16().chain(Some(0)).collect();
        let wpath: Vec<u16> = path.as_os_str().encode_wide_nul();
        // SAFETY: SD allocated by Windows and freed below; DACL pointer points into it.
        unsafe {
            let mut sd: PSECURITY_DESCRIPTOR = ptr::null_mut();
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(
                wide.as_ptr(),
                SDDL_REVISION_1,
                &mut sd,
                ptr::null_mut(),
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            let mut present: BOOL = 0;
            let mut defaulted: BOOL = 0;
            let mut dacl: *mut ACL = ptr::null_mut();
            let ok = GetSecurityDescriptorDacl(sd, &mut present, &mut dacl, &mut defaulted);
            let rc = if ok != 0 {
                SetNamedSecurityInfoW(
                    wpath.as_ptr(),
                    SE_FILE_OBJECT,
                    DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    dacl,
                    ptr::null(),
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

    trait EncodeWideNul {
        fn encode_wide_nul(&self) -> Vec<u16>;
    }
    impl EncodeWideNul for std::ffi::OsStr {
        fn encode_wide_nul(&self) -> Vec<u16> {
            use std::os::windows::ffi::OsStrExt;
            self.encode_wide().chain(Some(0)).collect()
        }
    }

    /// PID of the process on the other end of a connected pipe (for the audit log).
    pub fn client_pid(handle: std::os::windows::io::RawHandle) -> Option<u32> {
        let mut pid = 0u32;
        // SAFETY: handle is a live, connected named-pipe server handle.
        let ok = unsafe { GetNamedPipeClientProcessId(handle as HANDLE, &mut pid) };
        (ok != 0).then_some(pid)
    }

    /// Pipe name scoped to the user, so different Windows users never collide.
    pub fn pipe_name() -> io::Result<String> {
        Ok(format!(r"\\.\pipe\kairo-spike5-{}", current_user_sid()?))
    }
}
