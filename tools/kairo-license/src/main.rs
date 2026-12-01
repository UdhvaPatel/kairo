//! kairo-license: issue and record Kairo licence keys (ADR-0019). A founder tool; it is never
//! shipped inside the app, which only carries the public key.
//!
//!   kairo-license keygen [--dir DIR] [--no-password]
//!       Create a signing key pair: DIR/license-signing.key (SECRET, password-protected; you are
//!       asked for the password) and DIR/license-signing.pub (build releases with
//!       KAIRO_LICENSE_PUBKEY = its contents). KAIRO_LICENSE_PASSWORD supplies the password
//!       non-interactively (automation only); --no-password skips encryption (tests, dev keys).
//!   kairo-license issue --to NAME --plan starter|plus|pro|beta|teams|enterprise
//!                       [--email EMAIL] [--days N | --expires YYYY-MM-DD | --no-expiry]
//!                       [--tokens N|300k|1.2m|unlimited] [--features a,b,…]
//!                       [--note TEXT] [--dir DIR] [--db FILE]
//!       Sign a key, record it in the ledger, print it. The plan sets the features and the
//!       monthly limit in tokens of text read (Starter 300k ≈ 400 pages, Plus 1.2M ≈ 1,600,
//!       Pro 3M ≈ 4,000; key version 3, ADR-0023); --tokens / --features override
//!       them for one customer.
//!   kairo-license list [--db FILE]
//!   kairo-license revoke ID [--db FILE]
//!   kairo-license export-revoked [--db FILE] [--out FILE]
//!       Write revoked ids for config/license_revoked.txt (the next release refuses them).
//!   kairo-license verify KEY [--dir DIR]
//!   kairo-license dashboard [--dir DIR] [--db FILE] [--out FILE]
//!       Write a private HTML page: keys by plan, every key with its installations and last
//!       use, and (for users who opted in) which features are used. Usage data comes from the
//!       usage service when KAIRO_SUPABASE_URL and KAIRO_SUPABASE_SERVICE_KEY are set
//!       (ADR-0022); the service key is read from the environment only, never stored.
//!
//! DIR defaults to %USERPROFILE%\.kairo; the ledger (SQLite) to DIR\licenses.sqlite.

#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod dashboard;

use kairo_core::license::{self, Check, PLANS};
use rusqlite::{Connection, params};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const SECRET_FILE: &str = "license-signing.key";
const PUBLIC_FILE: &str = "license-signing.pub";

struct Args {
    cmd: String,
    pos: Vec<String>,
    opts: std::collections::HashMap<String, String>,
    flags: std::collections::HashSet<String>,
}

fn parse(raw: &[String]) -> Result<Args, String> {
    let mut a = Args {
        cmd: String::new(),
        pos: vec![],
        opts: Default::default(),
        flags: Default::default(),
    };
    let mut it = raw.iter();
    while let Some(x) = it.next() {
        if let Some(name) = x.strip_prefix("--") {
            if name == "no-expiry" || name == "no-password" {
                a.flags.insert(name.to_string());
            } else {
                let v = it.next().ok_or(format!("--{name} needs a value"))?;
                a.opts.insert(name.to_string(), v.clone());
            }
        } else if a.cmd.is_empty() {
            a.cmd = x.clone();
        } else {
            a.pos.push(x.clone());
        }
    }
    Ok(a)
}

fn home_dir() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(|h| PathBuf::from(h).join(".kairo"))
        .unwrap_or_else(|| PathBuf::from(".kairo"))
}

fn dir(a: &Args) -> PathBuf {
    a.opts
        .get("dir")
        .map(PathBuf::from)
        .unwrap_or_else(home_dir)
}

fn db_path(a: &Args) -> PathBuf {
    a.opts
        .get("db")
        .map(PathBuf::from)
        .unwrap_or_else(|| dir(a).join("licenses.sqlite"))
}

