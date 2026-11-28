//! Encrypted Tantivy `Directory` (ADR-0009, ported from spike SP-6).
//!
//! File format: 24-byte header = "KENC" | version | 3 pad | 16-byte random nonce prefix,
//! then 64 KiB plaintext blocks sealed with XChaCha20-Poly1305:
//!   nonce = prefix || block index (u64 LE);  aad = block index || is_last
//! The last block is always flagged (possibly empty), so reordering and truncation fail
//! authentication. Decrypted blocks live in one shared, size-bounded LRU cache.

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use std::collections::HashMap;
use std::io::{self, Write};
use std::ops::Range;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tantivy::HasLen;
use tantivy::directory::error::{DeleteError, LockError, OpenReadError, OpenWriteError};
use tantivy::directory::{
    AntiCallToken, Directory, DirectoryLock, FileHandle, FileSlice, Lock, MmapDirectory,
    OwnedBytes, TerminatingWrite, WatchCallback, WatchHandle, WritePtr,
};

const MAGIC: &[u8; 4] = b"KENC";
const HEADER: usize = 24;
const TAG: usize = 16;
pub const BLOCK: usize = 64 * 1024;

/// (file id, block index)
type BlockKey = (u64, usize);
/// (decrypted block, last-used tick)
type BlockEntry = (Arc<Vec<u8>>, u64);

/// Shared LRU cache of decrypted blocks, bounded in bytes.
#[derive(Debug)]
struct BlockCache {
    map: HashMap<BlockKey, BlockEntry>,
    bytes: usize,
    budget: usize,
    tick: u64,
}

impl BlockCache {
    fn get(&mut self, key: (u64, usize)) -> Option<Arc<Vec<u8>>> {
        self.tick += 1;
        let t = self.tick;
        self.map.get_mut(&key).map(|e| {
            e.1 = t;
            e.0.clone()
        })
    }

    fn put(&mut self, key: (u64, usize), v: Arc<Vec<u8>>) {
        self.tick += 1;
        self.bytes += v.len();
        if let Some(old) = self.map.insert(key, (v, self.tick)) {
            self.bytes -= old.0.len();
        }
        if self.bytes > self.budget {
            // Evict the oldest ~25% of entries.
            let mut ages: Vec<((u64, usize), u64)> =
                self.map.iter().map(|(k, e)| (*k, e.1)).collect();
            ages.sort_by_key(|a| a.1);
            for (k, _) in ages.iter().take((ages.len() / 4).max(1)) {
                if let Some(e) = self.map.remove(k) {
                    self.bytes -= e.0.len();
                }
            }
        }
    }

    fn forget_file(&mut self, file: u64) {
        let keys: Vec<_> = self.map.keys().filter(|k| k.0 == file).copied().collect();
        for k in keys {
            if let Some(e) = self.map.remove(&k) {
                self.bytes -= e.0.len();
            }
        }
    }
}

#[derive(Clone)]
pub struct EncDir {
    inner: MmapDirectory,
    cipher: Arc<XChaCha20Poly1305>,
    cache: Arc<Mutex<BlockCache>>,
    next_file: Arc<AtomicU64>,
}

impl std::fmt::Debug for EncDir {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("EncDir")
    }
}

impl EncDir {
    pub fn open(path: &Path, key: &[u8; 32], cache_budget_bytes: usize) -> tantivy::Result<Self> {
        Ok(Self {
            inner: MmapDirectory::open(path)?,
            cipher: Arc::new(XChaCha20Poly1305::new(key.into())),
            cache: Arc::new(Mutex::new(BlockCache {
                map: HashMap::new(),
                bytes: 0,
                budget: cache_budget_bytes,
                tick: 0,
            })),
            next_file: Arc::new(AtomicU64::new(1)),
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
    .map_err(|_| io::Error::other("encryption failed"))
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
    .map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "index block failed authentication (tampered or wrong key)",
        )
    })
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

struct Layout {
    prefix: [u8; 16],
    n_full: usize,
    final_ct: usize,
    plain_len: usize,
}

fn layout(header: &[u8], file_len: usize) -> io::Result<Layout> {
    if file_len < HEADER + TAG || header.len() < HEADER || &header[..4] != MAGIC || header[4] != 1 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "not a Kairo encrypted index file",
        ));
    }
    let mut prefix = [0u8; 16];
    prefix.copy_from_slice(&header[8..24]);
    let body = file_len - HEADER;
    let n_full = body / (BLOCK + TAG);
    let final_ct = body % (BLOCK + TAG);
    if final_ct < TAG {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "truncated index file",
        ));
    }
    Ok(Layout {
        prefix,
        n_full,
        final_ct,
        plain_len: n_full * BLOCK + final_ct - TAG,
    })
}

fn encrypt_all(c: &XChaCha20Poly1305, data: &[u8]) -> io::Result<Vec<u8>> {
    let (h, prefix) = new_header()?;
    let mut out = h.to_vec();
    let n_full = data.len() / BLOCK;
    for i in 0..n_full {
        out.extend(seal(
            c,
            &prefix,
            i as u64,
            false,
            &data[i * BLOCK..(i + 1) * BLOCK],
        )?);
    }
    out.extend(seal(
        c,
        &prefix,
        n_full as u64,
        true,
        &data[n_full * BLOCK..],
    )?);
    Ok(out)
}

