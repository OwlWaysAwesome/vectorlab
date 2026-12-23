pub mod appearance;
mod commands;
pub mod lowres;
pub mod pretrace;
pub mod semantic;
pub mod simplify;
pub mod structure;
pub mod svg;
pub mod validation;
pub mod vectorization;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            commands::vectorize_image,
            commands::export_svg,
            commands::export_vector,
            commands::export_svg_batch
        ])
        .run(tauri::generate_context!())
        .expect("failed to run VectorLab");
}
pub mod adaptive;
