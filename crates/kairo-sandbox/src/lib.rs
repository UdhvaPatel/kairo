//! AppContainer + Job Object launcher for untrusted workers: document parsers (ADR-0006,
//! from spike SP-3) and the local LLM (ADR-0013).
//!
//! The worker starts SUSPENDED, is assigned to the job, then resumed, so it never runs
//! outside the job. Only its three stdio pipe handles are inherited. The AppContainer has
//! zero capabilities: no file system (beyond its private folder), no network, no
//! registry access outside its container.
//!
//! Windows only. All `unsafe` for process isolation lives in this crate.
#![cfg(windows)]
#![allow(unsafe_code)]

use std::ffi::{OsStr, OsString, c_void};
use std::fs::File;
use std::io;
use std::mem::{size_of, size_of_val, zeroed};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{FromRawHandle, RawHandle};
use std::path::{Component, Path, Prefix};
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{
    CloseHandle, HANDLE, HANDLE_FLAG_INHERIT, LocalFree, SetHandleInformation, WAIT_OBJECT_0,
};
use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows_sys::Win32::Security::Isolation::{
    CreateAppContainerProfile, DeriveAppContainerSidFromAppContainerName,
};
use windows_sys::Win32::Security::{FreeSid, PSID, SECURITY_ATTRIBUTES, SECURITY_CAPABILITIES};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_ACTIVE_PROCESS,
    JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOB_OBJECT_LIMIT_PROCESS_MEMORY, JOB_OBJECT_UILIMIT_DESKTOP,
    JOB_OBJECT_UILIMIT_DISPLAYSETTINGS, JOB_OBJECT_UILIMIT_EXITWINDOWS,
    JOB_OBJECT_UILIMIT_GLOBALATOMS, JOB_OBJECT_UILIMIT_HANDLES, JOB_OBJECT_UILIMIT_READCLIPBOARD,
    JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS, JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
    JOBOBJECT_BASIC_UI_RESTRICTIONS, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectBasicUIRestrictions, JobObjectExtendedLimitInformation, QueryInformationJobObject,
    SetInformationJobObject, TerminateJobObject,
};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessW,
    DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, GetExitCodeProcess,
    InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST,
    PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES,
    PROCESS_INFORMATION, ResumeThread, STARTF_USESTDHANDLES, STARTUPINFOEXW, STARTUPINFOW,
    TerminateProcess, UpdateProcThreadAttribute, WaitForSingleObject,
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn last() -> io::Error {
    io::Error::last_os_error()
}

// Workers process hostile input; only paths needed by Windows and the AppContainer cross this boundary.
const WORKER_ENV: &[&str] = &["LOCALAPPDATA", "SystemRoot", "TEMP", "TMP", "WINDIR"];

fn worker_environment_block(vars: impl IntoIterator<Item = (OsString, OsString)>) -> Vec<u16> {
    let mut vars: Vec<_> = vars
        .into_iter()
        .filter(|(name, _)| {
            let name = name.to_string_lossy();
            WORKER_ENV
                .iter()
                .any(|allowed| name.eq_ignore_ascii_case(allowed))
                || name.eq_ignore_ascii_case("KAIRO_OCR_MODEL_DIR")
                || is_drive_directory_var(&name)
        })
        .collect();
    vars.sort_by_key(|(name, _)| name.to_string_lossy().to_ascii_uppercase());

    let mut block = Vec::new();
    for (name, value) in vars {
        block.extend(OsStr::new(&name).encode_wide());
        block.push('=' as u16);
        block.extend(OsStr::new(&value).encode_wide());
        block.push(0);
    }
    block.push(0);
    if block.len() == 1 {
        block.push(0);
    }
    block
}

fn is_drive_directory_var(name: &str) -> bool {
    let bytes = name.as_bytes();
    bytes.len() == 3 && bytes[0] == b'=' && bytes[1].is_ascii_alphabetic() && bytes[2] == b':'
}

fn worker_environment(current_dir: &Path, ocr_model_dir: Option<&Path>) -> Vec<u16> {
    let mut vars: Vec<_> = WORKER_ENV
        .iter()
        .filter_map(|name| std::env::var_os(name).map(|value| (OsString::from(*name), value)))
        .collect();
    // This value comes from the host after verifying the managed model. Never inherit an
    // arbitrary KAIRO_OCR_MODEL_DIR from the ambient process environment.
    if let Some(dir) = ocr_model_dir {
        vars.push((
            OsString::from("KAIRO_OCR_MODEL_DIR"),
            dir.as_os_str().to_os_string(),
        ));
    }

    // A custom Windows environment block must preserve the current drive's `=C:` entry.
    if let Some(Component::Prefix(prefix)) = current_dir.components().next() {
        let drive = match prefix.kind() {
            Prefix::Disk(drive) | Prefix::VerbatimDisk(drive) => Some(drive),
            _ => None,
        };
        if let Some(drive) = drive {
            vars.push((
                OsString::from(format!("={}:", char::from(drive))),
                current_dir.as_os_str().to_os_string(),
            ));
        }
    }
    worker_environment_block(vars)
}