/// The ledger of every key issued: who, which plan, when, until when, revoked or not.
fn open_db(path: &Path) -> Result<Connection, String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let db = Connection::open(path).map_err(|e| e.to_string())?;
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS licenses (
           id TEXT PRIMARY KEY,
           licensee TEXT NOT NULL,
           email TEXT,
           plan TEXT NOT NULL,
           issued TEXT NOT NULL,
           expires TEXT,
           key TEXT NOT NULL,
           revoked INTEGER NOT NULL DEFAULT 0,
           note TEXT,
           created_at INTEGER NOT NULL
         );",
    )
    .map_err(|e| e.to_string())?;
    // Ledgers made before key version 2 gain the plan-detail columns.
    let has_files: bool = db
        .prepare("SELECT 1 FROM pragma_table_info('licenses') WHERE name = 'files_per_month'")
        .and_then(|mut st| st.exists([]))
        .map_err(|e| e.to_string())?;
    if !has_files {
        db.execute_batch(
            "ALTER TABLE licenses ADD COLUMN files_per_month INTEGER;
             ALTER TABLE licenses ADD COLUMN features TEXT;",
        )
        .map_err(|e| e.to_string())?;
    }
    // Key version 3 counts tokens.
    let has_tokens: bool = db
        .prepare("SELECT 1 FROM pragma_table_info('licenses') WHERE name = 'tokens_per_month'")
        .and_then(|mut st| st.exists([]))
        .map_err(|e| e.to_string())?;
    if !has_tokens {
        db.execute_batch("ALTER TABLE licenses ADD COLUMN tokens_per_month INTEGER;")
            .map_err(|e| e.to_string())?;
    }
    Ok(db)
}

fn date_in(days: i64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    kairo_core::answer::date_from_ms(now + days * 86_400_000)
}

fn new_id() -> Result<String, String> {
    let mut b = [0u8; 6];
    getrandom::fill(&mut b).map_err(|e| e.to_string())?;
    Ok(format!(
        "lic_{}",
        b.iter().map(|x| format!("{x:02x}")).collect::<String>()
    ))
}

fn password() -> Option<String> {
    std::env::var("KAIRO_LICENSE_PASSWORD")
        .ok()
        .filter(|p| !p.is_empty())
}

fn keygen(a: &Args) -> Result<(), String> {
    let d = dir(a);
    let (sk_path, pk_path) = (d.join(SECRET_FILE), d.join(PUBLIC_FILE));
    if sk_path.exists() || pk_path.exists() {
        return Err(format!(
            "{} already has a key pair; refusing to overwrite it (keys already issued depend on it)",
            d.display()
        ));
    }
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let encrypt = !a.flags.contains("no-password");
    // With no KAIRO_LICENSE_PASSWORD, minisign asks for the password on the terminal.
    let kp = if encrypt {
        minisign::KeyPair::generate_encrypted_keypair(password())
    } else {
        minisign::KeyPair::generate_unencrypted_keypair()
    }
    .map_err(|e| e.to_string())?;
    let sk_box = kp
        .sk
        .to_box(Some(
            "Kairo licence signing key (SECRET: never commit or share)",
        ))
        .map_err(|e| e.to_string())?;
    std::fs::write(&sk_path, sk_box.to_string()).map_err(|e| e.to_string())?;
    std::fs::write(&pk_path, format!("{}\n", kp.pk.to_base64())).map_err(|e| e.to_string())?;
    println!("Secret key: {}", sk_path.display());
    println!("Public key: {}", pk_path.display());
    println!(
        "Build releases with KAIRO_LICENSE_PUBKEY set to: {}",
        kp.pk.to_base64()
    );
    if !encrypt {
        println!("Note: the secret key is NOT password-protected (--no-password).");
    }
    println!(
        "Back up this folder offline (e.g. an encrypted USB drive) and keep it out of synced folders such as OneDrive."
    );
    println!("The ledger (licenses.sqlite) holds names, emails and keys: protect it the same way.");
    Ok(())
}

fn load_keys(a: &Args) -> Result<(minisign::SecretKey, minisign::PublicKey, String), String> {
    let d = dir(a);
    let sk_text = std::fs::read_to_string(d.join(SECRET_FILE)).map_err(|e| {
        format!(
            "{}: {e} (run: kairo-license keygen)",
            d.join(SECRET_FILE).display()
        )
    })?;
    let pk_text = std::fs::read_to_string(d.join(PUBLIC_FILE)).map_err(|e| e.to_string())?;
    let parse = || minisign::SecretKeyBox::from_string(&sk_text).map_err(|e| e.to_string());
    // Unencrypted (--no-password) keys load directly; otherwise the password comes from
    // KAIRO_LICENSE_PASSWORD or, when that is unset, a terminal prompt.
    let sk = match parse()?.into_unencrypted_secret_key() {
        Ok(sk) if !sk.is_encrypted() => sk,
        _ => parse()?
            .into_secret_key(password())
            .map_err(|e| format!("secret key: {e}"))?,
    };
    let pk = minisign::PublicKey::from_base64(pk_text.trim()).map_err(|e| e.to_string())?;
    Ok((sk, pk, pk_text.trim().to_string()))
}

