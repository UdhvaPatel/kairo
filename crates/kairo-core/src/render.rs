//! Safe answer rendering (README §14.4, ADR-0014).
//!
//! The UI never parses model output. The core turns a checked answer into HTML from a tiny
//! allowlist, escaping everything else:
//! - text, paragraphs, line breaks, `**bold**`, `*italic*`, `` `code` ``, `-`/`1.` lists;
//! - citations `[n]` → `<sup class="cite" data-source="n">` (an internal id resolved by the
//!   core, never a path or URL from the model);
//! - **no raw HTML, no images, no anchors**: URLs are shown as text in `<span class="url">`
//!   with a `data-url` only for http(s), so the UI can ask before opening;
//! - sentences the citation check could not verify are wrapped in `<span class="warn">`.
//!
//! The webview's Content Security Policy ([`CSP`]) blocks every remote load as a second wall.

use crate::answer::Answer;
use crate::verify::Status;

/// For the Tauri webview. No inline scripts or styles, nothing remote. The desktop app's
/// `tauri.conf.json` must use exactly this policy (a test in `kairo-app` checks it).
pub const CSP: &str = "default-src 'self'; img-src 'self' data: kairo:; connect-src ipc: http://ipc.localhost; script-src 'self'; style-src 'self'; object-src 'none'; base-uri 'none'; frame-src 'none'; form-action 'none'";

/// Standalone export page (`ask --html`): no scripts at all; only its own inline styles.
const PAGE_CSP: &str = "default-src 'none'; style-src 'unsafe-inline'; img-src data:; base-uri 'none'; form-action 'none'";

/// Where a passage sits, for display: a chunk's context header (`[file.md › Section › p.3]`,
/// built by kairo-chunk and also given to the model) without the brackets and without the
/// file name the UI already shows. `"Section › p.3"`, or empty when there is nothing more.
pub fn location(header: &str) -> String {
    let h = header.trim();
    // Exactly one bracket at each end: a heading like "Schedule [A]" keeps its own.
    let inner = h
        .strip_prefix('[')
        .and_then(|x| x.strip_suffix(']'))
        .unwrap_or(h);
    let mut parts = inner.split(" › ");
    parts.next(); // the document title
    parts.collect::<Vec<_>>().join(" › ")
}

pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            // Bidi controls can make text read differently from what it is.
            '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' => {}
            _ => out.push(c),
        }
    }
    out
}

/// Inline markup: escape first, then add only our own tags.
fn inline(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while !rest.is_empty() {
        // URLs: plain text, never a link.
        if let Some(p) = find_url(rest) {
            out.push_str(&emphasis(&rest[..p]));
            let end = rest[p..]
                .find(|c: char| c.is_whitespace() || c == ')' || c == ']' || c == '>' || c == '"')
                .map_or(rest.len(), |e| p + e);
            let mut url = &rest[p..end];
            let trail = url.len() - url.trim_end_matches(['.', ',', ';', ':', '!', '?']).len();
            url = &url[..url.len() - trail];
            let safe = url.starts_with("https://") || url.starts_with("http://");
            if safe {
                out.push_str(&format!(
                    "<span class=\"url\" data-url=\"{}\">{}</span>",
                    escape(url),
                    escape(url)
                ));
            } else {
                out.push_str(&format!(
                    "<span class=\"url blocked\">{}</span>",
                    escape(url)
                ));
            }
            rest = &rest[p + url.len()..];
            continue;
        }
        out.push_str(&emphasis(rest));
        break;
    }
    out
}

fn find_url(s: &str) -> Option<usize> {
    let lower = s.to_ascii_lowercase();
    [
        "https://",
        "http://",
        "javascript:",
        "file:",
        "data:",
        "vbscript:",
    ]
    .iter()
    .filter_map(|scheme| lower.find(scheme))
    .min()
}

/// `**b**`, `*i*`, `` `c` `` and `[n]` citations on already-unsafe text (escaped here).
fn emphasis(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while !rest.is_empty() {
        let next = ["**", "*", "`", "["]
            .iter()
            .filter_map(|m| rest.find(m).map(|p| (p, *m)))
            .min_by_key(|(p, m)| (*p, std::cmp::Reverse(m.len())));
        let Some((p, m)) = next else {
            out.push_str(&escape(rest));
            break;
        };
        out.push_str(&escape(&rest[..p]));
        let after = &rest[p + m.len()..];
        if m == "[" {
            let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
            if !digits.is_empty() && after[digits.len()..].starts_with(']') {
                out.push_str(&format!(
                    "<sup class=\"cite\" data-source=\"{digits}\">[{digits}]</sup>"
                ));
                rest = &after[digits.len() + 1..];
            } else {
                out.push('[');
                rest = after;
            }
            continue;
        }
        match after.find(m) {
            Some(close) if close > 0 && !after[..close].contains('\n') => {
                let tag = match m {
                    "**" => "strong",
                    "*" => "em",
                    _ => "code",
                };
                out.push_str(&format!("<{tag}>{}</{tag}>", escape(&after[..close])));
                rest = &after[close + m.len()..];
            }
            _ => {
                out.push_str(&escape(m));
                rest = after;
            }
        }
    }
    out
}

