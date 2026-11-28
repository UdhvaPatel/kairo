//! Secret and personal-data detection (README §9.1 step 6, backlog X4).
//!
//! Rules live in `config/secret_rules.yaml` and are embedded at compile time.
//! - `Secret` findings are never sent to cloud models or MCP clients, and are masked in answers.
//! - `Personal` findings are masked before cloud calls when redaction is enabled.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

use regex::Regex;
use yaml_rust2::YamlLoader;

const BUILTIN_RULES: &str = include_str!("../../../config/secret_rules.yaml");

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Sensitivity {
    Normal,
    Personal,
    Secret,
}

impl Sensitivity {
    fn parse(s: &str) -> Option<Self> {
        match s {
            "normal" => Some(Self::Normal),
            "personal" => Some(Self::Personal),
            "secret" => Some(Self::Secret),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Validator {
    Luhn,
    Verhoeff,
}

#[derive(Debug)]
struct Rule {
    id: String,
    sensitivity: Sensitivity,
    re: Regex,
    validate: Option<Validator>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub rule_id: String,
    pub sensitivity: Sensitivity,
    /// Byte range in the scanned text.
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid YAML: {0}")]
    Yaml(String),
    #[error("rule {id}: {msg}")]
    Rule { id: String, msg: String },
}

#[derive(Debug)]
pub struct Scanner {
    rules: Vec<Rule>,
}

impl Scanner {
    /// Scanner with the rules shipped in `config/secret_rules.yaml`.
    pub fn builtin() -> Result<Self, Error> {
        Self::from_yaml(BUILTIN_RULES)
    }

    pub fn from_yaml(src: &str) -> Result<Self, Error> {
        let docs = YamlLoader::load_from_str(src).map_err(|e| Error::Yaml(e.to_string()))?;
        let doc = docs
            .first()
            .ok_or_else(|| Error::Yaml("empty document".into()))?;
        let mut rules = Vec::new();
        for r in doc["rules"]
            .as_vec()
            .ok_or_else(|| Error::Yaml("missing `rules` list".into()))?
        {
            let id = r["id"].as_str().unwrap_or("?").to_string();
            let err = |msg: &str| Error::Rule {
                id: id.clone(),
                msg: msg.into(),
            };
            let sensitivity = Sensitivity::parse(
                r["sensitivity"]
                    .as_str()
                    .ok_or_else(|| err("missing sensitivity"))?,
            )
            .ok_or_else(|| err("unknown sensitivity"))?;
            let pattern = r["pattern"]
                .as_str()
                .ok_or_else(|| err("missing pattern"))?;
            let re = Regex::new(pattern).map_err(|e| err(&e.to_string()))?;
            let validate = match r["validate"].as_str() {
                None => None,
                Some("luhn") => Some(Validator::Luhn),
                Some("verhoeff") => Some(Validator::Verhoeff),
                Some(_) => return Err(err("unknown validator")),
            };
            rules.push(Rule {
                id,
                sensitivity,
                re,
                validate,
            });
        }
        Ok(Self { rules })
    }

    /// The `must_detect` fixtures from a rules file (used by tests and CI).
    pub fn fixtures(src: &str) -> Vec<String> {
        YamlLoader::load_from_str(src)
            .ok()
            .and_then(|d| d.first().and_then(|d| d["must_detect"].as_vec().cloned()))
            .unwrap_or_default()
            .iter()
            .filter_map(|v| v.as_str().map(String::from))
            .collect()
    }

    pub fn builtin_fixtures() -> Vec<String> {
        Self::fixtures(BUILTIN_RULES)
    }

    /// All findings, sorted by position. Matches failing their checksum are dropped.
    pub fn scan(&self, text: &str) -> Vec<Finding> {
        let mut out = Vec::new();
        for rule in &self.rules {
            for m in rule.re.find_iter(text) {
                let ok = match rule.validate {
                    None => true,
                    Some(Validator::Luhn) => luhn_valid(m.as_str()),
                    Some(Validator::Verhoeff) => verhoeff_valid(m.as_str()),
                };
                if ok {
                    out.push(Finding {
                        rule_id: rule.id.clone(),
                        sensitivity: rule.sensitivity,
                        start: m.start(),
                        end: m.end(),
                    });
                }
            }
        }
        out.sort_by_key(|f| (f.start, std::cmp::Reverse(f.end)));
        out
    }

    /// Highest sensitivity present in `text`.
    pub fn max_sensitivity(&self, text: &str) -> Sensitivity {
        self.scan(text)
            .iter()
            .map(|f| f.sensitivity)
            .max()
            .unwrap_or(Sensitivity::Normal)
    }
}

/// Replace every finding at or above `min` with `[SECRET:rule-id]` / `[PERSONAL:rule-id]`.
pub fn mask(text: &str, findings: &[Finding], min: Sensitivity) -> String {
    let mut out = String::with_capacity(text.len());
    let mut pos = 0;
    for f in findings
        .iter()
        .filter(|f| f.sensitivity >= min && f.sensitivity > Sensitivity::Normal)
    {
        if f.start < pos {
            continue; // overlaps a range already masked
        }
        out.push_str(&text[pos..f.start]);
        let label = if f.sensitivity == Sensitivity::Secret {
            "SECRET"
        } else {
            "PERSONAL"
        };
        out.push_str(&format!("[{label}:{}]", f.rule_id));
        pos = f.end;
    }
    out.push_str(&text[pos..]);
    out
}

fn digits(s: &str) -> Vec<u32> {
    s.chars().filter_map(|c| c.to_digit(10)).collect()
}

pub fn luhn_valid(s: &str) -> bool {
    let d = digits(s);
    if d.len() < 12 {
        return false;
    }
    let sum: u32 = d
        .iter()
        .rev()
        .enumerate()
        .map(|(i, &x)| {
            if i % 2 == 1 {
                let y = x * 2;
                if y > 9 { y - 9 } else { y }
            } else {
                x
            }
        })
        .sum();
    sum % 10 == 0
}

const VERHOEFF_D: [[u8; 10]; 10] = [
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9],
    [1, 2, 3, 4, 0, 6, 7, 8, 9, 5],
    [2, 3, 4, 0, 1, 7, 8, 9, 5, 6],
    [3, 4, 0, 1, 2, 8, 9, 5, 6, 7],
    [4, 0, 1, 2, 3, 9, 5, 6, 7, 8],
    [5, 9, 8, 7, 6, 0, 4, 3, 2, 1],
    [6, 5, 9, 8, 7, 1, 0, 4, 3, 2],
    [7, 6, 5, 9, 8, 2, 1, 0, 4, 3],
    [8, 7, 6, 5, 9, 3, 2, 1, 0, 4],
    [9, 8, 7, 6, 5, 4, 3, 2, 1, 0],
];
const VERHOEFF_P: [[u8; 10]; 8] = [
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9],
    [1, 5, 7, 6, 2, 8, 3, 0, 9, 4],
    [5, 8, 0, 3, 7, 9, 6, 1, 4, 2],
    [8, 9, 1, 6, 0, 4, 3, 5, 2, 7],
    [9, 4, 5, 3, 1, 2, 6, 8, 7, 0],
    [4, 2, 8, 6, 5, 7, 3, 9, 0, 1],
    [2, 7, 9, 3, 8, 0, 6, 4, 1, 5],
    [7, 0, 4, 6, 9, 1, 3, 2, 5, 8],
];
const VERHOEFF_INV: [u8; 10] = [0, 4, 3, 2, 1, 5, 6, 7, 8, 9];

/// Verhoeff checksum (used by Aadhaar numbers).
pub fn verhoeff_valid(s: &str) -> bool {
    let d = digits(s);
    if d.is_empty() {
        return false;
    }
    let mut c = 0u8;
    for (i, &x) in d.iter().rev().enumerate() {
        c = VERHOEFF_D[c as usize][VERHOEFF_P[i % 8][x as usize] as usize];
    }
    c == 0
}

/// Check digit that makes `payload` Verhoeff-valid (test helper).
pub fn verhoeff_check_digit(payload: &str) -> u32 {
    let d = digits(payload);
    let mut c = 0u8;
    for (i, &x) in d.iter().rev().enumerate() {
        c = VERHOEFF_D[c as usize][VERHOEFF_P[(i + 1) % 8][x as usize] as usize];
    }
    VERHOEFF_INV[c as usize] as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_rules_compile() {
        let s = Scanner::builtin().unwrap();
        assert!(
            s.rules.len() >= 15,
            "expected the full rule set, got {}",
            s.rules.len()
        );
    }

    #[test]
    fn every_must_detect_fixture_is_flagged_secret() {
        let s = Scanner::builtin().unwrap();
        let fixtures = Scanner::builtin_fixtures();
        assert!(!fixtures.is_empty());
        for f in fixtures {
            assert_eq!(
                s.max_sensitivity(&f),
                Sensitivity::Secret,
                "not flagged as secret: {f}"
            );
        }
    }

    #[test]
    fn ordinary_business_text_is_not_secret() {
        let s = Scanner::builtin().unwrap();
        let text = "Invoice INV-2024-0012 from Sharma Traders, Mumbai. Amount ₹1,25,000. Approved by Kavita Desai on 15/06/2024.";
        assert!(
            s.max_sensitivity(text) < Sensitivity::Secret,
            "{:?}",
            s.scan(text)
        );
    }

    #[test]
    fn luhn_rejects_random_card_like_numbers() {
        assert!(luhn_valid("4111 1111 1111 1111"));
        assert!(!luhn_valid("4111 1111 1111 1112"));
        let s = Scanner::builtin().unwrap();
        assert!(
            s.scan("ref 1234 5678 9012 3456")
                .iter()
                .all(|f| f.rule_id != "payment-card-number")
        );
    }

    #[test]
    fn aadhaar_needs_valid_verhoeff_checksum() {
        let payload = "23456789012";
        let valid = format!("{}{}", payload, verhoeff_check_digit(payload));
        assert!(verhoeff_valid(&valid));
        let s = Scanner::builtin().unwrap();
        let spaced = format!("{} {} {}", &valid[0..4], &valid[4..8], &valid[8..12]);
        assert!(
            s.scan(&spaced)
                .iter()
                .any(|f| f.rule_id == "aadhaar-number")
        );
        let bad_last = (valid.as_bytes()[11] - b'0' + 1) % 10;
        let invalid = format!("{}{}", &valid[..11], bad_last);
        assert!(
            s.scan(&invalid)
                .iter()
                .all(|f| f.rule_id != "aadhaar-number")
        );
    }

    #[test]
    fn mask_hides_secrets_but_keeps_text() {
        let s = Scanner::builtin().unwrap();
        let text = "Restart after setting NVIDIA_API_KEY=nvapi-FAKE0TEST0KEY0DO0NOT0USE0000000000 on the server.";
        let masked = mask(text, &s.scan(text), Sensitivity::Secret);
        assert!(!masked.contains("nvapi-FAKE"), "{masked}");
        assert!(masked.starts_with("Restart after setting"));
        assert!(masked.contains("[SECRET:"));
    }

    #[test]
    fn personal_data_masked_only_when_requested() {
        let s = Scanner::builtin().unwrap();
        let text = "Contact ramesh.shah@example.com or +91 9876543210.";
        let f = s.scan(text);
        assert_eq!(mask(text, &f, Sensitivity::Secret), text);
        let m = mask(text, &f, Sensitivity::Personal);
        assert!(
            !m.contains("ramesh.shah@example.com") && !m.contains("9876543210"),
            "{m}"
        );
    }
}