fn issue(a: &Args) -> Result<(), String> {
    let licensee = a
        .opts
        .get("to")
        .ok_or("--to NAME is required")?
        .trim()
        .to_string();
    let plan = a
        .opts
        .get("plan")
        .ok_or("--plan is required")?
        .trim()
        .to_lowercase();
    if !PLANS.contains(&plan.as_str()) {
        return Err(format!("--plan must be one of: {}", PLANS.join(", ")));
    }
    let issued = date_in(0);
    let expires = if a.flags.contains("no-expiry") {
        None
    } else if let Some(e) = a.opts.get("expires") {
        Some(e.clone())
    } else {
        let days: i64 = a
            .opts
            .get("days")
            .map(|d| d.parse().map_err(|_| "--days must be a number"))
            .transpose()?
            .unwrap_or(90);
        Some(date_in(days))
    };
    let (default_features, default_tokens) = kairo_core::plan::plan_defaults(&plan);
    if a.opts.contains_key("files") {
        return Err(
            "--files is gone: limits are in tokens now. Use --tokens (1 file ≈ 6,000 tokens; e.g. --tokens 1.8m)"
                .into(),
        );
    }
    let tokens_per_month: Option<u64> = match a.opts.get("tokens").map(|t| t.trim()) {
        None => default_tokens,
        Some("unlimited") => None,
        Some(t) => Some(parse_tokens(t)?),
    };
    let features: Vec<String> = match a.opts.get("features") {
        None => default_features.iter().map(|f| f.to_string()).collect(),
        Some(list) => {
            let fs: Vec<String> = list
                .split(',')
                .map(|f| f.trim().to_lowercase())
                .filter(|f| !f.is_empty())
                .collect();
            if let Some(bad) = fs
                .iter()
                .find(|f| !kairo_core::plan::ALL_FEATURES.contains(&f.as_str()))
            {
                return Err(format!(
                    "unknown feature `{bad}`; known: {}",
                    kairo_core::plan::ALL_FEATURES.join(", ")
                ));
            }
            fs
        }
    };
    let id = new_id()?;
    let payload = serde_json::json!({
        "v": 3, "id": id, "licensee": licensee, "plan": plan, "issued": issued, "expires": expires,
        "tokens_per_month": tokens_per_month, "features": features,
    })
    .to_string();
    let (sk, pk, pk_b64) = load_keys(a)?;
    let sig = minisign::sign(Some(&pk), &sk, Cursor::new(payload.as_bytes()), None, None)
        .map_err(|e| e.to_string())?;
    let key = license::encode(&payload, &sig.to_string());
    // Never hand out a key the app would refuse.
    match license::check_key(&key, &pk_b64, &issued) {
        Check::Active(_) => {}
        other => return Err(format!("self-check failed: {other:?}")),
    }
    let db = open_db(&db_path(a))?;
    db.execute(
        "INSERT INTO licenses (id, licensee, email, plan, issued, expires, key, note, created_at,
                               tokens_per_month, features)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, strftime('%s','now'), ?9, ?10)",
        params![
            id,
            licensee,
            a.opts.get("email"),
            plan,
            issued,
            expires,
            key,
            a.opts.get("note"),
            tokens_per_month.map(|t| t as i64),
            features.join(",")
        ],
    )
    .map_err(|e| e.to_string())?;
    println!(
        "Issued {id} · {plan} · {licensee} · {} · expires {}",
        limit_text(tokens_per_month),
        expires.as_deref().unwrap_or("never")
    );
    println!("{key}");
    Ok(())
}

/// `300000`, `300k`, `1.2m` → tokens.
fn parse_tokens(t: &str) -> Result<u64, String> {
    let t = t.trim().to_lowercase().replace(['_', ','], "");
    let (num, mult) = if let Some(n) = t.strip_suffix('k') {
        (n, 1_000.0)
    } else if let Some(n) = t.strip_suffix('m') {
        (n, 1_000_000.0)
    } else {
        (t.as_str(), 1.0)
    };
    let v: f64 = num
        .parse()
        .map_err(|_| "--tokens must be a number (e.g. 300000, 300k, 1.2m) or `unlimited`")?;
    if !(v.is_finite() && v > 0.0) {
        return Err("--tokens must be more than 0".into());
    }
    Ok((v * mult).round() as u64)
}

