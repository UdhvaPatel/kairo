//! End-to-end: the real worker in its AppContainer, loading the real model.
//! (No-network / no-file guarantees of the shared sandbox are tested in kairo-parse tests/sandbox.rs.)
//! Skipped unless the engine worker was built (`--features engine`) and the model fetched.
#![cfg(windows)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use kairo_llm::protocol::ChatMessage;
use kairo_llm::{LocalLlm, ModelInfo, auto_config, worker_memory_limit};
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn sandboxed_worker_loads_model_and_answers() {
    let worker = root().join("target/release/kairo-llm-worker.exe");
    let model_dir = root().join("models/llama-3.2-3b-instruct");
    let model = model_dir.join("Llama-3.2-3B-Instruct-Q4_K_M.gguf");
    if !worker.is_file() || !model.is_file() {
        eprintln!("SKIP: build with --features engine --release and fetch the model");
        return;
    }
    let info = ModelInfo {
        file_bytes: model.metadata().unwrap().len(),
        layers: 28,
    };
    let mut llm = LocalLlm::start(&worker, &model_dir, worker_memory_limit(info)).unwrap();
    let (engine, devices) = llm.devices().unwrap();
    if !engine {
        eprintln!("SKIP: worker built without engine");
        return;
    }
    let p = auto_config(&model.to_string_lossy(), info, &devices, 2048, 4);
    llm.load(&p).unwrap();
    let mut streamed = String::new();
    let g = llm
        .generate(
            &[
                ChatMessage::new("system", "Answer with one word."),
                ChatMessage::new("user", "What colour is the sky on a clear day?"),
            ],
            8,
            0.0,
            &mut |t| streamed.push_str(t),
        )
        .unwrap();
    assert_eq!(g.text, streamed);
    assert!(g.text.to_lowercase().contains("blue"), "{:?}", g.text);
    assert!(
        llm.peak_memory() > 1 << 30,
        "model is mapped inside the job"
    );
}
