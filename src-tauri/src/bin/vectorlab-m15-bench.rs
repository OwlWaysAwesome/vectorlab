use vectorlab_lib::{
    adaptive::{refine_max_precision_with_context, AdaptiveContext},
    appearance::compositing::{CompositeDiagnostic, CompositingSummary},
    lowres::LowResSummary,
    structure::{StructuralRelation, StructureSummary},
    svg::scene::VectorDocument,
    validation::{compare_rgba, render_svg, FidelityWeights},
    vectorization::Preset,
};

fn main() -> Result<(), String> {
    path_case()?;
    structure_case()?;
    compositing_case()?;
    lowres_case()?;
    Ok(())
}

fn lowres_case() -> Result<(), String> {
    let reference = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><path d="M8 45 C18 8 45 8 56 45 C43 54 20 54 8 45 Z" fill="#e85d45"/></svg>"##;
    let candidate = reference.replace("C18 8", "C20 10");
    let source = render_svg(reference, 64, 64)?.pixels;
    let mut document = VectorDocument::from_svg(&candidate)?;
    document.shapes[0].metadata.source = "lowres-stabilized-mask".into();
    let lowres = LowResSummary {
        raster_width: 64,
        raster_height: 64,
        apparent_width: 32,
        apparent_height: 32,
        apparent_pixel_scale: 2,
        degradation_class: "nearest".into(),
        confidence: 0.98,
        pixel_art: false,
        classification_time_ms: 0.0,
        source_grid_time_ms: 0.0,
        edge_extraction_time_ms: 0.0,
        primitive_fitting_time_ms: 0.0,
        mask_tracing_time_ms: 0.0,
        validation_time_ms: 0.0,
        eligible: true,
        accepted: true,
        baseline_fidelity: 90.0,
        candidate_fidelity: 95.0,
        reason: "controlled eligible component".into(),
        primitives: vec![],
        freeforms: vec![],
    };
    let before_svg = document.to_svg(Default::default());
    let before = compare_rgba(
        &source,
        &render_svg(&before_svg, 64, 64)?.pixels,
        64,
        64,
        FidelityWeights::default(),
    )?;
    let summary = refine_max_precision_with_context(
        &mut document,
        &source,
        64,
        64,
        &Preset::Logo,
        AdaptiveContext {
            low_resolution: Some(&lowres),
            ..Default::default()
        },
    )?;
    let after_svg = document.to_svg(Default::default());
    let after = compare_rgba(
        &source,
        &render_svg(&after_svg, 64, 64)?.pixels,
        64,
        64,
        FidelityWeights::default(),
    )?;
    println!("lowres-local: fidelity={:.4}->{:.4} candidates={} accepts={} lowres_retries={} time={:.3}ms", before.raster_fidelity, after.raster_fidelity, summary.candidates_rendered, summary.accepted_changes, summary.additional_lowres_invocations, summary.total_time_ms);
    Ok(())
}

fn run(
    name: &str,
    reference: &str,
    candidate: &str,
    context: AdaptiveContext<'_>,
) -> Result<(), String> {
    let source = render_svg(reference, 96, 96)?.pixels;
    let mut document = VectorDocument::from_svg(candidate)?;
    let before_svg = document.to_svg(Default::default());
    let before = compare_rgba(
        &source,
        &render_svg(&before_svg, 96, 96)?.pixels,
        96,
        96,
        FidelityWeights::default(),
    )?;
    let nodes_before = document.statistics().node_count;
    let summary =
        refine_max_precision_with_context(&mut document, &source, 96, 96, &Preset::Logo, context)?;
    let after_svg = document.to_svg(Default::default());
    let after = compare_rgba(
        &source,
        &render_svg(&after_svg, 96, 96)?.pixels,
        96,
        96,
        FidelityWeights::default(),
    )?;
    println!("{name}: fidelity={:.4}->{:.4} edge={:.6}->{:.6} nodes={}->{} candidates={} accepts={} time={:.3}ms", before.raster_fidelity, after.raster_fidelity, before.edge_error, after.edge_error, nodes_before, document.statistics().node_count, summary.candidates_rendered, summary.accepted_changes, summary.total_time_ms);
    for attempt in summary.attempts {
        println!("  adapter={} cause={:?} segments={:?} group={:?} accepted={} local={:.4}->{:.4} global={:.4}->{:.4}", attempt.adapter, attempt.cause, attempt.segment_ids, attempt.group_id, attempt.accepted, attempt.local_error_before, attempt.local_error_after, attempt.fidelity_before, attempt.fidelity_after);
    }
    Ok(())
}