/// "1.2M tokens/month (about 1,600 pages a month)" / "no monthly limit".
fn limit_text(tokens: Option<u64>) -> String {
    match tokens {
        None => "no monthly limit".into(),
        Some(t) => format!(
            "{} tokens/month ({})",
            kairo_core::plan::thousands(t),
            kairo_core::plan::pages_label(Some(t))
        ),
    }
}

/// A ledger row's limit: tokens (v3), files converted (v2), or the plan's default (v1).
fn ledger_limit(plan: &str, tokens: Option<i64>, files: Option<i64>, v1: bool) -> String {
    let t = match (tokens, files) {
        (Some(t), _) => Some(t.max(0) as u64),
        (None, Some(f)) => Some(f.max(0) as u64 * kairo_core::plan::LEGACY_FILE_TOKENS),
        (None, None) if v1 => kairo_core::plan::plan_defaults(plan).1,
        (None, None) => None,
    };
    limit_text(t)
}

fn list(a: &Args) -> Result<(), String> {
    let db = open_db(&db_path(a))?;
    let mut st = db
        .prepare(
            "SELECT id, plan, licensee, issued, coalesce(expires,'never'), revoked,
                    tokens_per_month, files_per_month, features IS NULL
             FROM licenses ORDER BY created_at",
        )
        .map_err(|e| e.to_string())?;
    let rows = st
        .query_map([], |r| {
            Ok(format!(
                "{}  {:<10} {:<28} issued {}  expires {}  {}{}",
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                ledger_limit(
                    &r.get::<_, String>(1)?,
                    r.get::<_, Option<i64>>(6)?,
                    r.get::<_, Option<i64>>(7)?,
                    r.get::<_, bool>(8)?
                ),
                if r.get::<_, i64>(5)? == 1 {
                    "  REVOKED"
                } else {
                    ""
                }
            ))
        })
        .map_err(|e| e.to_string())?;
    let mut n = 0;
    for r in rows {
        println!("{}", r.map_err(|e| e.to_string())?);
        n += 1;
    }
    println!("{n} licence(s)");
    Ok(())
}

fn revoke(a: &Args) -> Result<(), String> {
    let id = a.pos.first().ok_or("usage: kairo-license revoke ID")?;
    let db = open_db(&db_path(a))?;
    let n = db
        .execute("UPDATE licenses SET revoked = 1 WHERE id = ?1", [id])
        .map_err(|e| e.to_string())?;
    if n == 0 {
        return Err(format!("no licence {id} in the ledger"));
    }
    println!(
        "{id} marked revoked. Keys are checked offline, so run `kairo-license export-revoked`"
    );
    println!("and ship the updated config/license_revoked.txt in the next release.");
    Ok(())
}

fn export_revoked(a: &Args) -> Result<(), String> {
    let db = open_db(&db_path(a))?;
    let mut st = db
        .prepare("SELECT id FROM licenses WHERE revoked = 1 ORDER BY id")
        .map_err(|e| e.to_string())?;
    let ids: Vec<String> = st
        .query_map([], |r| r.get(0))
        .map_err(|e| e.to_string())?
        .collect::<rusqlite::Result<_>>()
        .map_err(|e| e.to_string())?;
    let out = a
        .opts
        .get("out")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("config/license_revoked.txt"));
    let mut text =
        String::from("# Revoked licence ids, one per line (kairo-license export-revoked).\n");
    for id in &ids {
        text.push_str(id);
        text.push('\n');
    }
    std::fs::write(&out, text).map_err(|e| e.to_string())?;
    println!("{} revoked id(s) written to {}", ids.len(), out.display());
    Ok(())
}

fn verify(a: &Args) -> Result<(), String> {
    let key = a.pos.first().ok_or("usage: kairo-license verify KEY")?;
    let pk = std::fs::read_to_string(dir(a).join(PUBLIC_FILE)).map_err(|e| e.to_string())?;
    println!("{:?}", license::check_key(key, pk.trim(), &date_in(0)));
    Ok(())
}

