//! Kairo core as a library: the CLI (`main.rs`) and the desktop app (`apps/desktop`) both
//! embed it. Indexing, search, answers, verification and safe rendering live here; the
//! callers only present results.

#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

pub mod allowance;
pub mod answer;
pub mod app;
pub mod friendly;
pub mod license;
pub mod models;
pub mod net;
pub mod pipeline;
pub mod plan;
pub mod render;
pub mod scrub;
pub mod search;
pub mod system;
pub mod telemetry;
pub mod update;
pub mod verify;
pub mod view;

pub use app::{App, default_data_dir};
