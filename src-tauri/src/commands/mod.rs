use std::{
    fs,
    path::{Component, Path},
};

use crate::{
    svg::validation::validate_svg,
    vectorization::{self, VectorizationRequest, VectorizationResult},
};

const MAX_EXPORT_SVG_BYTES: usize = 64 * 1024 * 1024;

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

#[tauri::command]
pub(crate) async fn vectorize_image(
    request: VectorizationRequest,
) -> Result<VectorizationResult, String> {
    tauri::async_runtime::spawn_blocking(move || vectorization::vectorize(request))
        .await
        .map_err(|error| format!("Vectorization worker failed: {error}"))?
}

#[tauri::command]
pub(crate) async fn export_svg(path: String, svg: String) -> Result<(), String> {
    let output = validate_export_request(&path, &svg)?;
    fs::write(output, svg).map_err(|error| format!("Could not write SVG: {error}"))
}

#[cfg(test)]
mod tests {
    use super::validate_export_request;

    const VALID_SVG: &str =
        r#"<svg xmlns="http://www.w3.org/2000/svg"><path d="M0 0L10 10"/></svg>"#;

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
}