/// An AppContainer profile (created once per install, reused).
pub struct AppContainer {
    sid: PSID,
    pub name: String,
    pub sid_string: String,
}

// The SID pointer is immutable after creation and only read.
unsafe impl Send for AppContainer {}

impl AppContainer {
    pub fn open(name: &str) -> io::Result<Self> {
        // Profile creation is not safe to race: concurrent CreateAppContainerProfile calls for
        // the same name can fail with E_UNEXPECTED (found when 4 broker threads started together).
        static OPEN_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _guard = OPEN_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let n = wide(name);
        let mut sid: PSID = null_mut();
        // SAFETY: valid wide strings; zero capabilities; SID freed in Drop.
        let hr = unsafe {
            CreateAppContainerProfile(n.as_ptr(), n.as_ptr(), n.as_ptr(), null(), 0, &mut sid)
        };
        if hr != 0 {
            // Already exists (or a racing creator from another process): look it up instead.
            // SAFETY: as above.
            let hr2 = unsafe { DeriveAppContainerSidFromAppContainerName(n.as_ptr(), &mut sid) };
            if hr2 != 0 {
                return Err(io::Error::other(format!(
                    "AppContainer profile unavailable (create 0x{hr:08x}, derive 0x{hr2:08x})"
                )));
            }
        }
        let mut s: *mut u16 = null_mut();
        // SAFETY: sid valid; string freed with LocalFree.
        let sid_string = unsafe {
            if ConvertSidToStringSidW(sid, &mut s) == 0 {
                FreeSid(sid);
                return Err(last());
            }
            let mut len = 0;
            while *s.add(len) != 0 {
                len += 1;
            }
            let out = String::from_utf16_lossy(std::slice::from_raw_parts(s, len));
            LocalFree(s.cast::<c_void>());
            out
        };
        Ok(Self {
            sid,
            name: name.to_string(),
            sid_string,
        })
    }

    /// Grant this AppContainer read+execute on one file (worker exe, pdfium.dll).
    /// The installer does this in production; the broker re-applies it idempotently.
    pub fn grant_read_execute(&self, path: &Path) -> io::Result<()> {
        let status = std::process::Command::new("icacls")
            .arg(path)
            .arg("/grant")
            .arg(format!("*{}:(RX)", self.sid_string))
            .arg("/Q")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()?;
        if status.success() {
            Ok(())
        } else {
            Err(io::Error::other(format!(
                "icacls failed for {}",
                path.display()
            )))
        }
    }

    /// Grant read access to a folder and everything in it (e.g. the model folder for the
    /// LLM worker). The container can read nothing else.
    pub fn grant_read_dir(&self, dir: &Path) -> io::Result<()> {
        let status = std::process::Command::new("icacls")
            .arg(dir)
            .arg("/grant")
            .arg(format!("*{}:(OI)(CI)(RX)", self.sid_string))
            .arg("/Q")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()?;
        if status.success() {
            Ok(())
        } else {
            Err(io::Error::other(format!(
                "icacls failed for {}",
                dir.display()
            )))
        }
    }

    /// The container's private folder (`%LOCALAPPDATA%\Packages\<name>\AC`).
    pub fn private_dir(&self) -> Option<std::path::PathBuf> {
        std::env::var_os("LOCALAPPDATA").map(|b| {
            std::path::PathBuf::from(b)
                .join("Packages")
                .join(self.name.to_lowercase())
                .join("AC")
        })
    }

    /// Backlog X18: wipe the container's private temp so nothing persists between workers.
    pub fn wipe_private_temp(&self) {
        if let Some(dir) = self.private_dir() {
            let temp = dir.join("Temp");
            if let Ok(rd) = std::fs::read_dir(&temp) {
                for e in rd.flatten() {
                    let p = e.path();
                    let _ = if p.is_dir() {
                        std::fs::remove_dir_all(&p)
                    } else {
                        std::fs::remove_file(&p)
                    };
                }
            }
        }
    }
}

impl Drop for AppContainer {
    fn drop(&mut self) {
        // SAFETY: sid allocated by CreateAppContainerProfile / Derive...
        unsafe {
            FreeSid(self.sid);
        }
    }
}

/// A sandboxed child process with its job and stdio pipes.
pub struct Child {
    process: HANDLE,
    job: HANDLE,
    pub stdin: Option<File>,
    pub stdout: Option<File>,
    pub stderr: Option<File>,
}

