//! First byte picks the mode: raw archive bytes, or fuzz input used as word/document.xml
//! inside a valid zip (reaches the XML parser instead of failing the zip CRC).
#![no_main]
use kairo_parse::formats::{fixtures, parse_docx};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Some((&mode, rest)) = data.split_first() else { return };
    let _ = if mode & 1 == 0 {
        parse_docx(rest)
    } else {
        parse_docx(&fixtures::zip_of(&[("word/document.xml", rest)]))
    };
});
