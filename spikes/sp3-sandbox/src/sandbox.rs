//! Windows sandbox launcher: Job Object limits + optional low-integrity token or AppContainer.
//!
//! The child starts SUSPENDED, is assigned to the job, then resumed, so it never
//! runs a single instruction outside the job. Only the three stdio pipe handles
//! are inherited (PROC_THREAD_ATTRIBUTE_HANDLE_LIST).
#![allow(unsafe_code)]

use std::ffi::c_void;
use std::fs::File;
use std::io;
use std::mem::{size_of, size_of_val, zeroed};
use std::os::windows::io::{FromRawHandle, RawHandle};
use std::path::Path;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{
    CloseHandle, LocalFree, SetHandleInformation, HANDLE, HANDLE_FLAG_INHERIT, WAIT_OBJECT_0,
};
use windows_sys::Win32::Security::Authorization::{ConvertSidToStringSidW, ConvertStringSidToSidW};
use windows_sys::Win32::Security::Isolation::{
    CreateAppContainerProfile, DeriveAppContainerSidFromAppContainerName,
};
use windows_sys::Win32::Security::{
    DuplicateTokenEx, FreeSid, GetLengthSid, SecurityImpersonation, SetTokenInformation,
    TokenIntegrityLevel, TokenPrimary, PSID, SECURITY_ATTRIBUTES, SECURITY_CAPABILITIES,
    SID_AND_ATTRIBUTES, TOKEN_ADJUST_DEFAULT, TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE,
    TOKEN_MANDATORY_LABEL, TOKEN_QUERY,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectBasicUIRestrictions,
    JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject,
    TerminateJobObject, JOBOBJECT_BASIC_UI_RESTRICTIONS, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_ACTIVE_PROCESS, JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_PROCESS_MEMORY,
    JOB_OBJECT_UILIMIT_DESKTOP, JOB_OBJECT_UILIMIT_DISPLAYSETTINGS, JOB_OBJECT_UILIMIT_EXITWINDOWS,
    JOB_OBJECT_UILIMIT_GLOBALATOMS, JOB_OBJECT_UILIMIT_HANDLES, JOB_OBJECT_UILIMIT_READCLIPBOARD,
    JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS, JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::{
    CreateProcessAsUserW, CreateProcessW, DeleteProcThreadAttributeList, GetCurrentProcess,
    GetExitCodeProcess, InitializeProcThreadAttributeList, OpenProcessToken, ResumeThread,
    TerminateProcess, UpdateProcThreadAttribute, WaitForSingleObject, CREATE_NO_WINDOW,
    CREATE_SUSPENDED, EXTENDED_STARTUPINFO_PRESENT, LPPROC_THREAD_ATTRIBUTE_LIST,
    PROCESS_INFORMATION, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
    PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES, STARTF_USESTDHANDLES, STARTUPINFOEXW,
    STARTUPINFOW,
};

const SE_GROUP_INTEGRITY: u32 = 0x20;
const MAXIMUM_ALLOWED: u32 = 0x0200_0000;
const HR_ALREADY_EXISTS: i32 = 0x8007_00B7_u32 as i32;
const LOW_INTEGRITY_SID: &str = "S-1-16-4096";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// No sandbox (baseline for comparison). Job only kills the child on close.
    Plain,
    /// Low-integrity token + Job Object limits.
    LowIl,
    /// AppContainer with zero capabilities + Job Object limits.
    AppContainer,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Mode::Plain => "plain (no sandbox)",
            Mode::LowIl => "low-integrity + job",
            Mode::AppContainer => "appcontainer + job",
        }
    }
}

pub struct Limits {
    pub memory_bytes: usize,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn last() -> io::Error {
    io::Error::last_os_error()
}

fn sid_to_string(sid: PSID) -> io::Result<String> {
    // SAFETY: sid is valid; returned buffer freed with LocalFree.
    unsafe {
        let mut s: *mut u16 = null_mut();
        if ConvertSidToStringSidW(sid, &mut s) == 0 {
            return Err(last());
        }
        let mut len = 0;
        while *s.add(len) != 0 {
            len += 1;
        }
        let out = String::from_utf16_lossy(std::slice::from_raw_parts(s, len));
        LocalFree(s.cast::<c_void>());
        Ok(out)
    }
}

/// An AppContainer profile (created once, reused). Holds its SID.
pub struct AppContainer {
    sid: PSID,
    pub sid_string: String,
}

impl AppContainer {
    pub fn open(name: &str) -> io::Result<Self> {
        let n = wide(name);
        let mut sid: PSID = null_mut();
        // SAFETY: valid wide strings; zero capabilities requested.
        unsafe {
            let hr =
                CreateAppContainerProfile(n.as_ptr(), n.as_ptr(), n.as_ptr(), null(), 0, &mut sid);
            if hr == HR_ALREADY_EXISTS {
                let hr2 = DeriveAppContainerSidFromAppContainerName(n.as_ptr(), &mut sid);
                if hr2 != 0 {
                    return Err(io::Error::other(format!(
                        "DeriveAppContainerSid failed: 0x{hr2:08x}"
                    )));
                }
            } else if hr != 0 {
                return Err(io::Error::other(format!(
                    "CreateAppContainerProfile failed: 0x{hr:08x}"
                )));
            }
        }
        let sid_string = sid_to_string(sid)?;
        Ok(Self { sid, sid_string })
    }

