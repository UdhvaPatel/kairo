//! Kairo document parsing (README §9.1, ADR-0006).
//!
//! - [`formats`]: pure parsers (bytes in, text out) for DOCX, PPTX, XLSX and plain text.
//!   PDF uses PDFium inside the worker. No parser touches the file system or network.
//! - The worker binary (`kairo-parse-worker`) runs these in an **AppContainer + Job Object**
//!   sandbox; [`broker::Broker`] (Windows) starts, feeds, times out and recycles workers.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

pub mod formats;
pub mod protocol;

#[cfg(windows)]
pub mod broker;

use serde::{Deserialize, Serialize};

/// Supported document kinds. The numeric value is the wire tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum Kind {
    Pdf = 1,
    Docx = 2,
    Pptx = 3,
    Xlsx = 4,
    Text = 5,
}

impl Kind {
    pub fn from_extension(ext: &str) -> Option<Self> {
        match ext.to_ascii_lowercase().as_str() {
            "pdf" => Some(Kind::Pdf),
            "docx" => Some(Kind::Docx),
            "pptx" => Some(Kind::Pptx),
            "xlsx" => Some(Kind::Xlsx),
            // Common source and config files use the same bounded plain-text parser.
            "txt" | "md" | "markdown" | "csv" | "tsv" | "log" | "json" | "xml" | "html" | "htm"
            | "eml" | "js" | "mjs" | "cjs" | "jsx" | "ts" | "mts" | "cts" | "tsx" | "css"
            | "scss" | "sass" | "less" | "py" | "pyi" | "rs" | "go" | "java" | "kt" | "kts"
            | "swift" | "rb" | "php" | "c" | "h" | "cc" | "hh" | "cpp" | "hpp" | "cs" | "fs"
            | "fsx" | "vb" | "sh" | "bash" | "zsh" | "ps1" | "psm1" | "bat" | "cmd" | "sql"
            | "toml" | "yaml" | "yml" | "ini" | "cfg" | "conf" | "vue" | "svelte" | "astro"
            | "graphql" | "gql" | "dockerfile" => Some(Kind::Text),
            _ => None,
        }
    }

    pub fn from_tag(t: u8) -> Option<Self> {
        [Kind::Pdf, Kind::Docx, Kind::Pptx, Kind::Xlsx, Kind::Text]
            .into_iter()
            .find(|k| *k as u8 == t)
    }
}

/// A structural piece of a document: a page, slide, sheet or heading section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Section {
    /// Page (PDF) or slide (PPTX) number, 1-based.
    pub page: Option<u32>,
    /// Heading or sheet name, if any.
    pub heading: Option<String>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedDoc {
    pub kind: Kind,
    pub sections: Vec<Section>,
    /// Non-fatal issues (e.g. truncated because too long).
    pub warnings: Vec<String>,
}

impl ParsedDoc {
    pub fn text_len(&self) -> usize {
        self.sections.iter().map(|s| s.text.len()).sum()
    }

    pub fn full_text(&self) -> String {
        self.sections
            .iter()
            .map(|s| s.text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }
}
