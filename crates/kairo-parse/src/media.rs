//! Bounded local OCR for images and sampled video frames (Windows only).
#![allow(unsafe_code)]

use crate::{Kind, ParsedDoc, Section};
use image::{DynamicImage, GenericImageView, ImageReader, Limits, RgbImage};
use ppocr_rs::OcrLite;
use sha2::{Digest, Sha256};
use std::io::{Cursor, Read};
use std::mem::ManuallyDrop;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use windows::Win32::Foundation::GlobalFree;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::IStream;
use windows::Win32::System::Com::StructuredStorage::{
    CreateStreamOnHGlobal, PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
    PropVariantClear, PropVariantToInt64,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Variant::VT_I8;
use windows::core::GUID;

const MODEL_KEY: &str = "kairo-screen-text";
const MANIFEST: &str = include_str!("../../../config/models.json");
const MAX_MEDIA_PIXELS: u64 = 40_000_000;
const MAX_IMAGE_DIMENSION: u32 = 8192;
const MAX_IMAGE_ALLOC_BYTES: u64 = 160 << 20;
const OCR_MAX_DIMENSION: u32 = 2048;
const MAX_VIDEO_FRAMES: usize = 30;
const SAMPLE_INTERVAL_TICKS: i64 = 10 * 10_000_000;
const MAX_OCR_TEXT_BYTES: usize = 4 << 20;

pub struct LocalOcr {
    engine: Mutex<OcrLite>,
}

impl LocalOcr {
    pub fn new(model_dir: &Path) -> Result<Self, String> {
        let det = verify_model_file(model_dir, "det.onnx")?;
        let rec = verify_model_file(model_dir, "rec.onnx")?;
        let dictionary = verify_model_file(model_dir, "ppocrv6_dict.txt")?;
        let mut engine = OcrLite::new();
        engine
            .init_models_no_angle(
                &det.to_string_lossy(),
                &rec.to_string_lossy(),
                &dictionary.to_string_lossy(),
                2,
            )
            .map_err(|e| format!("Local screen text recognition couldn't start: {e}"))?;
        Ok(Self {
            engine: Mutex::new(engine),
        })
    }

    pub fn parse_image(&self, bytes: &[u8]) -> Result<ParsedDoc, String> {
        let image = decode_image(bytes, OCR_MAX_DIMENSION)?;
        let text = self.recognize(&image)?;
        let sections = if text.trim().is_empty() {
            Vec::new()
        } else {
            vec![Section {
                page: None,
                heading: Some("Image text".into()),
                text,
            }]
        };
        Ok(ParsedDoc {
            kind: Kind::Image,
            sections,
            warnings: Vec::new(),
        })
    }

    pub fn parse_video(&self, bytes: &[u8]) -> Result<ParsedDoc, String> {
        let _mf = MediaFoundation::new()?;
        let stream = byte_stream(bytes)?;
        let source = unsafe { MFCreateMFByteStreamOnStreamEx(&stream) }.map_err(win_error)?;
        let mut attributes = None;
        // SAFETY: the out pointer is a valid, initialized Option required by this API.
        unsafe { MFCreateAttributes(&mut attributes, 1) }.map_err(win_error)?;
        let attributes =
            attributes.ok_or_else(|| "Media Foundation attributes unavailable".to_string())?;
        unsafe { attributes.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1) }
            .map_err(win_error)?;
        let reader = unsafe { MFCreateSourceReaderFromByteStream(&source, &attributes) }
            .map_err(|e| format!("Video codec is not supported locally: {e}"))?;
        let video_stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
        let duration = video_duration(&reader)?;
        let native = unsafe { reader.GetNativeMediaType(video_stream, 0) }.map_err(win_error)?;
        let frame_size = unsafe { native.GetUINT64(&MF_MT_FRAME_SIZE) }.map_err(win_error)?;
        let width = (frame_size >> 32) as u32;
        let height = frame_size as u32;
        check_dimensions(width, height)?;
        let (width, height) = fit_dimensions(width, height, OCR_MAX_DIMENSION);

        let output = unsafe { MFCreateMediaType() }.map_err(win_error)?;
        unsafe {
            output
                .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                .map_err(win_error)?;
            output
                .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)
                .map_err(win_error)?;
            output
                .SetUINT64(
                    &MF_MT_FRAME_SIZE,
                    ((width as u64) << 32) | u64::from(height),
                )
                .map_err(win_error)?;
            reader
                .SetCurrentMediaType(video_stream, None, &output)
                .map_err(|e| format!("Video frame conversion is unavailable: {e}"))?;
        }
        let (width, height) = unsafe { reader.GetCurrentMediaType(video_stream) }
            .map_err(win_error)
            .and_then(|m| unsafe { m.GetUINT64(&MF_MT_FRAME_SIZE) }.map_err(win_error))
            .map(|s| ((s >> 32) as u32, s as u32))?;
        check_dimensions(width, height)?;

        let mut sections = Vec::new();
        let mut used = 0usize;
        for target in sample_times(duration) {
            let position = time_variant(target);
            unsafe { reader.SetCurrentPosition(&GUID::default(), &position) }.map_err(win_error)?;
            let (mut flags, mut timestamp, mut sample) = (0u32, 0i64, None);
            for _ in 0..5 {
                unsafe {
                    reader.ReadSample(
                        video_stream,
                        0,
                        None,
                        Some(&mut flags),
                        Some(&mut timestamp),
                        Some(&mut sample),
                    )
                }
                .map_err(win_error)?;
                if sample.is_some() || flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                    break;
                }
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                break;
            }
            let Some(sample) = sample else { continue };
            let frame = frame_image(&sample, width, height)?;
            let text = self.recognize(&frame)?;
            if text.trim().is_empty() || used >= MAX_OCR_TEXT_BYTES {
                continue;
            }
            let text = truncate_utf8(&text, MAX_OCR_TEXT_BYTES - used);
            if text.is_empty() {
                break;
            }
            used += text.len();
            let at = timestamp.max(target).max(0);
            sections.push(Section {
                page: None,
                heading: Some(format!("Frame at {}", format_timestamp(at))),
                text,
            });
            if used >= MAX_OCR_TEXT_BYTES {
                break;
            }
        }
        Ok(ParsedDoc {
            kind: Kind::Video,
            sections,
            warnings: Vec::new(),
        })
    }

    fn recognize(&self, image: &DynamicImage) -> Result<String, String> {
        let mut engine = self
            .engine
            .lock()
            .map_err(|_| "Local screen text recognition is unavailable".to_string())?;
        let rgb = image.to_rgb8();
        let results = engine
            .detect(&rgb, 0, 960, 0.3, 0.5, 1.6, false, false)
            .map_err(|e| format!("Local screen text recognition failed: {e}"))?;
        let mut text = String::new();
        for result in results.text_blocks {
            let line = normalize_ocr_line(result.text.trim());
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            if !text.is_empty() {
                text.push('\n');
            }
            let remaining = MAX_OCR_TEXT_BYTES.saturating_sub(text.len());
            text.push_str(&truncate_utf8(line, remaining));
            if text.len() >= MAX_OCR_TEXT_BYTES {
                break;
            }
        }
        Ok(text)
    }
}

