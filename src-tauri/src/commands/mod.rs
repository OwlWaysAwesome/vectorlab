use std::{
    fs,
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use base64::{engine::general_purpose::STANDARD as BASE64_STANDARD, Engine as _};
use serde::Deserialize;

use crate::{
    svg::validation::validate_svg,
    vectorization::{self, VectorizationOptions, VectorizationRequest, VectorizationResult},
};

const MAX_EXPORT_SVG_BYTES: usize = 64 * 1024 * 1024;
const MAX_INPUT_BYTES: usize = 64 * 1024 * 1024;
const MAX_BASE64_INPUT_LEN: usize = (MAX_INPUT_BYTES / 3 + 2) * 4;

static LATEST_VECTORIZATION_GENERATION: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct IpcVectorizationRequest {
    pub filename: String,
    #[serde(default)]
    pub bytes: Vec<u8>,
    #[serde(default)]
    pub bytes_base64: Option<String>,
    pub options: VectorizationOptions,
}

impl IpcVectorizationRequest {
    fn into_vectorization_request(self) -> Result<VectorizationRequest, String> {
        let bytes = if let Some(encoded) = self.bytes_base64 {
            if encoded.is_empty() || encoded.len() > MAX_BASE64_INPUT_LEN {
                return Err("Image is empty or exceeds the 64 MB input limit".into());
            }
            BASE64_STANDARD
                .decode(encoded.as_bytes())
                .map_err(|error| format!("Could not decode image payload: {error}"))?
        } else {
            self.bytes
        };
        Ok(VectorizationRequest {
            filename: self.filename,
            bytes,
            options: self.options,
        })
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BatchExportItem {
    pub filename: String,
    pub svg: String,
}

fn validate_export_request<'a>(path: &'a str, svg: &str) -> Result<&'a Path, String> {
    if svg.len() > MAX_EXPORT_SVG_BYTES {
        return Err("SVG exceeds the 64 MB export limit".into());
    }
    validate_svg(svg)?;
    if path.is_empty() || path.contains('\0') {
        return Err("Invalid export path".into());
    }
    let output = Path::new(path);
    if !output.is_absolute() {
        return Err("Export path must be absolute".into());
    }
    if output
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err("Export path cannot contain parent directory traversal".into());
    }
    if output
        .extension()
        .and_then(|value| value.to_str())
        .map(|value| value.eq_ignore_ascii_case("svg"))
        != Some(true)
    {
        return Err("VectorLab only exports .svg files".into());
    }
    Ok(output)
}

fn safe_batch_output_path(dir: &Path, filename: &str) -> Result<PathBuf, String> {
    if !dir.is_absolute()
        || dir
            .components()
            .any(|component| matches!(component, Component::ParentDir))
    {
        return Err("Export directory must be a clean absolute path".into());
    }
    if filename.is_empty() || filename.contains('\0') {
        return Err("Invalid export filename".into());
    }
    let raw_name = Path::new(filename)
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or_else(|| "Invalid export filename".to_string())?;
    let stem = Path::new(raw_name)
        .file_stem()
        .and_then(|value| value.to_str())
        .filter(|value| !value.is_empty() && *value != "." && *value != "..")
        .ok_or_else(|| "Invalid export filename".to_string())?;
    let sanitized: String = stem
        .chars()
        .map(|ch| match ch {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            _ if ch.is_control() => '_',
            _ => ch,
        })
        .collect();
    Ok(dir.join(format!("{sanitized}.svg")))
}

#[tauri::command]
pub(crate) async fn vectorize_image(
    request: IpcVectorizationRequest,
) -> Result<VectorizationResult, String> {
    let generation = LATEST_VECTORIZATION_GENERATION.fetch_add(1, Ordering::AcqRel) + 1;
    let internal = request.into_vectorization_request()?;
    tauri::async_runtime::spawn_blocking(move || {
        if LATEST_VECTORIZATION_GENERATION.load(Ordering::Acquire) != generation {
            return Err("Vectorization superseded by a newer request".into());
        }
        vectorization::vectorize(internal)
    })
    .await
    .map_err(|error| format!("Vectorization worker failed: {error}"))?
}

#[tauri::command]
pub(crate) async fn export_svg(path: String, svg: String) -> Result<(), String> {
    let output = validate_export_request(&path, &svg)?;
    fs::write(output, svg).map_err(|error| format!("Could not write SVG: {error}"))
}