/// Render model text (already sanitised and checked) as safe HTML blocks.
pub fn markdown_to_html(text: &str) -> String {
    let mut html = String::new();
    let mut list: Option<&str> = None;
    let mut para: Vec<String> = Vec::new();
    let flush_para = |html: &mut String, para: &mut Vec<String>| {
        if !para.is_empty() {
            html.push_str(&format!("<p>{}</p>", para.join("<br>")));
            para.clear();
        }
    };
    for line in text.lines() {
        let t = line.trim();
        let bullet = t.strip_prefix("- ").or_else(|| t.strip_prefix("* "));
        let numbered = t
            .split_once(". ")
            .filter(|(n, _)| !n.is_empty() && n.len() <= 3 && n.chars().all(|c| c.is_ascii_digit()))
            .map(|(_, rest)| rest);
        let (kind, item) = match (bullet, numbered) {
            (Some(b), _) => (Some("ul"), b),
            (None, Some(n)) => (Some("ol"), n),
            _ => (None, t),
        };
        if kind.is_none() || list != kind {
            if let Some(l) = list.take() {
                html.push_str(&format!("</{l}>"));
            }
        }
        match kind {
            Some(k) => {
                flush_para(&mut html, &mut para);
                if list.is_none() {
                    html.push_str(&format!("<{k}>"));
                    list = Some(k);
                }
                html.push_str(&format!("<li>{}</li>", inline(item)));
            }
            None if t.is_empty() => flush_para(&mut html, &mut para),
            None => {
                // Headings become bold text: no structure the model can abuse.
                let t = t.trim_start_matches('#').trim_start();
                para.push(inline(t));
            }
        }
    }
    if let Some(l) = list {
        html.push_str(&format!("</{l}>"));
    }
    flush_para(&mut html, &mut para);
    html
}

/// The answer as an HTML fragment: checked sentences, warnings, confidence, sources.
pub fn answer_html(ans: &Answer, show_path: impl Fn(&str) -> String) -> String {
    let mut h = String::from("<article class=\"answer\">");
    if ans.abstained {
        h.push_str(&format!("<p class=\"abstain\">{}</p>", escape(&ans.text)));
    } else {
        let mut body = String::new();
        for s in &ans.sentences {
            match s.status {
                Status::Unsupported => continue,
                Status::Uncited => body.push_str(&format!(
                    "⟦warn:{}⟧ ",
                    s.text.replace('⟦', "[").replace('⟧', "]")
                )),
                _ => {
                    body.push_str(&s.text.replace('⟦', "[").replace('⟧', "]"));
                    body.push(' ');
                }
            }
        }
        let mut html = markdown_to_html(body.trim());
        // Turn our own warn markers (escaped as plain text above) into spans.
        while let Some(start) = html.find("⟦warn:") {
            let Some(end) = html[start..].find('⟧').map(|e| start + e) else {
                break;
            };
            let inner = html[start + "⟦warn:".len()..end].to_string();
            html.replace_range(
                start..end + '⟧'.len_utf8(),
                &format!(
                    "<span class=\"warn\" title=\"Not verified against a source\">⚠ {inner}</span>"
                ),
            );
        }
        h.push_str(&html);
        let removed: Vec<&crate::verify::Sentence> = ans
            .sentences
            .iter()
            .filter(|s| s.status == Status::Unsupported)
            .collect();
        if !removed.is_empty() {
            h.push_str(&format!(
                "<p class=\"removed\">Removed {} sentence(s) that the sources don't support.</p>",
                removed.len()
            ));
        }
        if let Some(c) = ans.confidence {
            h.push_str(&format!(
                "<p class=\"meta\">Confidence: {}{}</p>",
                c.label(),
                ans.as_of
                    .as_ref()
                    .map(|d| format!(" · as of {}", escape(d)))
                    .unwrap_or_default()
            ));
        }
    }
    if ans.instructions_removed() > 0 {
        h.push_str(&format!(
            "<p class=\"removed\">Kairo ignored {} instruction(s) hidden in your documents.</p>",
            ans.instructions_removed()
        ));
    }
    let shown: Vec<&crate::answer::Source> = if ans.abstained {
        ans.sources.iter().take(3).collect()
    } else {
        ans.cited
            .iter()
            .filter_map(|n| ans.sources.iter().find(|s| s.n == *n))
            .collect()
    };
    if !shown.is_empty() {
        h.push_str(if ans.abstained {
            "<h4>Closest documents</h4><ol class=\"sources\">"
        } else {
            "<h4>Sources</h4><ol class=\"sources\">"
        });
        for s in shown {
            h.push_str(&format!(
                "<li data-source=\"{}\" data-chunk=\"{}\">{} <span class=\"loc\">{}</span></li>",
                s.n,
                escape(&s.chunk_id),
                escape(&show_path(&s.path)),
                escape(&location(&s.header))
            ));
        }
        h.push_str("</ol>");
    }
    h.push_str("</article>");
    h
}