fn path_case() -> Result<(), String> {
    let reference = r##"<svg xmlns="http://www.w3.org/2000/svg" width="96" height="96"><path d="M10 68 C24 15 72 15 86 68 C66 82 30 82 10 68 Z" fill="#ef6b45"/></svg>"##;
    let candidate = reference.replace("C24 15 72 15", "C26 15 70 15");
    run(
        "path-local-refit",
        reference,
        &candidate,
        AdaptiveContext::default(),
    )
}

fn structure_case() -> Result<(), String> {
    let reference = r##"<svg xmlns="http://www.w3.org/2000/svg" width="96" height="96"><circle cx="37" cy="48" r="22" fill="#2767d8"/><circle cx="59" cy="48" r="22" fill="#2767d8"/></svg>"##;
    let candidate = reference.replace("r=\"22\"", "r=\"21.5\"");
    let document = VectorDocument::from_svg(&candidate)?;
    let members = document.shapes.iter().map(|s| s.id.clone()).collect();
    let structure = StructureSummary {
        relations: vec![StructuralRelation {
            kind: "shared-radius".into(),
            member_shapes: members,
            confidence: 0.99,
            geometric_error: 0.1,
            raster_delta: 0.0,
            complexity_delta: 0.0,
            accepted: true,
            axis: None,
            canonical_value: Some(21.5),
            before_values: vec![21.5, 21.5],
            reason: "established".into(),
        }],
        ..Default::default()
    };
    run(
        "structure-shared-radius",
        reference,
        &candidate,
        AdaptiveContext {
            structure: Some(&structure),
            ..Default::default()
        },
    )
}

fn compositing_case() -> Result<(), String> {
    let reference = r##"<svg xmlns="http://www.w3.org/2000/svg" width="96" height="96"><circle cx="38" cy="48" r="27" fill="#ef334f" fill-opacity=".6"/><circle cx="58" cy="48" r="27" fill="#2767d8" fill-opacity=".6"/></svg>"##;
    let candidate = r##"<svg xmlns="http://www.w3.org/2000/svg" width="96" height="96"><circle cx="58" cy="48" r="27" fill="#2767d8" fill-opacity=".6"/><circle cx="38" cy="48" r="27" fill="#ef334f" fill-opacity=".6"/></svg>"##.to_string();
    let document = VectorDocument::from_svg(&candidate)?;
    let ids = document
        .shapes
        .iter()
        .map(|s| s.id.clone())
        .collect::<Vec<_>>();
    let compositing = CompositingSummary {
        overlap_graph_time_ms: 0.0,
        evidence_analysis_time_ms: 0.0,
        candidate_solving_time_ms: 0.0,
        raster_validation_time_ms: 0.0,
        cache_hits: 0,
        groups_evaluated: 1,
        groups_reconstructed: 1,
        skip_reason: None,
        diagnostics: vec![CompositeDiagnostic {
            group_id: 1,
            shape_ids: ids.clone(),
            overlap_pixels: 1000,
            layers: vec![],
            original_order: ids.clone(),
            final_order: ids,
            overlap_agreement: 0.99,
            overlap_perceptual_before: 0.1,
            overlap_perceptual_after: 0.0,
            overlap_alpha_before: 0.1,
            overlap_alpha_after: 0.0,
            local_fidelity_before: 98.0,
            local_fidelity_after: 99.0,
            global_fidelity_before: 98.0,
            global_fidelity_after: 99.0,
            accepted: true,
            reason: "established".into(),
        }],
    };
    run(
        "compositing-order",
        reference,
        &candidate,
        AdaptiveContext {
            compositing: Some(&compositing),
            ..Default::default()
        },
    )
}
