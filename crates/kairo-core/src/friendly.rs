//! Plain-language messages for the app (new_feature.md §8).
//!
//! Rule: people never see a model name, a command line, a script, a crate or an internal path.
//! Every message says what happened and what to do, with a short code support can look up.
//! The original technical text goes to the diagnostics log (stderr), never on screen.

/// The name people see for an engine (a model in `config/models.json`).
pub fn engine_name(key: &str) -> &'static str {
    if key.contains("kairo-screen-text") {
        "Screen text recognition"
    } else if key.contains("reranker") {
        "Answer ranking engine"
    } else if key.contains("instruct") || key.contains("llama") {
        "Local answer engine"
    } else if key.contains("e5") || key.contains("embed") {
        "Meaning search engine"
    } else {
        "Kairo engine"
    }
}

/// The plan feature an engine belongs to (`plan.rs` ids).
pub fn engine_feature(key: &str) -> &'static str {
    match engine_name(key) {
        "Screen text recognition" => crate::plan::INSTANT,
        "Answer ranking engine" => crate::plan::RANKING,
        "Local answer engine" => crate::plan::LOCAL_AI,
        _ => crate::plan::MEANING,
    }
}

/// What an engine does, one line.
pub fn engine_purpose(key: &str) -> &'static str {
    match engine_name(key) {
        "Screen text recognition" => "Finds visible text in screenshots and sampled video frames",
        "Answer ranking engine" => "Puts the best passages first in answers",
        "Local answer engine" => "Writes answers on this computer, without the internet",
        _ => "Finds passages by meaning, not only by exact words",
    }
}

pub const LOCAL_NOT_INSTALLED: &str = "The local answer engine isn't installed yet. Install it in Settings → Engines, or use Cloud AI. (K-301)";
pub const LOCAL_MISSING: &str =
    "Kairo's local answer engine is missing. Reinstall Kairo to restore it. (K-302)";
pub const MEANING_NOT_INSTALLED: &str = "Search by meaning isn't installed yet. Install it in Settings → Engines; word search works meanwhile. (K-201)";
pub const RANKING_UNAVAILABLE: &str =
    "Better answer ranking is unavailable right now. Install it in Settings → Engines. (K-202)";
pub const ENGINE_TAMPERED: &str = "A downloaded engine failed its safety check and wasn't used. Download it again in Settings → Engines. (K-203)";
pub const READER_MISSING: &str =
    "Kairo's file reader is missing. Reinstall Kairo to restore it. (K-101)";
pub const READER_FAILED: &str =
    "Kairo couldn't start its protected file reader. Restart Kairo and try again. (K-102)";
pub const INDEX_FAILED: &str = "Kairo couldn't open its search index. Restart Kairo; if this keeps happening, contact support. (K-001)";
/// Add folder at the monthly limit (`resets`: the next period's first day, `YYYY-MM-DD`).
pub fn at_limit_add(resets: &str) -> String {
    format!(
        "This month's limit is reached, so Kairo can't read new folders until {resets}. You can still search everything you've added, and remove folders. (K-401)"
    )
}

pub const INTERNAL: &str = "Something went wrong inside Kairo. Restart it and try again. (K-000)";

/// Map an internal error to what people see. Messages already written for people pass
/// through unchanged; anything technical is replaced (and logged).
pub fn friendly(err: &str) -> String {
    let e = err.to_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|n| e.contains(n));
    let out = if has(&[
        "local model not found",
        "local ai model not downloaded",
        "find_model_dir",
    ]) || (e.contains("not found") && e.contains("instruct"))
    {
        LOCAL_NOT_INSTALLED
    } else if has(&[
        "llm worker",
        "llama.cpp",
        "local ai engine not built",
        "start worker",
        "kairo-llm",
    ]) {
        LOCAL_MISSING
    } else if has(&["sha-256", "sha256", "integrity"]) {
        ENGINE_TAMPERED
    } else if has(&["embeddings:", "multilingual-e5", "model folder not found"]) {
        MEANING_NOT_INSTALLED
    } else if has(&["reranker", "gte-multilingual"]) {
        RANKING_UNAVAILABLE
    } else if has(&["parse worker", "cargo build", "kairo-parse"]) {
        READER_MISSING
    } else if has(&["sandbox:"]) {
        READER_FAILED
    } else if has(&["keyword index:", "vector store:", "tantivy"]) {
        INDEX_FAILED
    } else if has(&[
        "internal error:",
        "panicked",
        "fetch_models",
        "python ",
        "scripts/",
        "cargo ",
        "rust_backtrace",
    ]) {
        INTERNAL
    } else {
        return err.to_string();
    };
    eprintln!("kairo: {out} — detail: {err}");
    out.to_string()
}

