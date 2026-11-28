//! Multilingual word tokenizer.
//!
//! Tantivy's `SimpleTokenizer` splits on any non-alphanumeric char. Indic vowel signs and
//! viramas (e.g. ा ि ् in Hindi, ા િ in Gujarati) are combining marks, not alphanumeric, so
//! "बैठक" would be cut into fragments. This tokenizer treats the whole Indic Unicode range
//! as word characters.

use tantivy::tokenizer::{Token, TokenStream, Tokenizer};

fn is_word(c: char) -> bool {
    c.is_alphanumeric()
        || ('\u{0900}'..='\u{0DFF}').contains(&c)
        || c == '\u{200C}'
        || c == '\u{200D}'
}

#[derive(Clone, Default)]
pub struct KairoTokenizer {
    token: Token,
}

pub struct KairoTokenStream<'a> {
    text: &'a str,
    chars: std::str::CharIndices<'a>,
    token: &'a mut Token,
}

impl Tokenizer for KairoTokenizer {
    type TokenStream<'a> = KairoTokenStream<'a>;

    fn token_stream<'a>(&'a mut self, text: &'a str) -> KairoTokenStream<'a> {
        self.token.reset();
        KairoTokenStream {
            text,
            chars: text.char_indices(),
            token: &mut self.token,
        }
    }
}

impl KairoTokenStream<'_> {
    fn token_end(&mut self) -> usize {
        self.chars
            .find(|(_, c)| !is_word(*c))
            .map(|(o, _)| o)
            .unwrap_or(self.text.len())
    }
}

impl TokenStream for KairoTokenStream<'_> {
    fn advance(&mut self) -> bool {
        self.token.text.clear();
        self.token.position = self.token.position.wrapping_add(1);
        while let Some((start, c)) = self.chars.next() {
            if is_word(c) {
                let end = self.token_end();
                self.token.offset_from = start;
                self.token.offset_to = end;
                self.token.text.push_str(&self.text[start..end]);
                return true;
            }
        }
        false
    }

    fn token(&self) -> &Token {
        self.token
    }

    fn token_mut(&mut self) -> &mut Token {
        self.token
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(s: &str) -> Vec<String> {
        let mut t = KairoTokenizer::default();
        let mut st = t.token_stream(s);
        let mut out = Vec::new();
        while st.advance() {
            out.push(st.token().text.clone());
        }
        out
    }

    #[test]
    fn keeps_indic_words_whole() {
        assert_eq!(
            tokens("बैठक नोट्स: Sharma Traders"),
            vec!["बैठक", "नोट्स", "Sharma", "Traders"]
        );
        assert_eq!(tokens("વાર્ષિક સભા"), vec!["વાર્ષિક", "સભા"]);
        assert_eq!(
            tokens("INV-2024-0012, ₹1,25,000"),
            vec!["INV", "2024", "0012", "1", "25", "000"]
        );
    }
}
