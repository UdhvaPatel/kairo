#![no_main]
use kairo_parse::formats::parse_text;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = parse_text(data);
});
