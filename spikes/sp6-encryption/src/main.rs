//! SP-6 benchmark. Usage: sp6-encryption <work_dir> [chunks=100000]

mod encdir;

use encdir::{EncDir, ReadMode};
use std::path::{Path, PathBuf};
use std::time::Instant;
use tantivy::collector::TopDocs;
use tantivy::query::QueryParser;
use tantivy::schema::{Schema, STORED, TEXT};
use tantivy::{doc, Index, IndexSettings, IndexWriter, TantivyDocument};

const CANARY: &str = "zqxcanaryword";

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn zipf(&mut self, n: usize) -> usize {
        // cheap Zipf-like: rank = n^(u^1.6)
        let u = (self.next() % 1_000_000) as f64 / 1_000_000.0;
        ((n as f64).powf(u.powf(1.6)) as usize).min(n - 1)
    }
}

fn vocab(n: usize) -> Vec<String> {
    let syl = [
        "ka", "ri", "to", "ne", "su", "ma", "lo", "pe", "di", "ga", "vo", "ze", "ba", "chi", "ru",
        "sha", "te", "no", "pi", "yu",
    ];
    let mut r = Rng(7);
    (0..n)
        .map(|_| {
            (0..(2 + r.next() % 3))
                .map(|_| syl[(r.next() % syl.len() as u64) as usize])
                .collect()
        })
        .collect()
}

fn dir_size(p: &Path) -> u64 {
    std::fs::read_dir(p)
        .unwrap()
        .flatten()
        .map(|e| e.metadata().map(|m| m.len()).unwrap_or(0))
        .sum()
}

fn pct(v: &mut [f64], q: f64) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    v[((v.len() as f64 * q) as usize).min(v.len() - 1)]
}

fn build(dir: Box<dyn tantivy::Directory>, chunks: &[String]) -> f64 {
    let mut sb = Schema::builder();
    let text = sb.add_text_field("text", TEXT);
    let id = sb.add_u64_field("id", STORED);
    let index = Index::create(dir, sb.build(), IndexSettings::default()).unwrap();
    let t = Instant::now();
    let mut w: IndexWriter<TantivyDocument> =
        index.writer_with_num_threads(4, 400_000_000).unwrap();
    for (i, c) in chunks.iter().enumerate() {
        w.add_document(doc!(text => c.as_str(), id => i as u64))
            .unwrap();
    }
    w.commit().unwrap();
    w.wait_merging_threads().unwrap();
    t.elapsed().as_secs_f64()
}

/// Returns (open_ms, p50_ms, p95_ms, total_hits_check)
fn search(
    dir: Box<dyn tantivy::Directory>,
    queries: &[String],
) -> Result<(f64, f64, f64, usize), String> {
    let t = Instant::now();
    let index = Index::open(dir).map_err(|e| e.to_string())?;
    let reader = index.reader().map_err(|e| e.to_string())?;
    let searcher = reader.searcher();
    let open_ms = t.elapsed().as_secs_f64() * 1000.0;
    let text = index.schema().get_field("text").unwrap();
    let qp = QueryParser::for_index(&index, vec![text]);
    let mut hits = 0;
    for q in queries.iter().take(50) {
        let _ = searcher.search(&qp.parse_query(q).unwrap(), &TopDocs::with_limit(10));
        // warm-up
    }
    let mut lat = Vec::new();
    for q in queries {
        let t = Instant::now();
        let r = searcher
            .search(&qp.parse_query(q).unwrap(), &TopDocs::with_limit(10))
            .map_err(|e| e.to_string())?;
        lat.push(t.elapsed().as_secs_f64() * 1000.0);
        hits += r.len();
    }
    let canary = searcher
        .search(&qp.parse_query(CANARY).unwrap(), &TopDocs::with_limit(1))
        .map_err(|e| e.to_string())?
        .len();
    Ok((
        open_ms,
        pct(&mut lat.clone(), 0.5),
        pct(&mut lat, 0.95),
        hits + canary * 1_000_000,
    ))
}

