#![no_main]
use kairo_parse::formats::{fixtures, parse_pptx};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Some((&mode, rest)) = data.split_first() else { return };
    let _ = if mode & 1 == 0 {
        parse_pptx(rest)
    } else {
        parse_pptx(&fixtures::zip_of(&[("ppt/slides/slide1.xml", rest)]))
    };
});