fn dashboard(a: &Args) -> Result<(), String> {
    let db = open_db(&db_path(a))?;
    let mut st = db
        .prepare("SELECT id, licensee, plan, expires, revoked FROM licenses ORDER BY created_at")
        .map_err(|e| e.to_string())?;
    let keys: Vec<dashboard::Key> = st
        .query_map([], |r| {
            Ok(dashboard::Key {
                id: r.get(0)?,
                licensee: r.get(1)?,
                plan: r.get(2)?,
                expires: r.get(3)?,
                revoked: r.get::<_, i64>(4)? == 1,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())?;
    let today = date_in(0);
    let usage = dashboard::fetch(&today)?;
    let out = a
        .opts
        .get("out")
        .map(PathBuf::from)
        .unwrap_or_else(|| dir(a).join("dashboard.html"));
    std::fs::write(&out, dashboard::html(&keys, usage.as_ref(), &today))
        .map_err(|e| format!("{}: {e}", out.display()))?;
    print!("{}", dashboard::summary(&keys, usage.as_ref(), &today));
    println!("Dashboard: {}", out.display());
    Ok(())
}

fn main() -> ExitCode {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let result = parse(&raw).and_then(|a| match a.cmd.as_str() {
        "keygen" => keygen(&a),
        "issue" => issue(&a),
        "list" => list(&a),
        "revoke" => revoke(&a),
        "export-revoked" => export_revoked(&a),
        "verify" => verify(&a),
        "dashboard" => dashboard(&a),
        _ => Err("usage: kairo-license keygen|issue|list|revoke|export-revoked|verify|dashboard (see --help in the source header)".into()),
    });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(v: &[&str]) -> Args {
        parse(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>()).unwrap()
    }

    #[test]
    fn keygen_issue_record_revoke_round_trip() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().to_str().unwrap();
        keygen(&args(&["keygen", "--dir", dir, "--no-password"])).unwrap();
        assert!(
            keygen(&args(&["keygen", "--dir", dir, "--no-password"])).is_err(),
            "never overwrites"
        );
        issue(&args(&[
            "issue",
            "--to",
            "Beta Tester",
            "--plan",
            "beta",
            "--days",
            "30",
            "--dir",
            dir,
        ]))
        .unwrap();
        let db = open_db(&d.path().join("licenses.sqlite")).unwrap();
        let (id, key): (String, String) = db
            .query_row("SELECT id, key FROM licenses", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        let pk = std::fs::read_to_string(d.path().join(PUBLIC_FILE)).unwrap();
        assert!(license::check_key(&key, pk.trim(), &date_in(0)).is_active());
        assert!(matches!(
            license::check_key(&key, pk.trim(), &date_in(31)),
            Check::Expired(_)
        ));
        revoke(&args(&["revoke", &id, "--dir", dir])).unwrap();
        let out = d.path().join("revoked.txt");
        export_revoked(&args(&[
            "export-revoked",
            "--dir",
            dir,
            "--out",
            out.to_str().unwrap(),
        ]))
        .unwrap();
        assert!(std::fs::read_to_string(out).unwrap().contains(&id));
        assert!(
            issue(&args(&[
                "issue", "--to", "X", "--plan", "gold", "--dir", dir
            ]))
            .is_err()
        );
        issue(&args(&[
            "issue", "--to", "Custom", "--plan", "plus", "--tokens", "1.5m", "--dir", dir,
        ]))
        .unwrap();
        assert!(
            issue(&args(&[
                "issue", "--to", "X", "--plan", "plus", "--files", "300", "--dir", dir
            ]))
            .is_err(),
            "--files is refused with a hint"
        );
        assert_eq!(parse_tokens("300k").unwrap(), 300_000);
        assert_eq!(parse_tokens("1,200,000").unwrap(), 1_200_000);
        assert!(parse_tokens("0").is_err());
        assert_eq!(
            ledger_limit("plus", None, Some(200), false),
            "1,200,000 tokens/month (about 1,600 pages a month)"
        );
        assert!(
            issue(&args(&[
                "issue",
                "--to",
                "X",
                "--plan",
                "plus",
                "--features",
                "teleport",
                "--dir",
                dir,
            ]))
            .is_err()
        );
        let key: String = db
            .query_row(
                "SELECT key FROM licenses WHERE licensee = 'Custom'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        match license::check_key(&key, pk.trim(), &date_in(0)) {
            Check::Active(l) => {
                assert_eq!(l.tokens_per_month, Some(1_500_000));
                assert!(l.features.iter().any(|f| f == "multilingual"));
                assert!(!l.features.iter().any(|f| f == "local_ai"));
            }
            other => panic!("{other:?}"),
        }
    }
}