// Plain kernel handles; safe to move across threads.
unsafe impl Send for Child {}

impl Child {
    /// Wait up to `ms`; returns the exit code if the process ended.
    pub fn wait(&self, ms: u32) -> Option<u32> {
        // SAFETY: process handle owned by self.
        unsafe {
            if WaitForSingleObject(self.process, ms) == WAIT_OBJECT_0 {
                let mut code = 0u32;
                GetExitCodeProcess(self.process, &mut code);
                Some(code)
            } else {
                None
            }
        }
    }

    pub fn kill(&self) {
        // SAFETY: job handle owned by self.
        unsafe {
            TerminateJobObject(self.job, 0xDEAD);
        }
    }

    pub fn peak_memory(&self) -> usize {
        // SAFETY: querying our own job into a zeroed struct of the right size.
        unsafe {
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
            QueryInformationJobObject(
                self.job,
                JobObjectExtendedLimitInformation,
                (&mut info as *mut JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast::<c_void>(),
                size_of_val(&info) as u32,
                null_mut(),
            );
            info.PeakProcessMemoryUsed
        }
    }
}

impl Drop for Child {
    fn drop(&mut self) {
        // SAFETY: our own handles; KILL_ON_JOB_CLOSE ends the worker.
        unsafe {
            CloseHandle(self.process);
            CloseHandle(self.job);
        }
    }
}

fn make_pipe() -> io::Result<(HANDLE, HANDLE)> {
    let sa = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: null_mut(),
        bInheritHandle: 1,
    };
    let (mut r, mut w): (HANDLE, HANDLE) = (null_mut(), null_mut());
    // SAFETY: out-pointers valid.
    if unsafe { CreatePipe(&mut r, &mut w, &sa, 1 << 20) } == 0 {
        return Err(last());
    }
    Ok((r, w))
}

fn make_job(memory_bytes: usize) -> io::Result<HANDLE> {
    // SAFETY: standard job creation and configuration with correctly sized structs.
    unsafe {
        let job = CreateJobObjectW(null(), null());
        if job.is_null() {
            return Err(last());
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
            | JOB_OBJECT_LIMIT_PROCESS_MEMORY
            | JOB_OBJECT_LIMIT_ACTIVE_PROCESS
            | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
        info.BasicLimitInformation.ActiveProcessLimit = 1;
        info.ProcessMemoryLimit = memory_bytes;
        let ui = JOBOBJECT_BASIC_UI_RESTRICTIONS {
            UIRestrictionsClass: JOB_OBJECT_UILIMIT_DESKTOP
                | JOB_OBJECT_UILIMIT_DISPLAYSETTINGS
                | JOB_OBJECT_UILIMIT_EXITWINDOWS
                | JOB_OBJECT_UILIMIT_GLOBALATOMS
                | JOB_OBJECT_UILIMIT_HANDLES
                | JOB_OBJECT_UILIMIT_READCLIPBOARD
                | JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS
                | JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
        };
        let ok1 = SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast::<c_void>(),
            size_of_val(&info) as u32,
        );
        let ok2 = SetInformationJobObject(
            job,
            JobObjectBasicUIRestrictions,
            (&ui as *const JOBOBJECT_BASIC_UI_RESTRICTIONS).cast::<c_void>(),
            size_of_val(&ui) as u32,
        );
        if ok1 == 0 || ok2 == 0 {
            let e = last();
            CloseHandle(job);
            return Err(e);
        }
        Ok(job)
    }
}

/// Spawn `exe` inside `ac` with a Job Object memory limit and stdio pipes.
pub fn spawn(exe: &Path, ac: &AppContainer, memory_bytes: usize) -> io::Result<Child> {
    spawn_with_ocr_model_dir(exe, ac, memory_bytes, None)
}

