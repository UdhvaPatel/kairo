//! Tier-1 citation check (README §12): every sentence of an answer is checked against the
//! sources it cites, deterministically and in microseconds.
//!
//! - **Numbers** in a sentence must appear in its cited sources (digits normalised:
//!   "₹1,90,000" = "190000", Devanagari/Gujarati digits = ASCII, "two" in a source = "2").
//! - **Names** (capitalised Latin words not at the start of a sentence) must appear too.
//! - A sentence whose numbers/names are all in a *different* provided source has its
//!   citation **corrected**; one whose numbers/names are in no source is **unsupported** and
//!   removed; a factual sentence with no citation is flagged.
//!
//! SP-10 found small local NLI models reject most true claims (45–42% kept), so they are not
//! used to delete sentences (ADR-0014).

use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Numbers/names found in the cited source(s).
    Supported,
    /// Supported by another provided source; the citation was corrected.
    Corrected,
    /// Cited, but contains nothing checkable (e.g. cross-language wording): kept.
    Unchecked,
    /// Factual content without a citation: kept with a warning.
    Uncited,
    /// A number or name appears in no source: removed.
    Unsupported,
    /// Connective text with nothing to check ("Here is what I found:").
    Neutral,
}

#[derive(Debug, Clone)]
pub struct Sentence {
    pub text: String,
    pub cites: Vec<usize>,
    pub status: Status,
    /// Numbers/names that were not found (for Unsupported / Uncited explanations).
    pub missing: Vec<String>,
}

const NUMBER_WORDS: &[(&str, &str)] = &[
    ("one", "1"),
    ("two", "2"),
    ("three", "3"),
    ("four", "4"),
    ("five", "5"),
    ("six", "6"),
    ("seven", "7"),
    ("eight", "8"),
    ("nine", "9"),
    ("ten", "10"),
    ("eleven", "11"),
    ("twelve", "12"),
    ("fifteen", "15"),
    ("twenty", "20"),
    ("thirty", "30"),
    ("sixty", "60"),
    ("ninety", "90"),
    ("hundred", "100"),
];

/// Abbreviations whose trailing '.' does not end a sentence.
const ABBREVIATIONS: &[&str] = &[
    "Rs", "No", "e.g", "eg", "i.e", "ie", "Dr", "Mr", "Mrs", "Ms", "Ltd", "Pvt", "Inc", "Co", "vs",
    "approx",
];

/// Words that start with a capital letter but are not names.
const NOT_NAMES: &[&str] = &[
    "I",
    "The",
    "This",
    "That",
    "These",
    "Those",
    "There",
    "It",
    "Its",
    "According",
    "Source",
    "Sources",
    "Based",
    "As",
    "In",
    "On",
    "For",
    "From",
    "To",
    "And",
    "But",
    "Or",
    "If",
    "Yes",
    "No",
    "Also",
    "However",
    "Note",
    "Please",
    "Here",
    "My",
    "Your",
    "Our",
    "A",
    "An",
    "Of",
    "With",
    "By",
    "At",
    "Kairo",
    "GST",
    "FY",
    "PDF",
    "Rs",
    "INR",
    "USD",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
    "Jan",
    "Feb",
    "Mar",
    "Apr",
    "Jun",
    "Jul",
    "Aug",
    "Sep",
    "Sept",
    "Oct",
    "Nov",
    "Dec",
];

/// Map Indic digits to ASCII so "४५" matches "45".
fn ascii_digits(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '\u{0966}'..='\u{096F}' => char::from(b'0' + (c as u32 - 0x0966) as u8),
            '\u{0AE6}'..='\u{0AEF}' => char::from(b'0' + (c as u32 - 0x0AE6) as u8),
            _ => c,
        })
        .collect()
}

/// Numbers as digit strings, ignoring formatting: separators inside a number (',', '.', '/',
/// '-', ':') are removed and a trailing ".00" is dropped, so "₹1,90,000.00" → "190000" and
/// "31/12/2025" → "31122025". (Decimals merge: "2.5" → "25"; same rule on both sides.)
pub fn numbers(text: &str) -> Vec<String> {
    let t = ascii_digits(text);
    let b = t.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_digit() {
            let start = i;
            while i < b.len()
                && (b[i].is_ascii_digit()
                    || (matches!(b[i], b',' | b'.' | b'/' | b'-' | b':')
                        && i + 1 < b.len()
                        && b[i + 1].is_ascii_digit()))
            {
                i += 1;
            }
            let mut raw = &t[start..i];
            if let Some(stripped) = raw.strip_suffix(".00").or_else(|| raw.strip_suffix(".0")) {
                raw = stripped;
            }
            let digits: String = raw.chars().filter(char::is_ascii_digit).collect();
            out.push(digits);
        } else {
            i += 1;
        }
    }
    out
}

fn source_numbers(text: &str) -> HashSet<String> {
    let mut set: HashSet<String> = numbers(text).into_iter().collect();
    let lower = text.to_lowercase();
    for w in lower.split(|c: char| !c.is_alphabetic()) {
        if let Some((_, d)) = NUMBER_WORDS.iter().find(|(word, _)| *word == w) {
            set.insert((*d).to_string());
        }
    }
    set
}

