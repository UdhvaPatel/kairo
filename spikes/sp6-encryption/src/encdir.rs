//! Encrypted Tantivy `Directory`.
//!
//! File format: header (24 B) = "KENC" | version u8 | 3 pad | 16-byte random nonce prefix,
//! then blocks of BLOCK plaintext bytes, each sealed with XChaCha20-Poly1305:
//!   nonce = prefix(16) || block_index (u64 LE)
//!   aad   = block_index (u64 LE) || is_last (u8)        (detects reordering & truncation)
//! The writer always ends with a final block flagged is_last (possibly empty).

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use std::collections::HashMap;
use std::io::{self, Write};
use std::ops::Range;
use std::path::Path;
use std::sync::{Arc, Mutex};
use tantivy::directory::error::{DeleteError, OpenReadError, OpenWriteError};
use tantivy::directory::{
    AntiCallToken, Directory, FileHandle, FileSlice, MmapDirectory, OwnedBytes, TerminatingWrite,
    WatchCallback, WatchHandle, WritePtr,
};
use tantivy::HasLen;

const MAGIC: &[u8; 4] = b"KENC";
const HEADER: usize = 24;
const TAG: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadMode {
    /// Decrypt blocks on demand, with a small per-file block cache.
    Lazy { cache_blocks: usize },
    /// Decrypt the whole file into RAM when opened.
    Full,
}

#[derive(Clone)]
pub struct EncDir {
    inner: MmapDirectory,
    cipher: Arc<XChaCha20Poly1305>,
    block: usize,
    mode: ReadMode,
}

impl std::fmt::Debug for EncDir {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "EncDir(block={}, mode={:?})", self.block, self.mode)
    }
}

impl EncDir {
    pub fn open(
        path: &Path,
        key: &[u8; 32],
        block: usize,
        mode: ReadMode,
    ) -> tantivy::Result<Self> {
        Ok(Self {
            inner: MmapDirectory::open(path)?,
            cipher: Arc::new(XChaCha20Poly1305::new(key.into())),
            block,
            mode,
        })
    }
}

fn nonce(prefix: &[u8; 16], idx: u64) -> XNonce {
    let mut n = [0u8; 24];
    n[..16].copy_from_slice(prefix);
    n[16..].copy_from_slice(&idx.to_le_bytes());
    XNonce::clone_from_slice(&n)
}

fn aad(idx: u64, last: bool) -> [u8; 9] {
    let mut a = [0u8; 9];
    a[..8].copy_from_slice(&idx.to_le_bytes());
    a[8] = last as u8;
    a
}

fn seal(
    c: &XChaCha20Poly1305,
    prefix: &[u8; 16],
    idx: u64,
    last: bool,
    msg: &[u8],
) -> io::Result<Vec<u8>> {
    c.encrypt(
        &nonce(prefix, idx),
        Payload {
            msg,
            aad: &aad(idx, last),
        },
    )
    .map_err(|_| io::Error::other("encrypt failed"))
}

fn open_block(
    c: &XChaCha20Poly1305,
    prefix: &[u8; 16],
    idx: u64,
    last: bool,
    ct: &[u8],
) -> io::Result<Vec<u8>> {
    c.decrypt(
        &nonce(prefix, idx),
        Payload {
            msg: ct,
            aad: &aad(idx, last),
        },
    )
    .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "decrypt/authentication failed"))
}

fn new_header() -> io::Result<([u8; HEADER], [u8; 16])> {
    let mut prefix = [0u8; 16];
    getrandom::fill(&mut prefix).map_err(|e| io::Error::other(e.to_string()))?;
    let mut h = [0u8; HEADER];
    h[..4].copy_from_slice(MAGIC);
    h[4] = 1;
    h[8..].copy_from_slice(&prefix);
    Ok((h, prefix))
}

/// Layout of an encrypted file given its total length.
struct Layout {
    prefix: [u8; 16],
    n_full: usize,
    final_ct: usize,
    plain_len: usize,
}