/// Spawn a parser with read access to its verified OCR model directory, if installed.
pub fn spawn_with_ocr_model_dir(
    exe: &Path,
    ac: &AppContainer,
    memory_bytes: usize,
    ocr_model_dir: Option<&Path>,
) -> io::Result<Child> {
    let current_dir = std::env::current_dir()?;
    let mut current_dir_w: Vec<u16> = current_dir.as_os_str().encode_wide().collect();
    current_dir_w.push(0);
    let environment = worker_environment(&current_dir, ocr_model_dir);

    let (child_in, parent_in) = make_pipe()?;
    let (parent_out, child_out) = make_pipe()?;
    let (parent_err, child_err) = make_pipe()?;
    let close_all = |hs: &[HANDLE]| {
        for &h in hs {
            // SAFETY: closing handles we created.
            unsafe {
                CloseHandle(h);
            }
        }
    };
    for h in [parent_in, parent_out, parent_err] {
        // SAFETY: parent ends must not be inherited.
        unsafe {
            SetHandleInformation(h, HANDLE_FLAG_INHERIT, 0);
        }
    }
    let job = match make_job(memory_bytes) {
        Ok(j) => j,
        Err(e) => {
            close_all(&[
                child_in, parent_in, parent_out, child_out, parent_err, child_err,
            ]);
            return Err(e);
        }
    };

    // SAFETY: attribute list sized by the first call; buffers outlive CreateProcessW;
    // handles closed on every path below.
    unsafe {
        let mut size = 0usize;
        InitializeProcThreadAttributeList(null_mut(), 2, 0, &mut size);
        let mut attr_buf = vec![0u64; size.div_ceil(8)];
        let list = attr_buf.as_mut_ptr().cast::<c_void>() as LPPROC_THREAD_ATTRIBUTE_LIST;
        let handles: [HANDLE; 3] = [child_in, child_out, child_err];
        let mut caps: SECURITY_CAPABILITIES = zeroed();
        caps.AppContainerSid = ac.sid;
        let ok = InitializeProcThreadAttributeList(list, 2, 0, &mut size) != 0
            && UpdateProcThreadAttribute(
                list,
                0,
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                handles.as_ptr().cast::<c_void>(),
                size_of_val(&handles),
                null_mut(),
                null(),
            ) != 0
            && UpdateProcThreadAttribute(
                list,
                0,
                PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES as usize,
                (&caps as *const SECURITY_CAPABILITIES).cast::<c_void>(),
                size_of::<SECURITY_CAPABILITIES>(),
                null_mut(),
                null(),
            ) != 0;
        if !ok {
            let e = last();
            close_all(&[
                child_in, parent_in, parent_out, child_out, parent_err, child_err, job,
            ]);
            return Err(e);
        }

        let mut si: STARTUPINFOEXW = zeroed();
        si.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        si.StartupInfo.hStdInput = child_in;
        si.StartupInfo.hStdOutput = child_out;
        si.StartupInfo.hStdError = child_err;
        si.lpAttributeList = list;

        let mut cmdw = wide(&format!("\"{}\"", exe.display()));
        let mut pi: PROCESS_INFORMATION = zeroed();
        let created = CreateProcessW(
            null(),
            cmdw.as_mut_ptr(),
            null(),
            null(),
            1,
            EXTENDED_STARTUPINFO_PRESENT
                | CREATE_SUSPENDED
                | CREATE_NO_WINDOW
                | CREATE_UNICODE_ENVIRONMENT,
            environment.as_ptr().cast::<c_void>(),
            current_dir_w.as_ptr(),
            (&si as *const STARTUPINFOEXW).cast::<STARTUPINFOW>(),
            &mut pi,
        );
        let create_err = last();
        DeleteProcThreadAttributeList(list);
        close_all(&[child_in, child_out, child_err]);
        if created == 0 {
            close_all(&[parent_in, parent_out, parent_err, job]);
            return Err(create_err);
        }
        if AssignProcessToJobObject(job, pi.hProcess) == 0 {
            let e = last();
            TerminateProcess(pi.hProcess, 1);
            close_all(&[
                pi.hThread,
                pi.hProcess,
                parent_in,
                parent_out,
                parent_err,
                job,
            ]);
            return Err(e);
        }
        ResumeThread(pi.hThread);
        CloseHandle(pi.hThread);

        Ok(Child {
            process: pi.hProcess,
            job,
            stdin: Some(File::from_raw_handle(parent_in as RawHandle)),
            stdout: Some(File::from_raw_handle(parent_out as RawHandle)),
            stderr: Some(File::from_raw_handle(parent_err as RawHandle)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worker_environment_excludes_untrusted_values() {
        let block = worker_environment_block([
            (
                OsString::from("OPENAI_API_KEY"),
                OsString::from("secret-value"),
            ),
            (
                OsString::from("LOCALAPPDATA"),
                OsString::from(r"C:\Users\Kairo\AppData\Local"),
            ),
            (OsString::from("TMP"), OsString::from(r"C:\Temp")),
            (OsString::from("SystemRoot"), OsString::from(r"C:\Windows")),
            (OsString::from("=C:"), OsString::from(r"C:\Kairo")),
        ]);
        let text = String::from_utf16_lossy(&block);

        assert!(block.ends_with(&[0, 0]));
        assert!(text.contains(r"LOCALAPPDATA=C:\Users\Kairo\AppData\Local"));
        assert!(text.contains(r"SystemRoot=C:\Windows"));
        assert!(text.contains(r"TMP=C:\Temp"));
        assert!(text.contains(r"=C:=C:\Kairo"));
        assert!(!text.contains("OPENAI_API_KEY"));
        assert!(!text.contains("secret-value"));
    }
}
