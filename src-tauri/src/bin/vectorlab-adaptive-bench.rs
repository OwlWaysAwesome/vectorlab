use std::{fs, path::PathBuf};
use vectorlab_lib::{
    adaptive::refine_max_precision,
    svg::scene::{Geometry, Paint, SvgSerializationOptions, VectorDocument},
    validation::{compare_rgba, render_svg, FidelityWeights},
    vectorization::Preset,
};

fn main() -> Result<(), String> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("fixtures/references/adaptive-flagship.svg");
    let svg = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let source = render_svg(&svg, 128, 128)?.pixels;
    let mut document = VectorDocument::from_svg(&svg)?;
    if let Geometry::Circle { cx, radius, .. } = &mut document.shapes[0].geometry {
        *cx += 0.25;
        *radius += 0.25
    }
    if let Geometry::Circle { cy, .. } = &mut document.shapes[1].geometry {
        *cy -= 0.25
    }
    document.shapes[2].fill.paint = Paint::Color("#ed7049".into());
    if let Some(stroke) = &mut document.shapes[3].stroke {
        stroke.width += 1.00
    }
    let before_svg = document.to_svg(SvgSerializationOptions::default());
    let before_render = render_svg(&before_svg, 128, 128)?;
    let before = compare_rgba(
        &source,
        &before_render.pixels,
        128,
        128,
        FidelityWeights::default(),
    )?;
    let summary = refine_max_precision(&mut document, &source, 128, 128, &Preset::Logo)?;
    let final_svg = document.to_svg(SvgSerializationOptions::default());
    let after_render = render_svg(&final_svg, 128, 128)?;
    let after = compare_rgba(
        &source,
        &after_render.pixels,
        128,
        128,
        FidelityWeights::default(),
    )?;
    println!("Adaptive flagship: fidelity={:.4}->{:.4}% perceptual={:.6}->{:.6} alpha={:.6}->{:.6} edge={:.6}->{:.6} nodes={}->{} svg={}B->{}B regions={} rounds={} operations={} candidates={} accepted={} time={:.3}ms gain/100ms={:.4}",before.raster_fidelity,after.raster_fidelity,before.perceptual_color_error,after.perceptual_color_error,before.alpha_error,after.alpha_error,before.edge_error,after.edge_error,VectorDocument::from_svg(&before_svg)?.statistics().node_count,document.statistics().node_count,before_svg.len(),final_svg.len(),summary.error_regions,summary.rounds,summary.operations_tried,summary.candidates_rendered,summary.accepted_changes,summary.total_time_ms,summary.fidelity_gain_per_100ms);
    println!("  stages: error={:.3}ms cluster={:.3}ms attribute={:.3}ms plan={:.3}ms generate={:.3}ms local={:.3}ms global={:.3}ms pixels={}",summary.error_analysis_time_ms,summary.clustering_time_ms,summary.attribution_time_ms,summary.planning_time_ms,summary.candidate_generation_time_ms,summary.local_validation_time_ms,summary.global_validation_time_ms,summary.raster_pixels_rendered);
    for a in summary.attempts {
        println!("  round={} region={} cause={:?} shape={} op={} candidates={} local={:.4}->{:.4} fidelity={:.4}->{:.4} accepted={} {}",a.round,a.region_id,a.cause,a.shape_id,a.operation,a.candidates,a.local_error_before,a.local_error_after,a.fidelity_before,a.fidelity_after,a.accepted,a.reason)
    }
    Ok(())
}
