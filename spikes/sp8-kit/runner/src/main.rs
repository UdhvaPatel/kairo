//! sp8-runner: run a command inside a Job Object that imitates a budget laptop.
//!
//!   sp8-runner [--cores 2] [--rate 100] [--mem-gb 8] [--label NAME] -- <command> [args...]
//!
//! --cores N   pin to N logical processors, preferring the LOWEST efficiency class
//!             (Intel E-cores on hybrid CPUs, which are close to budget-laptop cores)
//! --rate P    hard cap at P% of those cores' capacity (100 = no extra cap)
//! --mem-gb G  job memory limit
//!
//! The runner assigns ITSELF to the job before starting the command, so the command and
//! every child process it starts inherit the limits. Prints elapsed time and peak memory.

#[cfg(not(windows))]
fn main() {
    eprintln!("Windows-only");
}

#[cfg(windows)]
fn main() {
    std::process::exit(imp::run());
}

#[cfg(windows)]
mod imp {
    #![allow(unsafe_code)]
    use std::mem::{size_of, zeroed};
    use std::ptr::{null, null_mut};
    use std::time::Instant;
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::System::JobObjects::*;
    use windows_sys::Win32::System::SystemInformation::{
        GetSystemCpuSetInformation, CpuSetInformation, SYSTEM_CPU_SET_INFORMATION,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    /// (logical processor index, efficiency class) for group 0.
    fn cpu_sets() -> Vec<(u8, u8)> {
        let mut len = 0u32;
        unsafe {
            GetSystemCpuSetInformation(null_mut(), 0, &mut len, GetCurrentProcess(), 0);
            let mut buf = vec![0u64; (len as usize).div_ceil(8)];
            if GetSystemCpuSetInformation(buf.as_mut_ptr().cast(), len, &mut len, GetCurrentProcess(), 0) == 0 {
                return Vec::new();
            }
            let base = buf.as_ptr() as *const u8;
            let mut off = 0usize;
            let mut out = Vec::new();
            while off < len as usize {
                let e = &*(base.add(off) as *const SYSTEM_CPU_SET_INFORMATION);
                if e.Size == 0 {
                    break;
                }
                if e.Type == CpuSetInformation {
                    let c = &e.Anonymous.CpuSet;
                    if c.Group == 0 {
                        out.push((c.LogicalProcessorIndex, c.EfficiencyClass));
                    }
                }
                off += e.Size as usize;
            }
            out
        }
    }

    fn arg<T: std::str::FromStr>(args: &[String], name: &str, default: T) -> T {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .and_then(|v| v.parse().ok())
            .unwrap_or(default)
    }

    pub fn run() -> i32 {
        let all: Vec<String> = std::env::args().skip(1).collect();
        let Some(sep) = all.iter().position(|a| a == "--") else {
            eprintln!("usage: sp8-runner [--cores N] [--rate PCT] [--mem-gb G] [--label NAME] -- <command> [args...]");
            return 2;
        };
        let (opts, cmd) = (&all[..sep], &all[sep + 1..]);
        if cmd.is_empty() {
            eprintln!("missing command");
            return 2;
        }
        let cores: usize = arg(opts, "--cores", 2);
        let rate: u32 = arg(opts, "--rate", 100);
        let mem_gb: u64 = arg(opts, "--mem-gb", 8);
        let label: String = arg(opts, "--label", cmd[0].clone());

        // Pick the lowest-efficiency logical processors (E-cores first).
        let mut sets = cpu_sets();
        let total = sets.len().max(1);
        sets.sort_by_key(|&(idx, class)| (class, idx));
        let chosen: Vec<u8> = sets.iter().take(cores).map(|s| s.0).collect();
        let mask: usize = chosen.iter().fold(0usize, |m, &i| m | (1usize << i));
        let classes: Vec<u8> = sets.iter().take(cores).map(|s| s.1).collect();

        unsafe {
            let job: HANDLE = CreateJobObjectW(null(), null());
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_JOB_MEMORY | JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            info.JobMemoryLimit = (mem_gb as usize) << 30;
            if mask != 0 {
                info.BasicLimitInformation.LimitFlags |= JOB_OBJECT_LIMIT_AFFINITY;
                info.BasicLimitInformation.Affinity = mask;
            }
            SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            if rate < 100 {
                // CpuRate is in 1/100 % of the WHOLE machine; scale to the chosen cores.
                let mut cr: JOBOBJECT_CPU_RATE_CONTROL_INFORMATION = zeroed();
                cr.ControlFlags = JOB_OBJECT_CPU_RATE_CONTROL_ENABLE | JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP;
                cr.Anonymous.CpuRate = ((rate as usize * 100 * chosen.len().max(1)) / total).max(1) as u32;
                SetInformationJobObject(
                    job,
                    JobObjectCpuRateControlInformation,
                    (&cr as *const JOBOBJECT_CPU_RATE_CONTROL_INFORMATION).cast(),
                    size_of::<JOBOBJECT_CPU_RATE_CONTROL_INFORMATION>() as u32,
                );
            }
            if AssignProcessToJobObject(job, GetCurrentProcess()) == 0 {
                eprintln!("could not assign runner to job: {}", std::io::Error::last_os_error());
                return 1;
            }
            eprintln!(
                "[sp8-runner] {label}: cores {chosen:?} (efficiency class {classes:?}, of {total} logical), rate cap {rate}%, memory {mem_gb} GB"
            );
            let t = Instant::now();
            let status = std::process::Command::new(&cmd[0]).args(&cmd[1..]).status();
            let secs = t.elapsed().as_secs_f64();
            let mut q: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
            QueryInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                (&mut q as *mut JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                null_mut(),
            );
            let code = match status {
                Ok(s) => s.code().unwrap_or(1),
                Err(e) => {
                    eprintln!("[sp8-runner] failed to start {}: {e}", cmd[0]);
                    1
                }
            };
            println!(
                "[sp8-runner] {label}: {secs:.2} s, peak job memory {} MB, exit {code}",
                q.PeakJobMemoryUsed >> 20
            );
            code
        }
    }
}