fn layout(header: &[u8], file_len: usize, block: usize) -> io::Result<Layout> {
    if file_len < HEADER + TAG || &header[..4] != MAGIC || header[4] != 1 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "not a Kairo encrypted file",
        ));
    }
    let mut prefix = [0u8; 16];
    prefix.copy_from_slice(&header[8..24]);
    let body = file_len - HEADER;
    let n_full = body / (block + TAG);
    let final_ct = body % (block + TAG);
    if final_ct < TAG {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "truncated file"));
    }
    Ok(Layout {
        prefix,
        n_full,
        final_ct,
        plain_len: n_full * block + final_ct - TAG,
    })
}

/// Encrypt a whole buffer (used for atomic_write).
fn encrypt_all(c: &XChaCha20Poly1305, block: usize, data: &[u8]) -> io::Result<Vec<u8>> {
    let (h, prefix) = new_header()?;
    let mut out = h.to_vec();
    let n_full = data.len() / block;
    for i in 0..n_full {
        out.extend(seal(
            c,
            &prefix,
            i as u64,
            false,
            &data[i * block..(i + 1) * block],
        )?);
    }
    out.extend(seal(
        c,
        &prefix,
        n_full as u64,
        true,
        &data[n_full * block..],
    )?);
    Ok(out)
}

fn decrypt_all(c: &XChaCha20Poly1305, block: usize, raw: &[u8]) -> io::Result<Vec<u8>> {
    let l = layout(&raw[..HEADER.min(raw.len())], raw.len(), block)?;
    let mut out = Vec::with_capacity(l.plain_len);
    for i in 0..=l.n_full {
        let last = i == l.n_full;
        let start = HEADER + i * (block + TAG);
        let len = if last { l.final_ct } else { block + TAG };
        out.extend(open_block(
            c,
            &l.prefix,
            i as u64,
            last,
            &raw[start..start + len],
        )?);
    }
    Ok(out)
}

// ------------------------------------------------------------------ reading

struct LazyHandle {
    slice: FileSlice,
    cipher: Arc<XChaCha20Poly1305>,
    block: usize,
    l: Layout,
    cache: Mutex<HashMap<usize, Arc<Vec<u8>>>>,
    cache_blocks: usize,
}

impl std::fmt::Debug for LazyHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "LazyHandle(len={})", self.l.plain_len)
    }
}

impl HasLen for LazyHandle {
    fn len(&self) -> usize {
        self.l.plain_len
    }
}

impl LazyHandle {
    fn get_block(&self, i: usize) -> io::Result<Arc<Vec<u8>>> {
        if let Some(b) = self.cache.lock().unwrap().get(&i) {
            return Ok(b.clone());
        }
        let last = i == self.l.n_full;
        let start = HEADER + i * (self.block + TAG);
        let len = if last {
            self.l.final_ct
        } else {
            self.block + TAG
        };
        let ct = self.slice.read_bytes_slice(start..start + len)?;
        let pt = Arc::new(open_block(
            &self.cipher,
            &self.l.prefix,
            i as u64,
            last,
            ct.as_slice(),
        )?);
        let mut c = self.cache.lock().unwrap();
        if c.len() >= self.cache_blocks {
            c.clear(); // crude eviction; fine for a spike
        }
        if self.cache_blocks > 0 {
            c.insert(i, pt.clone());
        }
        Ok(pt)
    }
}

impl FileHandle for LazyHandle {
    fn read_bytes(&self, range: Range<usize>) -> io::Result<OwnedBytes> {
        if range.is_empty() {
            return Ok(OwnedBytes::empty());
        }
        let mut out = Vec::with_capacity(range.len());
        let (first, last) = (range.start / self.block, (range.end - 1) / self.block);
        for i in first..=last {
            let b = self.get_block(i)?;
            let bs = i * self.block;
            let s = range.start.max(bs) - bs;
            let e = range.end.min(bs + b.len()) - bs;
            out.extend_from_slice(&b[s..e]);
        }
        Ok(OwnedBytes::new(out))
    }
}

// ------------------------------------------------------------------ writing