/// Capitalised Latin words that are not the first word of the sentence.
pub fn names(sentence: &str) -> Vec<String> {
    sentence
        .split(|c: char| !(c.is_alphanumeric() || c == '\'' || c == '&'))
        .filter(|w| !w.is_empty())
        .skip(1)
        .filter(|w| {
            let mut ch = w.chars();
            ch.next().is_some_and(|c| c.is_ascii_uppercase())
                && w.len() > 2
                && w.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '\'' || c == '&')
                && !w.chars().all(|c| c.is_ascii_digit())
                && !NOT_NAMES.contains(w)
        })
        .map(str::to_string)
        .collect()
}

/// Split into sentences, keeping citation markers with the sentence they follow
/// ("… 45 days. [1] Next" → "… 45 days. [1]", "Next").
pub fn split_sentences(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        cur.push(c);
        let end_mark = matches!(c, '.' | '!' | '?' | '।' | '\n');
        let next_is_space = chars.get(i + 1).is_none_or(|n| n.is_whitespace());
        let prev_digit = i > 0 && chars[i - 1].is_ascii_digit();
        let next_digit = chars.get(i + 1).is_some_and(char::is_ascii_digit);
        let abbrev = c == '.' && {
            let mut word: Vec<char> = cur
                .trim_end_matches('.')
                .chars()
                .rev()
                .take_while(|ch| ch.is_alphabetic())
                .collect();
            word.reverse();
            let word: String = word.into_iter().collect();
            ABBREVIATIONS.contains(&word.as_str())
        };
        if end_mark && next_is_space && !(prev_digit && next_digit) && !abbrev {
            // Pull following citation markers into this sentence.
            let mut j = i + 1;
            loop {
                while j < chars.len() && chars[j] == ' ' {
                    j += 1;
                }
                if j < chars.len() && chars[j] == '[' {
                    let close = chars[j..].iter().position(|&x| x == ']').map(|p| j + p);
                    if let Some(k) = close
                        && k > j + 1
                        && chars[j + 1..k].iter().all(char::is_ascii_digit)
                    {
                        cur.push(' ');
                        cur.extend(&chars[j..=k]);
                        j = k + 1;
                        continue;
                    }
                }
                break;
            }
            let s = cur.trim().to_string();
            if !s.is_empty() {
                out.push(s);
            }
            cur.clear();
            i = j;
            continue;
        }
        i += 1;
    }
    let s = cur.trim().to_string();
    if !s.is_empty() {
        out.push(s);
    }
    out
}

fn cites_of(sentence: &str) -> Vec<usize> {
    let mut v = Vec::new();
    let mut rest = sentence;
    while let Some(o) = rest.find('[') {
        let after = &rest[o + 1..];
        let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
        if !digits.is_empty() && after[digits.len()..].starts_with(']') {
            if let Ok(n) = digits.parse::<usize>()
                && !v.contains(&n)
            {
                v.push(n);
            }
            rest = &after[digits.len() + 1..];
        } else {
            rest = after;
        }
    }
    v
}