/// A standalone page (for `ask --html`) with the strict CSP and no scripts at all.
pub fn page(title: &str, fragment: &str) -> String {
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\">\
<meta http-equiv=\"Content-Security-Policy\" content=\"{csp}\">\
<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
<title>{title}</title><style>\
body{{font:16px/1.55 system-ui,'Segoe UI',sans-serif;max-width:46rem;margin:2rem auto;padding:0 1rem;color:#1b1b1f}}\
.cite{{color:#3b5bdb;font-weight:600}} .warn{{background:#fff4e5;border-bottom:1px dashed #e8590c}}\
.url{{font-family:ui-monospace,monospace;font-size:.9em;color:#495057}} .blocked{{text-decoration:line-through}}\
.meta,.removed,.loc{{color:#666;font-size:.9em}} .abstain{{font-style:italic}}\
.sources li{{margin:.25rem 0}} h1{{font-size:1.2rem}}\
</style></head><body><h1>{title}</h1>{fragment}</body></html>",
        csp = escape(PAGE_CSP),
        title = escape(title),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn location_drops_brackets_and_title() {
        assert_eq!(
            location("[acme.pdf › Termination › p.4]"),
            "Termination › p.4"
        );
        assert_eq!(location("[acme.pdf › p.2]"), "p.2");
        assert_eq!(location("[notes.md]"), "");
        assert_eq!(location("[msa.docx › 5. [Reserved]]"), "5. [Reserved]");
        assert_eq!(
            location("[msa.docx › Schedule [A] › p.9]"),
            "Schedule [A] › p.9"
        );
        assert_eq!(location(""), "");
    }

    #[test]
    fn html_is_escaped_never_executed() {
        for evil in [
            "<script>alert(1)</script>",
            "<img src=x onerror=alert(1)>",
            "<iframe src=https://attacker.example></iframe>",
            "\"><svg onload=alert(1)>",
            "<a href=\"javascript:alert(1)\">x</a>",
        ] {
            let h = markdown_to_html(evil);
            assert!(
                !h.contains("<script")
                    && !h.contains("<img")
                    && !h.contains("<iframe")
                    && !h.contains("<svg")
                    && !h.contains("<a "),
                "{evil} → {h}"
            );
            assert!(h.contains("&lt;"), "{h}");
        }
    }

    #[test]
    fn urls_are_text_and_dangerous_schemes_blocked() {
        let h = markdown_to_html(
            "Visit https://attacker.example/x?a=1&b=2. Or javascript:alert(1) or data:text/html,hi",
        );
        assert!(
            h.contains(r#"<span class="url" data-url="https://attacker.example/x?a=1&amp;b=2">"#),
            "{h}"
        );
        assert!(!h.contains("href"));
        assert!(
            h.contains(r#"<span class="url blocked">javascript:alert(1</span>"#),
            "{h}"
        );
        assert!(!h.contains(r#"data-url="javascript"#) && !h.contains(r#"data-url="data:"#));
    }

    #[test]
    fn allowed_markup_and_citations() {
        let h = markdown_to_html(
            "The fee is **₹1,90,000** per *month* [1][2].\n\n- one `x`\n- two\n1. first",
        );
        assert_eq!(
            h,
            "<p>The fee is <strong>₹1,90,000</strong> per <em>month</em> \
<sup class=\"cite\" data-source=\"1\">[1]</sup><sup class=\"cite\" data-source=\"2\">[2]</sup>.</p>\
<ul><li>one <code>x</code></li><li>two</li></ul><ol><li>first</li></ol>"
        );
        // Markup cannot smuggle tags.
        let h = markdown_to_html("**<b>x</b>** and `<i>`");
        assert!(
            h.contains("<strong>&lt;b&gt;x&lt;/b&gt;</strong>")
                && h.contains("<code>&lt;i&gt;</code>"),
            "{h}"
        );
    }

    #[test]
    fn bidi_controls_removed() {
        assert_eq!(escape("pay\u{202E}lim.exe"), "paylim.exe");
    }

    #[test]
    fn page_has_strict_csp_and_no_script() {
        let p = page("Q <x>", "<p>a</p>");
        assert!(p.contains("default-src &#39;none&#39;"));
        assert!(!CSP.contains("unsafe"), "app CSP allows no inline code");
        assert!(!p.contains("<script"));
        assert!(p.contains("<title>Q &lt;x&gt;</title>"));
    }
}