fn normalize_ocr_line(line: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii() || chars[i].is_whitespace() {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() && !chars[i].is_ascii() && !chars[i].is_whitespace() {
            i += 1;
        }
        let surrounded_by_latin_words = start > 0
            && i < chars.len()
            && chars[start - 1].is_ascii_alphanumeric()
            && chars[i].is_ascii_alphanumeric();
        if surrounded_by_latin_words {
            out.push(' ');
        } else {
            out.extend(chars[start..i].iter());
        }
    }
    out
}

fn decode_image(bytes: &[u8], max_dimension: u32) -> Result<DynamicImage, String> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| format!("Image format couldn't be read: {e}"))?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_DIMENSION);
    limits.max_image_height = Some(MAX_IMAGE_DIMENSION);
    limits.max_alloc = Some(MAX_IMAGE_ALLOC_BYTES);
    reader.limits(limits);
    let image = reader
        .decode()
        .map_err(|e| format!("Image couldn't be decoded: {e}"))?;
    let (width, height) = image.dimensions();
    check_dimensions(width, height)?;
    Ok(image.thumbnail(max_dimension, max_dimension))
}

fn verify_model_file(model_dir: &Path, rel: &str) -> Result<PathBuf, String> {
    let manifest: serde_json::Value =
        serde_json::from_str(MANIFEST).map_err(|e| format!("OCR model manifest: {e}"))?;
    let spec = &manifest[MODEL_KEY]["files"][rel];
    let expected_hash = spec["sha256"]
        .as_str()
        .ok_or_else(|| format!("OCR model manifest is missing {rel}"))?;
    let expected_size = spec["size"]
        .as_u64()
        .ok_or_else(|| format!("OCR model manifest is missing the size for {rel}"))?;
    let path = model_dir.join(rel);
    let metadata = std::fs::metadata(&path).map_err(|e| format!("OCR model file {rel}: {e}"))?;
    if metadata.len() != expected_size {
        return Err(format!("OCR model file {rel} has an unexpected size"));
    }
    let mut file = std::fs::File::open(&path).map_err(|e| format!("OCR model file {rel}: {e}"))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|e| format!("OCR model file {rel}: {e}"))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let actual_hash = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    if actual_hash != expected_hash {
        return Err(format!("OCR model file {rel} failed its SHA-256 check"));
    }
    Ok(path)
}