    /// Grant this AppContainer read+execute on one file (worker exe, pdfium.dll).
    pub fn grant_read_execute(&self, path: &Path) -> io::Result<()> {
        let status = std::process::Command::new("icacls")
            .arg(path)
            .arg("/grant")
            .arg(format!("*{}:(RX)", self.sid_string))
            .arg("/Q")
            .stdout(std::process::Stdio::null())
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
}

impl Drop for AppContainer {
    fn drop(&mut self) {
        // SAFETY: sid allocated by CreateAppContainerProfile / Derive...
        unsafe {
            FreeSid(self.sid);
        }
    }
}

unsafe fn low_integrity_token() -> io::Result<HANDLE> {
    let mut tok: HANDLE = null_mut();
    if OpenProcessToken(
        GetCurrentProcess(),
        TOKEN_DUPLICATE | TOKEN_QUERY | TOKEN_ADJUST_DEFAULT | TOKEN_ASSIGN_PRIMARY,
        &mut tok,
    ) == 0
    {
        return Err(last());
    }
    let mut dup: HANDLE = null_mut();
    let ok = DuplicateTokenEx(
        tok,
        MAXIMUM_ALLOWED,
        null(),
        SecurityImpersonation,
        TokenPrimary,
        &mut dup,
    );
    CloseHandle(tok);
    if ok == 0 {
        return Err(last());
    }
    let mut sid: PSID = null_mut();
    let s = wide(LOW_INTEGRITY_SID);
    if ConvertStringSidToSidW(s.as_ptr(), &mut sid) == 0 {
        CloseHandle(dup);
        return Err(last());
    }
    let tml = TOKEN_MANDATORY_LABEL {
        Label: SID_AND_ATTRIBUTES {
            Sid: sid,
            Attributes: SE_GROUP_INTEGRITY,
        },
    };
    let ok = SetTokenInformation(
        dup,
        TokenIntegrityLevel,
        (&tml as *const TOKEN_MANDATORY_LABEL).cast::<c_void>(),
        size_of::<TOKEN_MANDATORY_LABEL>() as u32 + GetLengthSid(sid),
    );
    LocalFree(sid);
    if ok == 0 {
        CloseHandle(dup);
        return Err(last());
    }
    Ok(dup)
}

/// A sandboxed child process with its job and stdio pipes.
pub struct Child {
    process: HANDLE,
    job: HANDLE,
    pub stdin: Option<File>,
    pub stdout: Option<File>,
    pub stderr: Option<File>,
}

// Handles are plain kernel handles; safe to move across threads.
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

    /// Peak memory used by any process in the job, in bytes.
    pub fn peak_memory(&self) -> usize {
        // SAFETY: querying our own job.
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
        // SAFETY: closing our own handles; KILL_ON_JOB_CLOSE ends the child.
        unsafe {
            CloseHandle(self.process);
            CloseHandle(self.job);
        }
    }
}

unsafe fn make_pipe() -> io::Result<(HANDLE, HANDLE)> {
    let sa = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: null_mut(),
        bInheritHandle: 1,
    };
    let (mut r, mut w): (HANDLE, HANDLE) = (null_mut(), null_mut());
    if CreatePipe(&mut r, &mut w, &sa, 1 << 20) == 0 {
        return Err(last());
    }
    Ok((r, w))
}

