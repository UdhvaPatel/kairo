//! Does SQLCipher build on Windows, and what does encryption cost?
use rusqlite::{params, Connection};
use std::time::Instant;

fn bench(path: &str, key: Option<&str>) -> (f64, f64, f64, bool) {
    let _ = std::fs::remove_file(path);
    let c = Connection::open(path).unwrap();
    if let Some(k) = key {
        c.pragma_update(None, "key", k).unwrap();
    }
    c.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE chunks(id INTEGER PRIMARY KEY, doc TEXT, text TEXT); CREATE INDEX d ON chunks(doc);").unwrap();
    let t = Instant::now();
    let tx = c.unchecked_transaction().unwrap();
    {
        let mut st = tx.prepare("INSERT INTO chunks(doc, text) VALUES (?1, ?2)").unwrap();
        for i in 0..100_000 {
            st.execute(params![format!("doc{}", i % 5000), format!("chunk {i} canaryzqx lorem ipsum dolor sit amet consectetur adipiscing elit sed do eiusmod tempor")]).unwrap();
        }
    }
    tx.commit().unwrap();
    let insert = t.elapsed().as_secs_f64();
    let t = Instant::now();
    let mut st = c.prepare("SELECT text FROM chunks WHERE id = ?1").unwrap();
    for i in 0..20_000u64 {
        let _: String = st.query_row([(i * 7919) % 100_000 + 1], |r| r.get(0)).unwrap();
    }
    let point_us = t.elapsed().as_secs_f64() * 1e6 / 20_000.0;
    let t = Instant::now();
    let n: i64 = c.query_row("SELECT count(*) FROM chunks WHERE doc = 'doc42'", [], |r| r.get(0)).unwrap();
    assert!(n > 0);
    let idx_ms = t.elapsed().as_secs_f64() * 1000.0;
    drop(st);
    drop(c);
    let raw = std::fs::read(path).unwrap_or_default();
    let leaks = raw.windows(9).any(|w| w == b"canaryzqx");
    (insert, point_us, idx_ms, leaks)
}

fn main() {
    let dir = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    let c = Connection::open_in_memory().unwrap();
    let v: String = c.query_row("PRAGMA cipher_version", [], |r| r.get(0)).unwrap_or_else(|_| "n/a".into());
    println!("SQLCipher version: {v}");
    println!("| DB | Insert 100k rows s | Point lookup µs | Index query ms | Plaintext in file |\n|---|---|---|---|---|");
    for (label, key) in [("plain (no key)", None), ("encrypted (key)", Some("x'2DD29CA851E7B56E4697B0E1F08507293D761A05CE4D1B628663F411A8086D99'"))] {
        let (i, p, q, l) = bench(&format!("{dir}/sqlc_{}.db", key.is_some()), key);
        println!("| {label} | {i:.2} | {p:.1} | {q:.2} | {} |", if l { "yes" } else { "no" });
    }
    // wrong key must fail
    let c = Connection::open(format!("{dir}/sqlc_true.db")).unwrap();
    c.pragma_update(None, "key", "x'0000000000000000000000000000000000000000000000000000000000000000'").unwrap();
    let r: Result<i64, _> = c.query_row("SELECT count(*) FROM chunks", [], |r| r.get(0));
    println!("Wrong key rejected: {}", r.is_err());
}
