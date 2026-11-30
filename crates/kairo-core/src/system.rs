//! What this computer can do (README §13.3 hardware tiers) and whether its disk is encrypted
//! (README §14.8, threat model T6).
//!
//! One fixed PowerShell script, run once in the background, reads (no admin rights needed):
//! - RAM and CPU (CIM);
//! - each display adapter's dedicated memory from the registry (`HardwareInformation.qwMemorySize`,
//!   exact even above 4 GB, unlike `Win32_VideoController.AdapterRAM`);
//! - BitLocker / Device Encryption state of the data folder's drive from the Shell property
//!   `System.Volume.BitLockerProtection` (the `manage-bde`/WMI routes need admin).
//!
//! Nothing user-controlled is put into the script except a validated drive letter.

use serde_json::Value;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const GIB: u64 = 1 << 30;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gpu {
    pub name: String,
    pub vram: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    Lite,
    Standard,
    Pro,
}

impl Tier {
    pub fn label(self) -> &'static str {
        match self {
            // Not "Pro": that is a plan name (plan.rs).
            Tier::Lite => "Light",
            Tier::Standard => "Standard",
            Tier::Pro => "High-end",
        }
    }

    /// What to expect, in plain words (README §13.3).
    pub fn advice(self) -> &'static str {
        match self {
            Tier::Lite => {
                "Search runs well here. Answers written on this computer take 15–30 s on this hardware; Cloud AI answers in a few seconds."
            }
            Tier::Standard => {
                "Your graphics card can write answers on this computer in a few seconds each."
            }
            Tier::Pro => {
                "Your graphics card writes answers on this computer in about a second, with room for larger engines in later versions."
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiskEncryption {
    On,
    /// Encrypting or decrypting right now.
    InProgress,
    /// Encrypted but protection suspended: data is readable without the key.
    Suspended,
    Off,
    Unknown,
}

impl DiskEncryption {
    /// `System.Volume.BitLockerProtection`: 1 on, 2 off, 3 encrypting, 4 decrypting,
    /// 5 suspended, 6 on (locked); anything else unknown (e.g. not encryptable).
    pub fn from_shell_value(v: Option<i64>) -> Self {
        match v {
            Some(1) | Some(6) => Self::On,
            Some(3) | Some(4) => Self::InProgress,
            Some(5) => Self::Suspended,
            Some(2) => Self::Off,
            _ => Self::Unknown,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::On => "on",
            Self::InProgress => "in progress",
            Self::Suspended => "suspended",
            Self::Off => "off",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemInfo {
    pub cpu: String,
    pub cores: u32,
    pub threads: u32,
    pub ram: u64,
    pub gpus: Vec<Gpu>,
    pub drive: char,
    pub disk: DiskEncryption,
}

impl SystemInfo {
    /// The adapter local AI would use: most dedicated memory, ignoring software adapters.
    pub fn best_gpu(&self) -> Option<&Gpu> {
        self.gpus
            .iter()
            .filter(|g| {
                let n = g.name.to_ascii_lowercase();
                !n.contains("microsoft basic") && !n.contains("remote") && !n.contains("virtual")
            })
            .max_by_key(|g| g.vram)
    }

    /// Lite: no GPU with ≥ 3.5 GB dedicated memory (integrated GPUs report 128 MB–2 GB) or
    /// < 8 GB RAM. Standard: 3.5–7.5 GB. Pro: ≥ 7.5 GB. (Cards sold as "4 GB" report a bit less.)
    pub fn tier(&self) -> Tier {
        let vram = self.best_gpu().map_or(0, |g| g.vram);
        if self.ram > 0 && self.ram < 7 * GIB {
            Tier::Lite
        } else if vram >= 7 * GIB + GIB / 2 {
            Tier::Pro
        } else if vram >= 3 * GIB + GIB / 2 {
            Tier::Standard
        } else {
            Tier::Lite
        }
    }
}

/// The drive letter of `path` (e.g. 'C'), if it is a plain drive path.
pub fn drive_of(path: &Path) -> Option<char> {
    let s = path.to_string_lossy();
    let s = s.strip_prefix(r"\\?\").unwrap_or(&s);
    let mut chars = s.chars();
    match (chars.next(), chars.next()) {
        (Some(c), Some(':')) if c.is_ascii_alphabetic() => Some(c.to_ascii_uppercase()),
        _ => None,
    }
}

fn script(drive: char) -> String {
    // `drive` is a validated ASCII letter (drive_of), the only value put into the script.
    format!(
        r#"$ErrorActionPreference = 'SilentlyContinue'
$cs = Get-CimInstance Win32_ComputerSystem
$cpu = Get-CimInstance Win32_Processor | Select-Object -First 1
$gpus = @()
Get-ChildItem 'HKLM:\SYSTEM\CurrentControlSet\Control\Class\{{4d36e968-e325-11ce-bfc1-08002be10318}}' | ForEach-Object {{
  $p = Get-ItemProperty $_.PSPath
  if ($p.DriverDesc) {{
    $m = $p.'HardwareInformation.qwMemorySize'
    if ($null -eq $m) {{ $m = $p.'HardwareInformation.MemorySize' }}
    if ($m -is [byte[]]) {{ $m = [BitConverter]::ToUInt64([byte[]]($m + (New-Object byte[] 8))[0..7], 0) }}
    $gpus += [pscustomobject]@{{ name = [string]$p.DriverDesc; vram = [uint64]$m }}
  }}
}}
$bl = (New-Object -ComObject Shell.Application).NameSpace('{drive}:').Self.ExtendedProperty('System.Volume.BitLockerProtection')
[pscustomobject]@{{ ram = [uint64]$cs.TotalPhysicalMemory; cpu = [string]$cpu.Name; cores = [int]$cpu.NumberOfCores; threads = [int]$cpu.NumberOfLogicalProcessors; gpus = $gpus; bitlocker = $bl }} | ConvertTo-Json -Compress -Depth 4"#
    )
}

/// Parse the script's JSON (separate so it can be tested without PowerShell).
pub fn parse(json: &str, drive: char) -> Result<SystemInfo, String> {
    let v: Value = serde_json::from_str(json.trim()).map_err(|e| format!("system info: {e}"))?;
    // ConvertTo-Json writes a single adapter as an object, several as an array.
    let gpus = match &v["gpus"] {
        Value::Array(a) => a.clone(),
        Value::Object(_) => vec![v["gpus"].clone()],
        _ => Vec::new(),
    };
    Ok(SystemInfo {
        cpu: v["cpu"].as_str().unwrap_or_default().trim().to_string(),
        cores: v["cores"].as_u64().unwrap_or(0) as u32,
        threads: v["threads"].as_u64().unwrap_or(0) as u32,
        ram: v["ram"].as_u64().unwrap_or(0),
        gpus: gpus
            .iter()
            .filter_map(|g| {
                Some(Gpu {
                    name: g["name"].as_str()?.trim().to_string(),
                    vram: g["vram"].as_u64().unwrap_or(0),
                })
            })
            .collect(),
        drive,
        disk: DiskEncryption::from_shell_value(v["bitlocker"].as_i64()),
    })
}

/// Detect hardware and disk encryption for the drive holding `data_dir` (~1 s).
pub fn detect(data_dir: &Path) -> Result<SystemInfo, String> {
    let drive = drive_of(data_dir).unwrap_or('C');
    let ps = std::env::var_os("SystemRoot")
        .map(|r| {
            Path::new(&r)
                .join(r"System32\WindowsPowerShell\v1.0\powershell.exe")
                .to_path_buf()
        })
        .ok_or("SystemRoot not set")?;
    let mut child = Command::new(ps)
        .args(["-NoProfile", "-NonInteractive", "-Command", &script(drive)])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("system info: {e}"))?;
    let t0 = Instant::now();
    loop {
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(_) => break,
            None if t0.elapsed() > Duration::from_secs(20) => {
                let _ = child.kill();
                return Err("system info: timed out".into());
            }
            None => std::thread::sleep(Duration::from_millis(50)),
        }
    }
    let mut out = String::new();
    if let Some(mut so) = child.stdout.take() {
        std::io::Read::read_to_string(&mut so, &mut out).map_err(|e| e.to_string())?;
    }
    parse(&out, drive)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(ram_gb: u64, gpus: &[(&str, u64)]) -> SystemInfo {
        SystemInfo {
            cpu: "cpu".into(),
            cores: 4,
            threads: 8,
            ram: ram_gb * GIB,
            gpus: gpus
                .iter()
                .map(|(n, v)| Gpu {
                    name: n.to_string(),
                    vram: *v,
                })
                .collect(),
            drive: 'C',
            disk: DiskEncryption::Unknown,
        }
    }

    #[test]
    fn tiers_follow_dedicated_gpu_memory() {
        // RTX 3050 Laptop reports 4 GB as ~4,293,918,720 bytes.
        let laptop = info(
            16,
            &[
                ("Intel(R) UHD Graphics", 128 << 20),
                ("NVIDIA GeForce RTX 3050 Laptop GPU", 4_293_918_720),
            ],
        );
        assert_eq!(laptop.tier(), Tier::Standard);
        assert_eq!(
            laptop.best_gpu().unwrap().name,
            "NVIDIA GeForce RTX 3050 Laptop GPU"
        );
        assert_eq!(
            info(16, &[("Intel(R) Iris(R) Xe Graphics", 128 << 20)]).tier(),
            Tier::Lite
        );
        assert_eq!(
            info(32, &[("AMD Radeon RX 7800 XT", 16 * GIB)]).tier(),
            Tier::Pro
        );
        assert_eq!(info(16, &[]).tier(), Tier::Lite);
        assert_eq!(
            info(4, &[("NVIDIA GeForce RTX 3060", 12 * GIB)]).tier(),
            Tier::Lite,
            "too little RAM"
        );
        assert_eq!(
            info(16, &[("Microsoft Basic Display Adapter", 8 * GIB)]).tier(),
            Tier::Lite
        );
    }

    #[test]
    fn parses_powershell_json_with_one_or_many_adapters() {
        let one = r#"{"ram":17014484992,"cpu":"12th Gen Intel(R) Core(TM) i7-12650H ","cores":10,"threads":16,"gpus":{"name":"NVIDIA GeForce RTX 3050 Laptop GPU","vram":4293918720},"bitlocker":1}"#;
        let i = parse(one, 'C').unwrap();
        assert_eq!(i.gpus.len(), 1);
        assert_eq!(i.cpu, "12th Gen Intel(R) Core(TM) i7-12650H");
        assert_eq!(i.disk, DiskEncryption::On);
        let many = r#"{"ram":8589934592,"cpu":"x","cores":2,"threads":4,"gpus":[{"name":"A","vram":1},{"name":"B","vram":null}],"bitlocker":null}"#;
        let i = parse(many, 'D').unwrap();
        assert_eq!(i.gpus.len(), 2);
        assert_eq!(i.gpus[1].vram, 0);
        assert_eq!(i.disk, DiskEncryption::Unknown);
        assert!(parse("not json", 'C').is_err());
    }

    #[test]
    fn bitlocker_values_and_drive_letters() {
        assert_eq!(
            DiskEncryption::from_shell_value(Some(2)),
            DiskEncryption::Off
        );
        assert_eq!(
            DiskEncryption::from_shell_value(Some(5)),
            DiskEncryption::Suspended
        );
        assert_eq!(
            DiskEncryption::from_shell_value(Some(3)),
            DiskEncryption::InProgress
        );
        assert_eq!(drive_of(Path::new(r"C:\Users\x\AppData")), Some('C'));
        assert_eq!(drive_of(Path::new(r"\\?\d:\data")), Some('D'));
        assert_eq!(drive_of(Path::new(r"\\server\share\x")), None);
        assert_eq!(drive_of(Path::new("relative")), None);
        // Only a letter ever reaches the script.
        assert!(script('E').contains("NameSpace('E:')"));
    }
}