/// Why a file couldn't be read, in plain words (stored reasons come from the sandboxed reader
/// and the OS). The raw reason goes to the diagnostics log.
pub fn read_failure(reason: &str) -> String {
    let r = reason.to_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|n| r.contains(n));
    let out = if has(&["online-only", "cloud file"]) {
        "This file is online-only. Download it from your cloud drive, then re-index."
    } else if has(&["size limit", "larger than"]) {
        "This file is larger than Kairo reads. Its name is searchable."
    } else if has(&["timed out"]) {
        "This file took too long to read. It may be very large or damaged. (K-104)"
    } else if has(&["os error 32", "used by another process", "locked"]) {
        "The file is open in another program. Close it, then re-index. (K-105)"
    } else if has(&["os error 5", "access is denied", "permission denied"]) {
        "Kairo isn't allowed to read this file. (K-106)"
    } else if has(&["password", "encrypted"]) {
        "This file is password-protected, so Kairo can't read it."
    } else if has(&["unsupported"]) {
        "Kairo can't read this file type yet. Its name is searchable."
    } else if has(&[
        "crash",
        "worker",
        "protocol",
        "panick",
        "killed",
        "exit code",
    ]) {
        "Kairo's file reader stopped on this file. The file may be damaged. (K-103)"
    } else if has(&[
        "doctype",
        "entity",
        "decompressed",
        "too many entries",
        "xml",
        "zip",
        "archive",
        "invalid",
        "corrupt",
        "malformed",
    ]) {
        "This file looks damaged or unsafe to open, so Kairo didn't read it. (K-107)"
    } else {
        "Kairo couldn't read this file. (K-108)"
    };
    eprintln!("kairo: {out} — detail: {reason}");
    out.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEAKS: &[&str] = &[
        "llama", "e5", "gte", "python", "cargo", "script", "worker", "gguf", ".exe", "onnx", "sha",
    ];

    #[test]
    fn technical_errors_become_plain_messages() {
        for raw in [
            "local model not found; run: python scripts/fetch_models.py --model llama-3.2-3b-instruct",
            "no LLM worker found (build: cargo build -p kairo-llm --features engine --release)",
            "worker built without the llama.cpp engine",
            "local AI model not downloaded",
            "local AI engine not built",
            "embeddings: model folder not found (C:\\x\\multilingual-e5-small); run: python scripts/fetch_models.py",
            "reranker: model folder not found (gte-multilingual-reranker-base)",
            "model file model.onnx failed its SHA-256 check (expected a, got b)",
            "parse worker kairo-parse.exe not found near C:\\x (build with: cargo build --workspace)",
            "sandbox: CreateAppContainerProfile failed",
            "keyword index: io error",
            "internal error: task panicked",
        ] {
            let f = friendly(raw);
            assert_ne!(f, raw, "{raw}");
            let low = f.to_lowercase();
            for leak in LEAKS {
                assert!(!low.contains(leak), "{f:?} leaks {leak:?}");
            }
            assert!(f.contains("(K-"), "{f}");
        }
    }

    #[test]
    fn read_failures_are_plain() {
        for raw in [
            "parser crashed (exit code 0xc0000005); worker restarted",
            "worker protocol error: bad frame",
            "parser timed out after 30s; worker killed",
            "The process cannot access the file because it is being used by another process. (os error 32)",
            "Access is denied. (os error 5)",
            "DOCTYPE not allowed (XXE / entity expansion blocked)",
            "sharedStrings: unexpected end",
        ] {
            let f = read_failure(raw);
            let low = f.to_lowercase();
            for leak in ["worker", "os error", "xxe", "exit code", "sharedstrings"] {
                assert!(!low.contains(leak), "{f:?} leaks {leak:?}");
            }
        }
    }

    #[test]
    fn messages_for_people_pass_through() {
        for m in [
            "Type a question first.",
            "Kairo is busy indexing; try again in a moment",
            crate::allowance::NEEDS_PLUS_ASK,
            crate::allowance::NEEDS_PRO_LOCAL,
        ] {
            assert_eq!(friendly(m), m);
        }
    }

    #[test]
    fn engines_have_friendly_names() {
        assert_eq!(
            engine_name("multilingual-e5-small"),
            "Meaning search engine"
        );
        assert_eq!(
            engine_name("gte-multilingual-reranker-base"),
            "Answer ranking engine"
        );
        assert_eq!(engine_name("llama-3.2-3b-instruct"), "Local answer engine");
        assert_eq!(
            engine_feature("llama-3.2-3b-instruct"),
            crate::plan::LOCAL_AI
        );
    }
}
