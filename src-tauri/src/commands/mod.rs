use std::{fs, path::Path};

use crate::{
    svg::validation::validate_svg,
    vectorization::{self, VectorizationRequest, VectorizationResult},
};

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
    validate_svg(&svg)?;
    let output = Path::new(&path);
    if output
        .extension()
        .and_then(|value| value.to_str())
        .map(|value| value.eq_ignore_ascii_case("svg"))
        != Some(true)
    {
        return Err("VectorLab only exports .svg files".into());
    }
    fs::write(output, svg).map_err(|error| format!("Could not write SVG: {error}"))
}