unsafe fn make_job(mode: Mode, limits: &Limits) -> io::Result<HANDLE> {
    let job = CreateJobObjectW(null(), null());
    if job.is_null() {
        return Err(last());
    }
    let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
    info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    if mode != Mode::Plain {
        info.BasicLimitInformation.LimitFlags |= JOB_OBJECT_LIMIT_PROCESS_MEMORY
            | JOB_OBJECT_LIMIT_ACTIVE_PROCESS
            | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
        info.BasicLimitInformation.ActiveProcessLimit = 1;
        info.ProcessMemoryLimit = limits.memory_bytes;
    }
    if SetInformationJobObject(
        job,
        JobObjectExtendedLimitInformation,
        (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast::<c_void>(),
        size_of_val(&info) as u32,
    ) == 0
    {
        CloseHandle(job);
        return Err(last());
    }
    if mode != Mode::Plain {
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
        if SetInformationJobObject(
            job,
            JobObjectBasicUIRestrictions,
            (&ui as *const JOBOBJECT_BASIC_UI_RESTRICTIONS).cast::<c_void>(),
            size_of_val(&ui) as u32,
        ) == 0
        {
            CloseHandle(job);
            return Err(last());
        }
    }
    Ok(job)
}

/// Spawn `exe args...` in the given sandbox mode with stdio pipes.
pub fn spawn(
    exe: &Path,
    args: &[&str],
    mode: Mode,
    ac: Option<&AppContainer>,
    limits: &Limits,
) -> io::Result<Child> {
    // SAFETY: standard Win32 process creation; every handle is closed on all paths
    // that matter for a spike (leaks on rare error paths are acceptable here).
    unsafe {
        let (child_in, parent_in) = make_pipe()?;
        let (parent_out, child_out) = make_pipe()?;
        let (parent_err, child_err) = make_pipe()?;
        for h in [parent_in, parent_out, parent_err] {
            SetHandleInformation(h, HANDLE_FLAG_INHERIT, 0);
        }

        let job = make_job(mode, limits)?;

        // Attribute list: handle whitelist (+ AppContainer capabilities).
        let use_ac = mode == Mode::AppContainer;
        let count = if use_ac { 2 } else { 1 };
        let mut size = 0usize;
        InitializeProcThreadAttributeList(null_mut(), count, 0, &mut size);
        let mut attr_buf = vec![0u64; size.div_ceil(8)];
        let list = attr_buf.as_mut_ptr().cast::<c_void>() as LPPROC_THREAD_ATTRIBUTE_LIST;
        if InitializeProcThreadAttributeList(list, count, 0, &mut size) == 0 {
            return Err(last());
        }
        let handles: [HANDLE; 3] = [child_in, child_out, child_err];
        if UpdateProcThreadAttribute(
            list,
            0,
            PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
            handles.as_ptr().cast::<c_void>(),
            size_of_val(&handles),
            null_mut(),
            null(),
        ) == 0
        {
            return Err(last());
        }
        let mut caps: SECURITY_CAPABILITIES = zeroed();
        if use_ac {
            let ac = ac.ok_or_else(|| io::Error::other("AppContainer mode needs a profile"))?;
            caps.AppContainerSid = ac.sid;
            caps.Capabilities = null_mut();
            caps.CapabilityCount = 0;
            if UpdateProcThreadAttribute(
                list,
                0,
                PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES as usize,
                (&caps as *const SECURITY_CAPABILITIES).cast::<c_void>(),
                size_of::<SECURITY_CAPABILITIES>(),
                null_mut(),
                null(),
            ) == 0
            {
                return Err(last());
            }
        }

        let mut si: STARTUPINFOEXW = zeroed();
        si.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        si.StartupInfo.hStdInput = child_in;
        si.StartupInfo.hStdOutput = child_out;
        si.StartupInfo.hStdError = child_err;
        si.lpAttributeList = list;

        let mut cmd = format!("\"{}\"", exe.display());
        for a in args {
            cmd.push_str(" \"");
            cmd.push_str(a);
            cmd.push('"');
        }
        let mut cmdw = wide(&cmd);
        let flags = EXTENDED_STARTUPINFO_PRESENT | CREATE_SUSPENDED | CREATE_NO_WINDOW;
        let mut pi: PROCESS_INFORMATION = zeroed();
        let si_ptr = (&si as *const STARTUPINFOEXW).cast::<STARTUPINFOW>();

        let ok = if mode == Mode::LowIl {
            let token = low_integrity_token()?;
            let ok = CreateProcessAsUserW(
                token,
                null(),
                cmdw.as_mut_ptr(),
                null(),
                null(),
                1,
                flags,
                null(),
                null(),
                si_ptr,
                &mut pi,
            );
            CloseHandle(token);
            ok
        } else {
            CreateProcessW(
                null(),
                cmdw.as_mut_ptr(),
                null(),
                null(),
                1,
                flags,
                null(),
                null(),
                si_ptr,
                &mut pi,
            )
        };
        let create_err = last();
        DeleteProcThreadAttributeList(list);
        for h in [child_in, child_out, child_err] {
            CloseHandle(h);
        }
        if ok == 0 {
            CloseHandle(job);
            return Err(create_err);
        }
        if AssignProcessToJobObject(job, pi.hProcess) == 0 {
            let e = last();
            TerminateProcess(pi.hProcess, 1);
            CloseHandle(pi.hThread);
            CloseHandle(pi.hProcess);
            CloseHandle(job);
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