struct MediaFoundation;

impl MediaFoundation {
    fn new() -> Result<Self, String> {
        unsafe { MFStartup(MF_VERSION, MFSTARTUP_LITE) }.map_err(win_error)?;
        Ok(Self)
    }
}

impl Drop for MediaFoundation {
    fn drop(&mut self) {
        // SAFETY: balanced with the successful MFStartup above.
        let _ = unsafe { MFShutdown() };
    }
}

fn byte_stream(bytes: &[u8]) -> Result<IStream, String> {
    if bytes.is_empty() {
        return Err("empty video file".into());
    }
    let memory = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len()) }.map_err(win_error)?;
    let ptr = unsafe { GlobalLock(memory) };
    if ptr.is_null() {
        let _ = unsafe { GlobalFree(Some(memory)) };
        return Err("unable to allocate a bounded video stream".into());
    }
    // SAFETY: GlobalLock returned a writable allocation of bytes.len() bytes.
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr.cast::<u8>(), bytes.len()) };
    let _ = unsafe { GlobalUnlock(memory) };
    match unsafe { CreateStreamOnHGlobal(memory, true) } {
        Ok(stream) => Ok(stream),
        Err(error) => {
            let _ = unsafe { GlobalFree(Some(memory)) };
            Err(win_error(error))
        }
    }
}

fn video_duration(reader: &IMFSourceReader) -> Result<i64, String> {
    let mut duration = unsafe {
        reader.GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
    }
    .map_err(win_error)?;
    // SAFETY: PROPVARIANT is initialized by Media Foundation and converted before it is cleared.
    let ticks = unsafe { PropVariantToInt64(&duration) };
    let _ = unsafe { PropVariantClear(&mut duration) };
    ticks.map(|value| value.max(0)).map_err(win_error)
}

fn time_variant(ticks: i64) -> PROPVARIANT {
    let mut value = PROPVARIANT::default();
    // SAFETY: the matching VARENUM and union field describe a signed 64-bit PROPVARIANT.
    value.Anonymous = PROPVARIANT_0 {
        Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 {
            vt: VT_I8,
            wReserved1: 0,
            wReserved2: 0,
            wReserved3: 0,
            Anonymous: PROPVARIANT_0_0_0 { hVal: ticks },
        }),
    };
    value
}

fn sample_times(duration: i64) -> Vec<i64> {
    if duration <= 0 {
        return vec![0];
    }
    let count = ((duration + SAMPLE_INTERVAL_TICKS - 1) / SAMPLE_INTERVAL_TICKS)
        .clamp(1, MAX_VIDEO_FRAMES as i64) as usize;
    if count == 1 {
        return vec![0];
    }
    (0..count)
        .map(|i| duration.saturating_mul(i as i64) / (count as i64 - 1))
        .collect()
}

