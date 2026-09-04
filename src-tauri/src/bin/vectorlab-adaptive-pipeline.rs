use image::{codecs::png::PngEncoder, ExtendedColorType, ImageEncoder};
use std::{fs, path::PathBuf};
use vectorlab_lib::{
    validation::render_svg,
    vectorization::{
        vectorize, Preset, ProcessingMode, VectorizationOptions, VectorizationRequest,
    },
};
fn main() -> Result<(), String> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("fixtures/references");
    for (file, size) in [
        ("lowres-freeform-leaf.svg", 24),
        ("lowres-freeform-flagship.svg", 32),
    ] {
        let svg = fs::read_to_string(dir.join(file)).map_err(|e| e.to_string())?;
        let raster = render_svg(&svg, size, size)?;
        let mut png = Vec::new();
        PngEncoder::new(&mut png)
            .write_image(&raster.pixels, size, size, ExtendedColorType::Rgba8)
            .map_err(|e| e.to_string())?;
        let result = vectorize(VectorizationRequest {
            filename: file.into(),
            bytes: png,
            options: VectorizationOptions {
                mode: ProcessingMode::MaxPrecision,
                preset: Preset::Logo,
                color_precision: 8,
                filter_speckle: 1,
                path_precision: 3,
                corner_threshold: 60,
                length_threshold: 2.0,
                splice_threshold: 45,
                hierarchical: true,
                background: Default::default(),
                structure: Default::default(),
            },
        })?;
        let a = result.adaptive_refinement.as_ref().unwrap();
        println!("{file}: fidelity={:.4}->{:.4} nodes={} svg={}B regions={} examined={} attempts={} candidates={} accepted={} lowres_retries={} bezier_retries={} refinement={:.3}ms",a.initial_fidelity,a.final_fidelity,result.node_count,result.svg_bytes,a.error_regions,a.regions_examined,a.operations_tried,a.candidates_rendered,a.accepted_changes,a.additional_lowres_invocations,a.additional_bezier_invocations,a.total_time_ms)
    }
    Ok(())
}
