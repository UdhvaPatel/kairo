//! Broker: owns sandboxed parse workers (Windows). Plays the kairo-core side of ADR-0006.
//!
//! - Reads files only through `kairo_ingest::placeholder::open_for_read` (cloud guard, ADR-0010)
//! - Streams bytes to a worker in an AppContainer; the worker never opens files
//! - Per-file timeout (base + per-MB), worker recycling after N files, restart after any crash

use crate::protocol::{Reply, read_frame, write_frame};
use crate::{Kind, ParsedDoc};
use kairo_ingest::placeholder::{OpenError, open_for_read};
use kairo_sandbox::{AppContainer, Child, spawn_with_ocr_model_dir};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::Duration;

pub const APPCONTAINER_NAME: &str = "Kairo.ParseWorker";

#[derive(Debug, Clone)]
pub struct BrokerConfig {
    pub worker_exe: PathBuf,
    pub memory_limit: usize,
    pub base_timeout: Duration,
    pub timeout_per_mb: Duration,
    pub recycle_after: u32,
    pub max_file_size: u64,
    pub ocr_model_dir: Option<PathBuf>,
}

impl BrokerConfig {
    pub fn new(worker_exe: PathBuf) -> Self {
        Self {
            worker_exe,
            memory_limit: 512 << 20,
            base_timeout: Duration::from_secs(10),
            timeout_per_mb: Duration::from_millis(500),
            recycle_after: 200,
            max_file_size: 50 << 20,
            ocr_model_dir: None,
        }
    }

    pub fn with_ocr_model_dir(mut self, model_dir: Option<PathBuf>) -> Self {
        self.ocr_model_dir = model_dir;
        self
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ParseError {
    #[error("unsupported file type")]
    Unsupported,
    #[error("file larger than the size limit")]
    TooLarge,
    #[error("online-only cloud file (not downloaded)")]
    CloudPlaceholder,
    #[error("file rejected: {0}")]
    Rejected(String),
    #[error("parser crashed (exit code {0:#010x}); worker restarted")]
    Crashed(u32),
    #[error("parser timed out after {0:?}; worker killed")]
    Timeout(Duration),
    #[error("worker protocol error: {0}")]
    Protocol(String),
    #[error(transparent)]
    Io(#[from] io::Error),
}

struct Worker {
    child: Child,
    stdin: std::fs::File,
    rx: Receiver<io::Result<Vec<u8>>>,
    files: u32,
}

pub struct Broker {
    cfg: BrokerConfig,
    ac: AppContainer,
    worker: Option<Worker>,
    pub spawns: u32,
}

impl Broker {
    pub fn new(cfg: BrokerConfig) -> io::Result<Self> {
        let ac = AppContainer::open(APPCONTAINER_NAME)?;
        ac.grant_read_execute(&cfg.worker_exe)?;
        if let Some(dll) = cfg.worker_exe.parent().map(|d| d.join("pdfium.dll")) {
            if dll.exists() {
                ac.grant_read_execute(&dll)?;
            }
        }
        if let Some(dir) = cfg.ocr_model_dir.as_deref().filter(|dir| dir.is_dir()) {
            ac.grant_read_dir(dir)?;
        }
        Ok(Self {
            cfg,
            ac,
            worker: None,
            spawns: 0,
        })
    }

    fn start_worker(&mut self) -> io::Result<()> {
        self.ac.wipe_private_temp();
        let mut child = spawn_with_ocr_model_dir(
            &self.cfg.worker_exe,
            &self.ac,
            self.cfg.memory_limit,
            self.cfg.ocr_model_dir.as_deref(),
        )?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| io::Error::other("no stdin"))?;
        let mut stdout = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("no stdout"))?;
        if let Some(mut stderr) = child.stderr.take() {
            std::thread::spawn(move || {
                let mut sink = Vec::new();
                let _ = stderr.read_to_end(&mut sink);
            });
        }
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            loop {
                let r = read_frame(&mut stdout);
                let end = r.is_err();
                if tx.send(r).is_err() || end {
                    break;
                }
            }
        });
        self.worker = Some(Worker {
            child,
            stdin,
            rx,
            files: 0,
        });
        self.spawns += 1;
        Ok(())
    }

    /// Peak memory of the current worker, if one is running (diagnostics).
    pub fn worker_peak_memory(&self) -> Option<usize> {
        self.worker.as_ref().map(|w| w.child.peak_memory())
    }

    /// Parse a file from disk (cloud-placeholder guarded, size-limited).
    pub fn parse_file(&mut self, path: &Path) -> Result<ParsedDoc, ParseError> {
        let kind = path
            .extension()
            .and_then(|e| e.to_str())
            .and_then(Kind::from_extension)
            .ok_or(ParseError::Unsupported)?;
        let f = open_for_read(path).map_err(|e| match e {
            OpenError::CloudPlaceholder => ParseError::CloudPlaceholder,
            OpenError::Io(e) => ParseError::Io(e),
        })?;
        let mut bytes = Vec::new();
        f.take(self.cfg.max_file_size + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > self.cfg.max_file_size {
            return Err(ParseError::TooLarge);
        }
        self.parse_bytes(kind as u8, &bytes)
    }

    /// Parse bytes of a known kind tag in the sandbox.
    pub fn parse_bytes(&mut self, kind_tag: u8, bytes: &[u8]) -> Result<ParsedDoc, ParseError> {
        let recycle = self
            .worker
            .as_ref()
            .is_some_and(|w| w.files >= self.cfg.recycle_after);
        if recycle {
            self.worker = None;
        }
        if self.worker.is_none() {
            self.start_worker()?;
        }
        let timeout = match kind_tag {
            tag if tag == Kind::Video as u8 => Duration::from_secs(180),
            tag if tag == Kind::Image as u8 => Duration::from_secs(60),
            _ => self.cfg.base_timeout + self.cfg.timeout_per_mb * (bytes.len() as u32 >> 20),
        };
        let mut msg = Vec::with_capacity(bytes.len() + 1);
        msg.push(kind_tag);
        msg.extend_from_slice(bytes);

        let w = self
            .worker
            .as_mut()
            .ok_or_else(|| ParseError::Protocol("no worker".into()))?;
        w.files += 1;
        let outcome = match write_frame(&mut w.stdin, &msg) {
            Err(_) => Err(ParseError::Crashed(w.child.wait(1_000).unwrap_or(0))),
            Ok(()) => match w.rx.recv_timeout(timeout) {
                Ok(Ok(reply)) => match serde_json::from_slice::<Reply>(&reply) {
                    Ok(Reply::Ok(doc)) => Ok(doc),
                    Ok(Reply::Rejected(why)) => Err(ParseError::Rejected(why)),
                    Err(e) => Err(ParseError::Protocol(e.to_string())),
                },
                Ok(Err(_)) | Err(RecvTimeoutError::Disconnected) => {
                    Err(ParseError::Crashed(w.child.wait(1_000).unwrap_or(0)))
                }
                Err(RecvTimeoutError::Timeout) => {
                    w.child.kill();
                    Err(ParseError::Timeout(timeout))
                }
            },
        };
        if matches!(
            outcome,
            Err(ParseError::Crashed(_) | ParseError::Timeout(_) | ParseError::Protocol(_))
        ) {
            self.worker = None; // restart on next call
        }
        outcome
    }
}