struct EncWriter {
    inner: Option<WritePtr>,
    cipher: Arc<XChaCha20Poly1305>,
    prefix: [u8; 16],
    block: usize,
    buf: Vec<u8>,
    idx: u64,
}

impl Write for EncWriter {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let mut rest = data;
        while !rest.is_empty() {
            let take = (self.block - self.buf.len()).min(rest.len());
            self.buf.extend_from_slice(&rest[..take]);
            rest = &rest[take..];
            if self.buf.len() == self.block {
                let ct = seal(&self.cipher, &self.prefix, self.idx, false, &self.buf)?;
                self.inner
                    .as_mut()
                    .ok_or_else(|| io::Error::other("closed"))?
                    .write_all(&ct)?;
                self.idx += 1;
                self.buf.clear();
            }
        }
        Ok(data.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        // Only full blocks are flushed; the tail is sealed on terminate.
        self.inner.as_mut().map_or(Ok(()), |w| w.flush())
    }
}

impl TerminatingWrite for EncWriter {
    fn terminate_ref(&mut self, _: AntiCallToken) -> io::Result<()> {
        let ct = seal(&self.cipher, &self.prefix, self.idx, true, &self.buf)?;
        let mut w = self
            .inner
            .take()
            .ok_or_else(|| io::Error::other("already terminated"))?;
        w.write_all(&ct)?;
        w.terminate()
    }
}

// ------------------------------------------------------------------ Directory

impl Directory for EncDir {
    fn get_file_handle(&self, path: &Path) -> Result<Arc<dyn FileHandle>, OpenReadError> {
        let slice = self.inner.open_read(path)?;
        let wrap = |e: io::Error| OpenReadError::wrap_io_error(e, path.to_path_buf());
        match self.mode {
            ReadMode::Full => {
                let raw = slice.read_bytes().map_err(wrap)?;
                let pt = decrypt_all(&self.cipher, self.block, raw.as_slice()).map_err(wrap)?;
                Ok(Arc::new(OwnedBytes::new(pt)))
            }
            ReadMode::Lazy { cache_blocks } => {
                let header = slice
                    .read_bytes_slice(0..HEADER.min(slice.len()))
                    .map_err(wrap)?;
                let l = layout(header.as_slice(), slice.len(), self.block).map_err(wrap)?;
                Ok(Arc::new(LazyHandle {
                    slice,
                    cipher: self.cipher.clone(),
                    block: self.block,
                    l,
                    cache: Mutex::new(HashMap::new()),
                    cache_blocks,
                }))
            }
        }
    }

    fn delete(&self, path: &Path) -> Result<(), DeleteError> {
        self.inner.delete(path)
    }

    fn exists(&self, path: &Path) -> Result<bool, OpenReadError> {
        self.inner.exists(path)
    }

    fn open_write(&self, path: &Path) -> Result<WritePtr, OpenWriteError> {
        let mut inner = self.inner.open_write(path)?;
        let wrap = |e: io::Error| OpenWriteError::wrap_io_error(e, path.to_path_buf());
        let (h, prefix) = new_header().map_err(wrap)?;
        inner.write_all(&h).map_err(wrap)?;
        Ok(io::BufWriter::new(Box::new(EncWriter {
            inner: Some(inner),
            cipher: self.cipher.clone(),
            prefix,
            block: self.block,
            buf: Vec::with_capacity(self.block),
            idx: 0,
        })))
    }

    fn atomic_read(&self, path: &Path) -> Result<Vec<u8>, OpenReadError> {
        let raw = self.inner.atomic_read(path)?;
        decrypt_all(&self.cipher, self.block, &raw)
            .map_err(|e| OpenReadError::wrap_io_error(e, path.to_path_buf()))
    }

    fn atomic_write(&self, path: &Path, data: &[u8]) -> io::Result<()> {
        self.inner
            .atomic_write(path, &encrypt_all(&self.cipher, self.block, data)?)
    }

    fn sync_directory(&self) -> io::Result<()> {
        self.inner.sync_directory()
    }

    fn watch(&self, cb: WatchCallback) -> tantivy::Result<WatchHandle> {
        self.inner.watch(cb)
    }
}