#[tauri::command]
pub(crate) async fn export_vector(path: String, svg: String, format: String) -> Result<(), String> {
    let export_format = crate::svg::export::ExportFormat::parse(&format)?;
    if svg.len() > MAX_EXPORT_SVG_BYTES {
        return Err("SVG exceeds the 64 MB export limit".into());
    }
    if path.is_empty() || path.contains('\0') {
        return Err("Invalid export path".into());
    }
    let output = Path::new(&path);
    if !output.is_absolute() {
        return Err("Export path must be absolute".into());
    }
    if output
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err("Export path cannot contain parent directory traversal".into());
    }
    let expected_ext = export_format.extension();
    if output
        .extension()
        .and_then(|value| value.to_str())
        .map(|value| value.eq_ignore_ascii_case(expected_ext))
        != Some(true)
    {
        return Err(format!("Expected a .{expected_ext} output filename"));
    }
    let bytes = crate::svg::export::export_vector_bytes(&svg, export_format)?;
    fs::write(output, bytes).map_err(|error| format!("Could not write .{expected_ext}: {error}"))
}

#[tauri::command]
pub(crate) async fn export_svg_batch(
    directory: String,
    items: Vec<BatchExportItem>,
) -> Result<usize, String> {
    if directory.is_empty() || directory.contains('\0') {
        return Err("Invalid export directory".into());
    }
    let dir = Path::new(&directory);
    if !dir.is_dir() {
        return Err("Export directory does not exist".into());
    }
    let mut written = 0usize;
    for item in items {
        let target = safe_batch_output_path(dir, &item.filename)?;
        let target_str = target
            .to_str()
            .ok_or_else(|| "Non-UTF-8 export path is unsupported".to_string())?;
        validate_export_request(target_str, &item.svg)?;
        fs::write(&target, item.svg).map_err(|error| format!("Could not write SVG: {error}"))?;
        written += 1;
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::{safe_batch_output_path, validate_export_request, IpcVectorizationRequest};
    use crate::vectorization::{
        BackgroundSelection, Preset, ProcessingMode, StructureSelection, VectorizationOptions,
    };
    use base64::{engine::general_purpose::STANDARD as BASE64_STANDARD, Engine as _};

    const VALID_SVG: &str =
        r#"<svg xmlns="http://www.w3.org/2000/svg"><path d="M0 0L10 10"/></svg>"#;

    fn sample_options() -> VectorizationOptions {
        VectorizationOptions {
            mode: ProcessingMode::Balanced,
            preset: Preset::Auto,
            color_precision: 7,
            filter_speckle: 4,
            path_precision: 2,
            corner_threshold: 60,
            length_threshold: 4.0,
            splice_threshold: 45,
            hierarchical: true,
            background: BackgroundSelection::default(),
            structure: StructureSelection::default(),
        }
    }

    #[test]
    fn accepts_valid_absolute_svg_path() {
        let path = std::env::temp_dir().join("vectorlab-test.svg");
        assert!(validate_export_request(path.to_str().unwrap(), VALID_SVG).is_ok());
    }

    #[test]
    fn rejects_relative_traversal_null_and_non_svg_paths() {
        assert!(validate_export_request("relative.svg", VALID_SVG).is_err());
        assert!(validate_export_request("/tmp/../etc/out.svg", VALID_SVG).is_err());
        assert!(validate_export_request("/tmp/bad\0name.svg", VALID_SVG).is_err());
        assert!(validate_export_request("/tmp/out.txt", VALID_SVG).is_err());
    }

    #[test]
    fn decodes_compact_base64_ipc_payload() {
        let request = IpcVectorizationRequest {
            filename: "icon.png".into(),
            bytes: Vec::new(),
            bytes_base64: Some(BASE64_STANDARD.encode([1_u8, 2, 3, 4])),
            options: sample_options(),
        };
        let converted = request.into_vectorization_request().unwrap();
        assert_eq!(converted.bytes, vec![1, 2, 3, 4]);
    }

    #[test]
    fn sanitizes_batch_export_filenames() {
        let dir = std::env::temp_dir();
        let target = safe_batch_output_path(&dir, "../../evil/icon:1.png").unwrap();
        assert_eq!(target, dir.join("icon_1.svg"));
    }
}