fn decrypt_all(c: &XChaCha20Poly1305, raw: &[u8]) -> io::Result<Vec<u8>> {
    let l = layout(&raw[..HEADER.min(raw.len())], raw.len())?;
    let mut out = Vec::with_capacity(l.plain_len);
    for i in 0..=l.n_full {
        let last = i == l.n_full;
        let start = HEADER + i * (BLOCK + TAG);
        let len = if last { l.final_ct } else { BLOCK + TAG };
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

struct Handle {
    file: u64,
    slice: FileSlice,
    cipher: Arc<XChaCha20Poly1305>,
    cache: Arc<Mutex<BlockCache>>,
    l: Layout,
}

impl std::fmt::Debug for Handle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "EncHandle(len={})", self.l.plain_len)
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        if let Ok(mut c) = self.cache.lock() {
            c.forget_file(self.file);
        }
    }
}

impl HasLen for Handle {
    fn len(&self) -> usize {
        self.l.plain_len
    }
}

impl Handle {
    fn block(&self, i: usize) -> io::Result<Arc<Vec<u8>>> {
        if let Some(b) = self
            .cache
            .lock()
            .map_err(|_| io::Error::other("cache poisoned"))?
            .get((self.file, i))
        {
            return Ok(b);
        }
        let last = i == self.l.n_full;
        let start = HEADER + i * (BLOCK + TAG);
        let len = if last { self.l.final_ct } else { BLOCK + TAG };
        let ct = self.slice.read_bytes_slice(start..start + len)?;
        let pt = Arc::new(open_block(
            &self.cipher,
            &self.l.prefix,
            i as u64,
            last,
            ct.as_slice(),
        )?);
        self.cache
            .lock()
            .map_err(|_| io::Error::other("cache poisoned"))?
            .put((self.file, i), pt.clone());
        Ok(pt)
    }
}

impl FileHandle for Handle {
    fn read_bytes(&self, range: Range<usize>) -> io::Result<OwnedBytes> {
        if range.is_empty() {
            return Ok(OwnedBytes::empty());
        }
        if range.end > self.l.plain_len {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "read past end of index file",
            ));
        }
        let mut out = Vec::with_capacity(range.len());
        for i in range.start / BLOCK..=(range.end - 1) / BLOCK {
            let b = self.block(i)?;
            let bs = i * BLOCK;
            out.extend_from_slice(&b[range.start.max(bs) - bs..range.end.min(bs + b.len()) - bs]);
        }
        Ok(OwnedBytes::new(out))
    }
}

struct Writer {
    inner: Option<WritePtr>,
    cipher: Arc<XChaCha20Poly1305>,
    prefix: [u8; 16],
    buf: Vec<u8>,
    idx: u64,
}

impl Write for Writer {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let mut rest = data;
        while !rest.is_empty() {
            let take = (BLOCK - self.buf.len()).min(rest.len());
            self.buf.extend_from_slice(&rest[..take]);
            rest = &rest[take..];
            if self.buf.len() == BLOCK {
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
        self.inner.as_mut().map_or(Ok(()), |w| w.flush())
    }
}

impl TerminatingWrite for Writer {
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

impl Directory for EncDir {
    fn get_file_handle(&self, path: &Path) -> Result<Arc<dyn FileHandle>, OpenReadError> {
        let slice = self.inner.open_read(path)?;
        let wrap = |e: io::Error| OpenReadError::wrap_io_error(e, path.to_path_buf());
        let header = slice
            .read_bytes_slice(0..HEADER.min(slice.len()))
            .map_err(wrap)?;
        let l = layout(header.as_slice(), slice.len()).map_err(wrap)?;
        Ok(Arc::new(Handle {
            file: self.next_file.fetch_add(1, Ordering::Relaxed),
            slice,
            cipher: self.cipher.clone(),
            cache: self.cache.clone(),
            l,
        }))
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
        Ok(io::BufWriter::new(Box::new(Writer {
            inner: Some(inner),
            cipher: self.cipher.clone(),
            prefix,
            buf: Vec::with_capacity(BLOCK),
            idx: 0,
        })))
    }

    fn atomic_read(&self, path: &Path) -> Result<Vec<u8>, OpenReadError> {
        let raw = self.inner.atomic_read(path)?;
        decrypt_all(&self.cipher, &raw)
            .map_err(|e| OpenReadError::wrap_io_error(e, path.to_path_buf()))
    }

    /// Delegate to the mmap directory's OS file locks. The default implementation creates and
    /// deletes lock files, which on Windows fails with "access denied" (not "busy", so no
    /// retry) when another process is deleting the same lock file: concurrent searches failed.
    fn acquire_lock(&self, lock: &Lock) -> Result<DirectoryLock, LockError> {
        self.inner.acquire_lock(lock)
    }

    fn atomic_write(&self, path: &Path, data: &[u8]) -> io::Result<()> {
        self.inner
            .atomic_write(path, &encrypt_all(&self.cipher, data)?)
    }

    fn sync_directory(&self) -> io::Result<()> {
        self.inner.sync_directory()
    }

    fn watch(&self, cb: WatchCallback) -> tantivy::Result<WatchHandle> {
        self.inner.watch(cb)
    }
}