/// Shannon entropy (bits/byte) over all files in a directory. Encrypted data ≈ 8.0;
/// Tantivy compresses its term dictionary, so a raw substring search can't prove leakage.
fn entropy(dir: &Path) -> f64 {
    let mut counts = [0u64; 256];
    let mut n = 0u64;
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        for b in std::fs::read(e.path()).unwrap_or_default() {
            counts[b as usize] += 1;
            n += 1;
        }
    }
    counts
        .iter()
        .filter(|&&c| c > 0)
        .map(|&c| {
            let p = c as f64 / n as f64;
            -p * p.log2()
        })
        .sum()
}

fn main() {
    let work = PathBuf::from(
        std::env::args()
            .nth(1)
            .expect("usage: sp6-encryption <work_dir> [chunks]"),
    );
    let n: usize = std::env::args()
        .nth(2)
        .and_then(|s| s.parse().ok())
        .unwrap_or(100_000);
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();

    let mut key = [0u8; 32];
    getrandom::fill(&mut key).unwrap();

    // ---------------- corpus
    let v = vocab(20_000);
    let mut r = Rng(42);
    let mut chunks: Vec<String> = (0..n)
        .map(|_| {
            (0..60)
                .map(|_| v[r.zipf(v.len())].as_str())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect();
    chunks[777].push_str(&format!(" {CANARY}"));
    let queries: Vec<String> = (0..300)
        .map(|_| {
            format!(
                "{} {}",
                v[100 + (r.next() % 4900) as usize],
                v[100 + (r.next() % 4900) as usize]
            )
        })
        .collect();
    let text_mb = chunks.iter().map(|c| c.len()).sum::<usize>() as f64 / 1e6;
    println!("Corpus: {n} chunks × 60 words ({text_mb:.1} MB text), 300 two-term queries\n");

    // ---------------- keyword index: plain vs encrypted
    println!(
        "| Index | Build s | Size MB | Open ms | Search p50 ms | Search p95 ms | Overhead p50 |"
    );
    println!("|---|---|---|---|---|---|---|");
    let plain = work.join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let b = build(
        Box::new(tantivy::directory::MmapDirectory::open(&plain).unwrap()),
        &chunks,
    );
    let (o, p50_plain, p95, h_plain) = search(
        Box::new(tantivy::directory::MmapDirectory::open(&plain).unwrap()),
        &queries,
    )
    .unwrap();
    println!(
        "| plain (mmap) | {b:.1} | {:.1} | {o:.1} | {p50_plain:.3} | {p95:.3} | baseline |",
        dir_size(&plain) as f64 / 1e6
    );

    let mut enc_dirs = Vec::new();
    for (block, label) in [(4096usize, "4K"), (16384, "16K"), (65536, "64K")] {
        let d = work.join(format!("enc{label}"));
        std::fs::create_dir_all(&d).unwrap();
        let b = build(
            Box::new(EncDir::open(&d, &key, block, ReadMode::Lazy { cache_blocks: 256 }).unwrap()),
            &chunks,
        );
        for (mode, mname) in [
            (ReadMode::Lazy { cache_blocks: 0 }, "lazy, no cache"),
            (
                ReadMode::Lazy { cache_blocks: 256 },
                "lazy, 256-block cache",
            ),
            (ReadMode::Full, "full decrypt to RAM"),
        ] {
            match search(Box::new(EncDir::open(&d, &key, block, mode).unwrap()), &queries) {
                Ok((o, p50, p95, h)) => println!(
                    "| encrypted {label} blocks, {mname} | {b:.1} | {:.1} | {o:.1} | {p50:.3} | {p95:.3} | {:+.0}%{} |",
                    dir_size(&d) as f64 / 1e6,
                    (p50 / p50_plain - 1.0) * 100.0,
                    if h == h_plain { "" } else { " ⚠️ results differ" }
                ),
                Err(e) => println!("| encrypted {label}, {mname} | ERROR {e} |"),
            }
        }
        enc_dirs.push((d, block));
    }

    // ---------------- leakage & tamper
    println!("\nByte entropy (encrypted should be ~8.0000 bits/byte):");
    println!("  plain index: {:.4}", entropy(&plain));
    for (d, _) in &enc_dirs {
        println!(
            "  {}: {:.4}",
            d.file_name().unwrap().to_string_lossy(),
            entropy(d)
        );
    }
    let (d16, b16) = &enc_dirs[1];
    let biggest = std::fs::read_dir(d16)
        .unwrap()
        .flatten()
        .max_by_key(|e| e.metadata().unwrap().len())
        .unwrap()
        .path();
    let mut bytes = std::fs::read(&biggest).unwrap();
    let pos = 24 + 100;
    bytes[pos] ^= 0x01;
    std::fs::write(&biggest, &bytes).unwrap();
    let res = search(
        Box::new(EncDir::open(d16, &key, *b16, ReadMode::Full).unwrap()),
        &queries,
    );
    println!(
        "Tamper test (1 bit flipped in largest segment file): {}",
        match res {
            Err(e) => format!("REJECTED ✅ ({})", e.chars().take(90).collect::<String>()),
            Ok(_) => "NOT detected ⚠️".into(),
        }
    );
    let mut wrong = key;
    wrong[0] ^= 1;
    let res = search(
        Box::new(EncDir::open(&enc_dirs[0].0, &wrong, 4096, ReadMode::Full).unwrap()),
        &queries,
    );
    println!(
        "Wrong key: {}",
        if res.is_err() {
            "REJECTED ✅"
        } else {
            "opened ⚠️"
        }
    );

    // ---------------- vectors
    println!("\n| Vectors (384-dim int8) | File MB | Load+decrypt ms | Search 1 thread p50 ms | Search 4 threads p50 ms |");
    println!("|---|---|---|---|---|");
    for nv in [100_000usize, 500_000] {
        let dim = 384;
        let mut vr = Rng(9);
        let vecs: Vec<i8> = (0..nv * dim).map(|_| (vr.next() % 255) as i8).collect();
        let raw: Vec<u8> = vecs.iter().map(|&x| x as u8).collect();
        let path = work.join(format!("vectors_{nv}.kenc"));
        std::fs::write(&path, encdir_encrypt(&key, &raw)).unwrap();
        let t = Instant::now();
        let loaded = encdir_decrypt(&key, &std::fs::read(&path).unwrap());
        let load_ms = t.elapsed().as_secs_f64() * 1000.0;
        let m: Vec<i8> = loaded.iter().map(|&x| x as i8).collect();
        let q: Vec<i8> = (0..dim).map(|_| (vr.next() % 255) as i8).collect();
        let mut l1 = Vec::new();
        let mut l4 = Vec::new();
        for _ in 0..20 {
            let t = Instant::now();
            std::hint::black_box(topk(&m, &q, dim, 10, 1));
            l1.push(t.elapsed().as_secs_f64() * 1000.0);
            let t = Instant::now();
            std::hint::black_box(topk(&m, &q, dim, 10, 4));
            l4.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        println!(
            "| {nv} | {:.0} | {load_ms:.0} | {:.1} | {:.1} |",
            std::fs::metadata(&path).unwrap().len() as f64 / 1e6,
            pct(&mut l1, 0.5),
            pct(&mut l4, 0.5)
        );
    }

    // ---------------- DPAPI key wrapping
    #[cfg(windows)]
    dpapi::demo(&key);
}

fn encdir_encrypt(key: &[u8; 32], data: &[u8]) -> Vec<u8> {
    use chacha20poly1305::aead::{Aead, KeyInit};
    let c = chacha20poly1305::XChaCha20Poly1305::new(key.into());
    let mut n = [0u8; 24];
    getrandom::fill(&mut n).unwrap();
    let mut out = n.to_vec();
    out.extend(c.encrypt((&n).into(), data).unwrap());
    out
}

fn encdir_decrypt(key: &[u8; 32], data: &[u8]) -> Vec<u8> {
    use chacha20poly1305::aead::{Aead, KeyInit};
    let c = chacha20poly1305::XChaCha20Poly1305::new(key.into());
    c.decrypt(data[..24].into(), &data[24..]).unwrap()
}

fn topk(m: &[i8], q: &[i8], dim: usize, k: usize, threads: usize) -> Vec<(i32, usize)> {
    let n = m.len() / dim;
    let per = n.div_ceil(threads);
    let parts: Vec<Vec<(i32, usize)>> = std::thread::scope(|s| {
        (0..threads)
            .map(|t| {
                s.spawn(move || {
                    let mut best: Vec<(i32, usize)> = Vec::with_capacity(k + 1);
                    for i in (t * per)..((t + 1) * per).min(n) {
                        let row = &m[i * dim..(i + 1) * dim];
                        let d: i32 = row.iter().zip(q).map(|(&a, &b)| a as i32 * b as i32).sum();
                        if best.len() < k || d > best[best.len() - 1].0 {
                            best.push((d, i));
                            best.sort_by(|a, b| b.0.cmp(&a.0));
                            best.truncate(k);
                        }
                    }
                    best
                })
            })
            .collect::<Vec<_>>()
            .into_iter()
            .map(|h| h.join().unwrap())
            .collect()
    });
    let mut all: Vec<_> = parts.into_iter().flatten().collect();
    all.sort_by(|a, b| b.0.cmp(&a.0));
    all.truncate(k);
    all
}

#[cfg(windows)]
mod dpapi {
    #![allow(unsafe_code)]
    use std::time::Instant;
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    fn protect(data: &[u8]) -> Vec<u8> {
        unsafe {
            let inb = CRYPT_INTEGER_BLOB {
                cbData: data.len() as u32,
                pbData: data.as_ptr() as *mut u8,
            };
            let mut out = CRYPT_INTEGER_BLOB {
                cbData: 0,
                pbData: std::ptr::null_mut(),
            };
            assert!(
                CryptProtectData(
                    &inb,
                    std::ptr::null(),
                    std::ptr::null(),
                    std::ptr::null(),
                    std::ptr::null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut out
                ) != 0
            );
            let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
            LocalFree(out.pbData.cast());
            v
        }
    }

    fn unprotect(data: &[u8]) -> Option<Vec<u8>> {
        unsafe {
            let inb = CRYPT_INTEGER_BLOB {
                cbData: data.len() as u32,
                pbData: data.as_ptr() as *mut u8,
            };
            let mut out = CRYPT_INTEGER_BLOB {
                cbData: 0,
                pbData: std::ptr::null_mut(),
            };
            if CryptUnprotectData(
                &inb,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            ) == 0
            {
                return None;
            }
            let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
            LocalFree(out.pbData.cast());
            Some(v)
        }
    }

    pub fn demo(key: &[u8; 32]) {
        let t = Instant::now();
        let wrapped = protect(key);
        let p_ms = t.elapsed().as_secs_f64() * 1000.0;
        let t = Instant::now();
        let back = unprotect(&wrapped);
        let u_ms = t.elapsed().as_secs_f64() * 1000.0;
        let mut tampered = wrapped.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 1;
        println!("\nDPAPI key wrapping (current user):");
        println!(
            "  32-byte key → {}-byte wrapped blob | protect {p_ms:.2} ms | unprotect {u_ms:.2} ms",
            wrapped.len()
        );
        println!(
            "  round trip matches: {}",
            back.as_deref() == Some(&key[..])
        );
        println!(
            "  raw key bytes appear in wrapped blob: {}",
            wrapped.windows(32).any(|w| w == key)
        );
        println!(
            "  tampered blob rejected: {}",
            unprotect(&tampered).is_none()
        );
    }
}
