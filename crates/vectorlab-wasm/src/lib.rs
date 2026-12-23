use base64::{engine::general_purpose::STANDARD as BASE64_STANDARD, Engine as _};
use serde::Deserialize;
use vectorlab_lib::{
    svg::{
        export::{export_vector_bytes as export_bytes, ExportFormat},
        validation::validate_svg,
    },
    vectorization::{vectorize, VectorizationOptions, VectorizationRequest},
};
use wasm_bindgen::prelude::*;

const MAX_INPUT_BYTES: usize = 64 * 1024 * 1024;
const MAX_BASE64_INPUT_LEN: usize = (MAX_INPUT_BYTES / 3 + 2) * 4;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WasmVectorizationRequest {
    filename: String,
    #[serde(default)]
    bytes: Vec<u8>,
    #[serde(default)]
    bytes_base64: Option<String>,
    options: VectorizationOptions,
}

fn run_vectorize_json(request_json: &str) -> Result<String, String> {
    let parsed: WasmVectorizationRequest =
        serde_json::from_str(request_json).map_err(|err| format!("Invalid request JSON: {err}"))?;
    let bytes = if let Some(encoded) = parsed.bytes_base64 {
        if encoded.is_empty() || encoded.len() > MAX_BASE64_INPUT_LEN {
            return Err("Image is empty or exceeds the 64 MB input limit".into());
        }
        BASE64_STANDARD
            .decode(encoded.as_bytes())
            .map_err(|err| format!("Could not decode base64 payload: {err}"))?
    } else {
        parsed.bytes
    };
    let result = vectorize(VectorizationRequest {
        filename: parsed.filename,
        bytes,
        options: parsed.options,
    })?;
    serde_json::to_string(&result).map_err(|err| format!("Failed to serialize result: {err}"))
}

#[wasm_bindgen]
pub fn vectorize_image_json(request_json: &str) -> Result<String, JsValue> {
    run_vectorize_json(request_json).map_err(|err| JsValue::from_str(&err))
}

#[wasm_bindgen]
pub fn export_vector_bytes(svg: &str, format: &str) -> Result<Vec<u8>, JsValue> {
    let fmt = ExportFormat::parse(format).map_err(|err| JsValue::from_str(&err))?;
    export_bytes(svg, fmt).map_err(|err| JsValue::from_str(&err))
}

#[wasm_bindgen]
pub fn validate_svg_wasm(svg: &str) -> Result<(), JsValue> {
    validate_svg(svg).map_err(|err| JsValue::from_str(&err))
}

#[cfg(test)]
mod tests {
    use super::run_vectorize_json;
    use base64::{engine::general_purpose::STANDARD as BASE64_STANDARD, Engine as _};

    #[test]
    fn rejects_empty_base64_payload_cleanly() {
        let req = r#"{
            "filename": "empty.png",
            "bytesBase64": "",
            "options": {
                "mode": "balanced",
                "preset": "auto",
                "colorPrecision": 7,
                "filterSpeckle": 4,
                "pathPrecision": 2,
                "cornerThreshold": 60,
                "lengthThreshold": 4,
                "spliceThreshold": 45,
                "hierarchical": true
            }
        }"#;
        assert!(run_vectorize_json(req).is_err());
    }

    #[test]
    fn rejects_corrupt_image_bytes_gracefully() {
        let payload = BASE64_STANDARD.encode([0_u8, 1, 2, 3, 4, 5]);
        let req = format!(
            r#"{{
            "filename": "corrupt.png",
            "bytesBase64": "{payload}",
            "options": {{
                "mode": "balanced",
                "preset": "auto",
                "colorPrecision": 7,
                "filterSpeckle": 4,
                "pathPrecision": 2,
                "cornerThreshold": 60,
                "lengthThreshold": 4,
                "spliceThreshold": 45,
                "hierarchical": true
            }}
        }}"#
        );
        assert!(run_vectorize_json(&req).is_err());
    }
}
