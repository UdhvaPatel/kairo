//! Compat shim per l'estrazione dei tensori ONNX Runtime.
//!
//! ## Differenza API
//!
//! ORT 2.0.0-rc.10 returns a shape and a borrowed data slice.

use ort::value::Value;
use crate::ocr_error::OcrError;

/// Estrae un tensore f32 come `Vec<f32>`, scartando la shape.
/// Copy a tensor's data, discarding its shape.
pub fn tensor_to_vec_f32(value: &Value) -> Result<Vec<f32>, OcrError> {
    let (_, data) = value.try_extract_tensor::<f32>()?;
    Ok(data.to_vec())
}

/// Estrae un tensore f32 con la shape (per output di shape variabile).
/// Return a copied shape and tensor data.
pub fn tensor_extract_with_shape_f32(value: &Value) -> Result<(Vec<i64>, Vec<f32>), OcrError> {
    let (shape, data) = value.try_extract_tensor::<f32>()?;
    Ok((shape.iter().map(|&d| d as i64).collect(), data.to_vec()))
}