fn frame_image(sample: &IMFSample, width: u32, height: u32) -> Result<DynamicImage, String> {
    let needed = usize::try_from(u64::from(width) * u64::from(height) * 4)
        .map_err(|_| "video frame is too large".to_string())?;
    if needed == 0 || needed > (MAX_MEDIA_PIXELS as usize * 4) {
        return Err("video frame exceeds the local OCR size limit".into());
    }
    let buffer = unsafe { sample.ConvertToContiguousBuffer() }.map_err(win_error)?;
    let (mut ptr, mut length) = (std::ptr::null_mut(), 0u32);
    unsafe { buffer.Lock(&mut ptr, None, Some(&mut length)) }.map_err(win_error)?;
    if ptr.is_null() || (length as usize) < needed {
        let _ = unsafe { buffer.Unlock() };
        return Err("video frame is incomplete".into());
    }
    // SAFETY: Lock returned a readable range of at least `needed` bytes; copy it before Unlock.
    let pixels = unsafe { std::slice::from_raw_parts(ptr, needed) };
    let mut rgb = Vec::with_capacity(width as usize * height as usize * 3);
    for bgra in pixels.chunks_exact(4) {
        rgb.extend_from_slice(&[bgra[2], bgra[1], bgra[0]]);
    }
    let _ = unsafe { buffer.Unlock() };
    let image = RgbImage::from_raw(width, height, rgb)
        .ok_or_else(|| "video frame pixel data is incomplete".to_string())?;
    Ok(DynamicImage::ImageRgb8(image).thumbnail(OCR_MAX_DIMENSION, OCR_MAX_DIMENSION))
}

fn check_dimensions(width: u32, height: u32) -> Result<(), String> {
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) > MAX_MEDIA_PIXELS {
        return Err("media dimensions exceed the local OCR size limit".into());
    }
    Ok(())
}

fn fit_dimensions(width: u32, height: u32, max_dimension: u32) -> (u32, u32) {
    let scale = (max_dimension as f64 / width as f64)
        .min(max_dimension as f64 / height as f64)
        .min(1.0);
    (
        ((width as f64 * scale).round() as u32).max(1),
        ((height as f64 * scale).round() as u32).max(1),
    )
}

fn truncate_utf8(text: &str, max_bytes: usize) -> String {
    let mut end = text.len().min(max_bytes);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_string()
}

fn format_timestamp(ticks: i64) -> String {
    let seconds = ticks.max(0) / 10_000_000;
    format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}

fn win_error(error: impl std::fmt::Display) -> String {
    error.to_string()
}

#[cfg(test)]
mod tests {
    use super::{
        LocalOcr, fit_dimensions, format_timestamp, normalize_ocr_line, sample_times, truncate_utf8,
    };
    use std::path::PathBuf;

    #[test]
    fn samples_video_evenly_and_with_a_fixed_frame_budget() {
        let times = sample_times(2_000_000_000);
        assert_eq!(times.first(), Some(&0));
        assert_eq!(times.last(), Some(&2_000_000_000));
        assert!(times.len() <= 30);
        assert!(times.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn media_dimensions_are_scaled_without_upscaling() {
        assert_eq!(fit_dimensions(1920, 1080, 1024), (1024, 576));
        assert_eq!(fit_dimensions(800, 600, 1024), (800, 600));
    }

    #[test]
    fn frame_time_is_human_readable() {
        assert_eq!(format_timestamp(36_610 * 10_000_000), "10:10:10");
    }

    #[test]
    fn text_truncation_preserves_utf8_boundaries() {
        assert_eq!(truncate_utf8("aé🐕", 3), "aé");
    }

    #[test]
    fn mixed_script_ocr_noise_does_not_join_english_words() {
        assert_eq!(
            normalize_ocr_line("Cloud枏Engineering"),
            "Cloud Engineering"
        );
        assert_eq!(normalize_ocr_line("雲工程"), "雲工程");
    }

    #[test]
    fn pinned_ocr_models_recognize_a_synthetic_screenshot() {
        let Some(model_dir) = std::env::var_os("KAIRO_OCR_FIXTURE_MODELS").map(PathBuf::from)
        else {
            eprintln!("SKIPPED: set KAIRO_OCR_FIXTURE_MODELS to the pinned OCR fixture assets");
            return;
        };
        let Some(media_dir) = std::env::var_os("KAIRO_OCR_FIXTURE_MEDIA").map(PathBuf::from) else {
            eprintln!("SKIPPED: set KAIRO_OCR_FIXTURE_MEDIA to synthetic image/video fixtures");
            return;
        };
        let image = std::fs::read(media_dir.join("screenshot.png")).unwrap();
        let parsed = LocalOcr::new(&model_dir)
            .unwrap()
            .parse_image(&image)
            .unwrap();
        assert!(
            parsed
                .full_text()
                .to_lowercase()
                .contains("cloud engineering")
        );
    }
}