fn strip_cites(sentence: &str) -> String {
    let mut out = String::new();
    let mut rest = sentence;
    while let Some(o) = rest.find('[') {
        out.push_str(&rest[..o]);
        let after = &rest[o + 1..];
        let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
        if !digits.is_empty() && after[digits.len()..].starts_with(']') {
            rest = &after[digits.len() + 1..];
        } else {
            out.push('[');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

/// Check every sentence of `answer` against `sources` (index 0 = source [1]).
pub fn check(answer: &str, sources: &[&str]) -> Vec<Sentence> {
    let src_nums: Vec<HashSet<String>> = sources.iter().map(|s| source_numbers(s)).collect();
    let src_lower: Vec<String> = sources.iter().map(|s| s.to_lowercase()).collect();
    let supports = |i: usize, nums: &[String], nms: &[String]| -> bool {
        nums.iter().all(|n| src_nums[i].contains(n))
            && nms.iter().all(|w| src_lower[i].contains(&w.to_lowercase()))
    };
    split_sentences(answer)
        .into_iter()
        .map(|text| {
            let mut cites: Vec<usize> = cites_of(&text)
                .into_iter()
                .filter(|n| (1..=sources.len()).contains(n))
                .collect();
            let body = strip_cites(&text);
            let nums: Vec<String> = numbers(&body)
                .into_iter()
                .filter(|n| !n.is_empty())
                .collect();
            let nms = names(&body);
            let words = body.split_whitespace().count();
            if nums.is_empty() && nms.is_empty() {
                let status = if !cites.is_empty() {
                    Status::Unchecked
                } else if words <= 6 || crate::answer::is_abstention(&body) {
                    Status::Neutral
                } else {
                    Status::Uncited
                };
                return Sentence {
                    text,
                    cites,
                    status,
                    missing: vec![],
                };
            }
            let cited_ok = !cites.is_empty() && {
                // All numbers/names covered by the union of cited sources.
                let union_nums: HashSet<&String> =
                    cites.iter().flat_map(|n| src_nums[n - 1].iter()).collect();
                let union_text: String = cites
                    .iter()
                    .map(|n| src_lower[n - 1].as_str())
                    .collect::<Vec<_>>()
                    .join(" ");
                nums.iter().all(|n| union_nums.contains(n))
                    && nms.iter().all(|w| union_text.contains(&w.to_lowercase()))
            };
            if cited_ok {
                return Sentence {
                    text,
                    cites,
                    status: Status::Supported,
                    missing: vec![],
                };
            }
            // Supported by another source? Correct the citation.
            if let Some(i) = (0..sources.len()).find(|&i| supports(i, &nums, &nms)) {
                let n = i + 1;
                let fixed = format!("{} [{n}]", strip_cites(&text).trim_end());
                cites = vec![n];
                let status = if cites_of(&text).is_empty() {
                    Status::Supported
                } else {
                    Status::Corrected
                };
                return Sentence {
                    text: fixed,
                    cites,
                    status,
                    missing: vec![],
                };
            }
            let all_nums: HashSet<&String> = src_nums.iter().flatten().collect();
            let all_text = src_lower.join(" ");
            let missing: Vec<String> = nums
                .iter()
                .filter(|n| !all_nums.contains(n))
                .cloned()
                .chain(
                    nms.iter()
                        .filter(|w| !all_text.contains(&w.to_lowercase()))
                        .cloned(),
                )
                .collect();
            let status = if missing.is_empty() {
                // Every item exists somewhere, but no single source has them all together.
                if cites.is_empty() {
                    Status::Uncited
                } else {
                    Status::Unchecked
                }
            } else {
                Status::Unsupported
            };
            Sentence {
                text,
                cites,
                status,
                missing,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const S1: &str = "Master Services Agreement with Sharma Traders. Monthly fee: ₹1,90,000 plus GST. Notice period: 30 days. Signed 23/05/2025 by Kavita Desai.";
    const S2: &str = "Invoice INV-2024-0001 from Acme Logistics, amount ₹3,09,500, approved by Arjun Kapoor. Two copies.";

    fn statuses(answer: &str) -> Vec<Status> {
        check(answer, &[S1, S2]).iter().map(|s| s.status).collect()
    }

    #[test]
    fn numbers_normalise() {
        assert_eq!(
            numbers("₹1,90,000 and 31/12/2025, ४५ days, 2.5% and 3,09,500.00"),
            vec!["190000", "31122025", "45", "25", "309500"]
        );
    }

    #[test]
    fn supported_corrected_unsupported() {
        assert_eq!(
            statuses("The monthly fee is ₹1,90,000 plus GST [1]."),
            vec![Status::Supported]
        );
        // Right fact, wrong citation → corrected to [2].
        let s = check("The invoice amount is ₹3,09,500 [1].", &[S1, S2]);
        assert_eq!(s[0].status, Status::Corrected);
        assert!(s[0].text.ends_with("[2]"), "{}", s[0].text);
        // Changed number → unsupported, with the culprit reported.
        let s = check("The notice period is 45 days [1].", &[S1, S2]);
        assert_eq!(s[0].status, Status::Unsupported);
        assert_eq!(s[0].missing, vec!["45"]);
        // Invented name.
        assert_eq!(
            statuses("It was signed by Rohan Verma [1]."),
            vec![Status::Unsupported]
        );
        // Number word in source ("Two copies") supports "2".
        assert_eq!(statuses("There are 2 copies [2]."), vec![Status::Supported]);
    }

    #[test]
    fn uncited_neutral_and_cross_language() {
        assert_eq!(statuses("Here is what I found:"), vec![Status::Neutral]);
        assert_eq!(
            statuses("The agreement covers logistics services for the whole region and more."),
            vec![Status::Uncited]
        );
        // Hindi sentence citing [1], number checked, no Latin names: supported.
        assert_eq!(
            statuses("नोटिस अवधि 30 दिन है [1]।"),
            vec![Status::Supported]
        );
        assert_eq!(statuses("दफ्तर बंद रहेगा [1]।"), vec![Status::Unchecked]);
    }

    #[test]
    fn sentence_split_keeps_citations_and_numbers() {
        let s = split_sentences("Fee is ₹1,90,000.00 per month. [1] Rs. 500 is extra [2]. Done");
        assert_eq!(
            s,
            vec![
                "Fee is ₹1,90,000.00 per month. [1]",
                "Rs. 500 is extra [2].",
                "Done"
            ]
        );
        assert_eq!(split_sentences("एक। दो।"), vec!["एक।", "दो।"]);
    }

    #[test]
    fn names_skip_first_word_and_common_words() {
        assert_eq!(
            names("The fee for Sharma Traders in March is fixed"),
            vec!["Sharma", "Traders"]
        );
        assert!(names("According to the source, it is 30 days").is_empty());
    }
}
