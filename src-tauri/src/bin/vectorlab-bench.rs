use std::{fs, path::PathBuf};

use image::{codecs::png::PngEncoder, ExtendedColorType, ImageEncoder};
use vectorlab_lib::{
    appearance::compositing::{reconstruct_compositing, CompositingConfig},
    structure::{reconstruct_structure, StructureConfig},
    svg::scene::{Paint, SvgSerializationOptions, VectorDocument},
    validation::{compare_rgba, render_svg, validate_cached, FidelityWeights, ValidationOptions},
    vectorization::{
        vectorize, vectorize_appearance_only, vectorize_compositing_only, vectorize_semantic_only,
        vectorize_simplified_only, vectorize_without_semantics, Preset, ProcessingMode,
        VectorizationOptions, VectorizationRequest,
    },
};

struct Fixture {
    slug: &'static str,
    svg_file: &'static str,
    matte_contaminated: bool,
}

const FIXTURES: &[Fixture] = &[
    Fixture {
        slug: "circle-128",
        svg_file: "circle-128.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "rectangle-128",
        svg_file: "rectangle-128.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "two-color-128",
        svg_file: "two-color-128.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "multi-shape-icon-128",
        svg_file: "multi-shape-icon-128.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "curve-organic-blob",
        svg_file: "curve-organic-blob.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "curve-smooth-s",
        svg_file: "curve-smooth-s.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "curve-compound-ring",
        svg_file: "curve-compound-ring.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "curve-thin-cutout-logo",
        svg_file: "curve-thin-cutout-logo.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "curve-mixed-straight-curved",
        svg_file: "curve-mixed-straight-curved.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "alpha-opacity-circle-50",
        svg_file: "alpha-opacity-circle-50.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "stroke-circle",
        svg_file: "stroke-circle.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "stroke-rounded-rect",
        svg_file: "stroke-rounded-rect.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "stroke-line-round",
        svg_file: "stroke-line-round.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "alpha-matte-logo",
        svg_file: "alpha-matte-logo.svg",
        matte_contaminated: true,
    },
    Fixture {
        slug: "alpha-overlap-circles",
        svg_file: "alpha-overlap-circles.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "composite-circles-50",
        svg_file: "composite-circles-50.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "composite-rectangles-30-70",
        svg_file: "composite-rectangles-30-70.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "composite-colored-background",
        svg_file: "composite-colored-background.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "composite-stroke-fill",
        svg_file: "composite-stroke-fill.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "composite-mostly-hidden",
        svg_file: "composite-mostly-hidden.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "composite-tiny-exclusive",
        svg_file: "composite-tiny-exclusive.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "composite-three-layer",
        svg_file: "composite-three-layer.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "composite-alpha-near-zero",
        svg_file: "composite-alpha-near-zero.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "pretrace-ellipses",
        svg_file: "pretrace-ellipses.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "pretrace-rectangles",
        svg_file: "pretrace-rectangles.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "pretrace-circle-rect",
        svg_file: "pretrace-circle-rect.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "pretrace-rounded-rectangles",
        svg_file: "pretrace-rounded-rectangles.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "pretrace-polygons",
        svg_file: "pretrace-polygons.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "pretrace-freeform-blobs",
        svg_file: "pretrace-freeform-blobs.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "pretrace-flat-lookalike",
        svg_file: "pretrace-flat-lookalike.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "pretrace-opaque-overlap",
        svg_file: "pretrace-opaque-overlap.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "pretrace-aa-opaque",
        svg_file: "pretrace-aa-opaque.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "pretrace-two-strokes",
        svg_file: "pretrace-two-strokes.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "pretrace-stroke-circle",
        svg_file: "pretrace-stroke-circle.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "pretrace-noisy-lowres",
        svg_file: "pretrace-noisy-lowres.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "pretrace-jpeg-like-background",
        svg_file: "pretrace-jpeg-like-background.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "known-bg-circles-white",
        svg_file: "known-bg-circles-white.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "known-bg-opaque-black-white",
        svg_file: "known-bg-opaque-black-white.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "known-bg-red50-white",
        svg_file: "known-bg-red50-white.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "known-bg-red50-black",
        svg_file: "known-bg-red50-black.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "known-bg-blue-rect-beige",
        svg_file: "known-bg-blue-rect-beige.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "known-bg-circle-rect-colored",
        svg_file: "known-bg-circle-rect-colored.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "known-bg-stroke-white",
        svg_file: "known-bg-stroke-white.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "known-bg-gray-underdetermined",
        svg_file: "known-bg-gray-underdetermined.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "known-bg-split-negative",
        svg_file: "known-bg-split-negative.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "known-bg-near-background-negative",
        svg_file: "known-bg-near-background-negative.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "known-bg-touch-edge",
        svg_file: "known-bg-touch-edge.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "known-bg-jpeg-logo",
        svg_file: "known-bg-circles-white.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "known-bg-lowres-logo",
        svg_file: "known-bg-circles-white.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "structure-flagship-lowres",
        svg_file: "structure-flagship.svg",
        matte_contaminated: false,
    },
    Fixture {
        slug: "lowres-flagship",
        svg_file: "lowres-flagship.svg",
        matte_contaminated: false,
    },
];

fn main() -> Result<(), String> {
    let filters: Vec<String> = std::env::args().skip(1).collect();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .ok_or("Project root not found")?
        .to_owned();
    let fixture_dir = root.join("fixtures/references");
    println!("VectorLab reference benchmark\nweights: perceptual=0.55 alpha=0.25 edge=0.20\n");
    for fixture in FIXTURES {
        if !filters.is_empty() && !filters.iter().any(|filter| fixture.slug.contains(filter)) {
            continue;
        }
        let input_svg = fs::read_to_string(fixture_dir.join(fixture.svg_file))
            .map_err(|error| error.to_string())?;
        let reference_document = VectorDocument::from_svg(&input_svg)?;
        let reference_svg = reference_document.to_svg(SvgSerializationOptions::default());
        let mut source = render_svg(&reference_svg, 128, 128)?;
        if fixture.slug == "lowres-flagship" {
            let compact = render_svg(&reference_svg, 32, 32)?;
            source.pixels = nearest_upscale(&compact.pixels, 32, 32, 4);
        }
        if fixture.matte_contaminated {
            contaminate_with_white_matte(&mut source.pixels);
        }
        if fixture.slug == "pretrace-noisy-lowres"
            || fixture.slug == "known-bg-lowres-logo"
            || fixture.slug == "structure-flagship-lowres"
        {
            source.pixels = low_resolution_noise(&source.pixels, 128, 128);
        }
        if fixture.slug == "pretrace-jpeg-like-background" || fixture.slug == "known-bg-jpeg-logo" {
            add_jpeg_like_quantization(&mut source.pixels, 128);
        }
        let source_png = encode_png(&source.pixels, source.width, source.height)?;
        fs::write(
            fixture_dir.join(format!("{}.png", fixture.slug)),
            &source_png,
        )
        .map_err(|error| error.to_string())?;

        let options = ValidationOptions {
            include_difference_maps: false,
            ..ValidationOptions::default()
        };
        let reference = validate_cached(&source.pixels, &reference_svg, 128, 128, options)?;
        let reference_stats = reference_document.statistics();
        let request = VectorizationRequest {
            filename: format!("{}.png", fixture.slug),
            bytes: source_png.clone(),
            options: VectorizationOptions {
                mode: ProcessingMode::Balanced,
                preset: Preset::Logo,
                color_precision: 8,
                filter_speckle: 2,
                path_precision: 3,
                corner_threshold: 60,
                length_threshold: 4.0,
                splice_threshold: 45,
                hierarchical: true,
                background: Default::default(),
                structure: Default::default(),
            },
        };
        let baseline = vectorize_without_semantics(request.clone())?;
        let semantic_only = vectorize_semantic_only(request.clone())?;
        let simplified_only = vectorize_simplified_only(request.clone())?;
        let appearance_only = vectorize_appearance_only(request.clone())?;
        let compositing_only = vectorize_compositing_only(request.clone())?;
        let traced = vectorize(request)?;
        fs::write(
            fixture_dir.join(format!("{}-vtracer.svg", fixture.slug)),
            &baseline.svg,
        )
        .map_err(|error| error.to_string())?;
        fs::write(
            fixture_dir.join(format!("{}-vectorlab.svg", fixture.slug)),
            &traced.svg,
        )
        .map_err(|error| error.to_string())?;

        println!("Fixture: {}", fixture.slug);
        println!("  Reference: fidelity={:.4}% shapes={} nodes={} commands={} colors={} svg={}B render={}ms metrics={}ms total={}ms",
            reference.raster_fidelity, reference_stats.shape_count, reference_stats.node_count, reference_stats.path_command_count,
            reference_stats.color_count, reference_svg.len(), reference.rasterization_time_ms, reference.metrics_time_ms, reference.total_validation_time_ms);
        println!("  Before:    fidelity={:.4}% perceptual={:.6} alpha={:.6} edge={:.6} geometry={:?} shapes={} nodes={} commands={} fills={} strokes={} colors={} opacity={} svg={}B trace={}ms parse={}ms serialize={}ms",
            baseline.validation.raster_fidelity, baseline.validation.perceptual_color_error,
            baseline.validation.alpha_error, baseline.validation.edge_error,
            baseline.primitive_types, baseline.shape_count, baseline.node_count, baseline.path_command_count,
            baseline.fill_count, baseline.stroke_count, baseline.color_count, baseline.has_opacity,
            baseline.svg_bytes, baseline.tracing_time_ms, baseline.scene_parsing_time_ms, baseline.serialization_time_ms);
        println!("  Semantic:  fidelity={:.4}% geometry={:?} shapes={} nodes={} commands={} svg={}B semantic={:.3}ms candidate_validation={:.3}ms",
            semantic_only.validation.raster_fidelity, semantic_only.primitive_types, semantic_only.shape_count,
            semantic_only.node_count, semantic_only.path_command_count, semantic_only.svg_bytes,
            semantic_only.semantic.as_ref().map_or(0.0, |value| value.analysis_time_ms),
            semantic_only.semantic.as_ref().map_or(0.0, |value| value.candidate_validation_time_ms));
        println!("  Simplified:fidelity={:.4}% geometry={:?} shapes={} nodes={} commands={} fills={} strokes={} colors={} svg={}B",
            simplified_only.validation.raster_fidelity, simplified_only.primitive_types, simplified_only.shape_count,
            simplified_only.node_count, simplified_only.path_command_count, simplified_only.fill_count,
            simplified_only.stroke_count, simplified_only.color_count, simplified_only.svg_bytes);
        println!("  Appearance:fidelity={:.4}% geometry={:?} shapes={} nodes={} commands={} fills={} strokes={} colors={} opacity={} svg={}B",
            appearance_only.validation.raster_fidelity, appearance_only.primitive_types, appearance_only.shape_count,
            appearance_only.node_count, appearance_only.path_command_count, appearance_only.fill_count,
            appearance_only.stroke_count, appearance_only.color_count, appearance_only.has_opacity,
            appearance_only.svg_bytes);
        println!(
            "  Composite: fidelity={:.4}% geometry={:?} shapes={} nodes={} commands={} svg={}B",
            compositing_only.validation.raster_fidelity,
            compositing_only.primitive_types,
            compositing_only.shape_count,
            compositing_only.node_count,
            compositing_only.path_command_count,
            compositing_only.svg_bytes
        );
        println!("  Final:     fidelity={:.4}% alpha={:.6} edge={:.6} geometry={:?} shapes={} nodes={} commands={} fills={} strokes={} colors={} opacity={} svg={}B trace={}ms parse={}ms semantic={:.3}ms candidate_validation={:.3}ms serialize={}ms render={}ms metrics={}ms diff={}ms validation={}ms total={}ms",
            traced.validation.raster_fidelity, traced.validation.alpha_error, traced.validation.edge_error,
            traced.primitive_types, traced.shape_count, traced.node_count, traced.path_command_count,
            traced.fill_count, traced.stroke_count, traced.color_count, traced.has_opacity, traced.svg_bytes,
            traced.tracing_time_ms, traced.scene_parsing_time_ms,
            traced.semantic.as_ref().map_or(0.0, |value| value.analysis_time_ms),
            traced.semantic.as_ref().map_or(0.0, |value| value.candidate_validation_time_ms), traced.serialization_time_ms,
            traced.validation.rasterization_time_ms, traced.validation.metrics_time_ms,
            traced.validation.difference_time_ms, traced.validation.total_validation_time_ms, traced.processing_time_ms);
        if let Some(semantic) = &traced.semantic {
            for decision in &semantic.diagnostics {
                println!("    {}: {}", decision.shape_id, decision.decision);
                for candidate in &decision.candidates {
                    if candidate.kind != "OriginalPath" {
                        println!("      {} rms={:.3}px confidence={:.2}% local={:.4}% reduction={:.1}% {}", candidate.kind, candidate.fit_rms_px, candidate.confidence * 100.0, candidate.local_fidelity.unwrap_or(0.0), candidate.complexity_reduction * 100.0, candidate.reason);
                    }
                }
            }
        }
        if let Some(simplification) = &traced.simplification {
            println!("  Simplify:   paths={} accepted={} nodes={}->{} commands={}->{} topology={:.3}ms fit={:.3}ms geometry={:.3}ms raster={:.3}ms",
                simplification.paths_evaluated, simplification.paths_simplified,
                simplification.before_nodes, simplification.after_nodes,
                simplification.before_commands, simplification.after_commands,
                simplification.topology_analysis_time_ms, simplification.fitting_time_ms,
                simplification.geometric_checks_time_ms, simplification.raster_validation_time_ms);
            for decision in &simplification.diagnostics {
                println!(
                    "    {}: {} (subpaths={} anchors={}->{})",
                    decision.shape_id,
                    decision.reason,
                    decision.before.subpaths,
                    decision.before.anchors,
                    decision.after.anchors
                );
                for subpath in &decision.subpaths {
                    println!(
                        "      subpath {} {:?} {} {}->{} rms={:?} max={:?}: {}",
                        subpath.index,
                        subpath.role,
                        subpath.status,
                        subpath.before_anchors,
                        subpath.after_anchors,
                        subpath.fit_rms_px,
                        subpath.max_error_px,
                        subpath.reason
                    );
                }
            }
        }
        if let Some(appearance) = &traced.appearance {
            println!("  Appearance: opacity={} strokes={} fills={}->{} strokes={}->{} colors={}->{} alpha={:.3}ms stroke={:.3}ms centerline={:.3}ms raster={:.3}ms",
                appearance.opacity_fills_reconstructed, appearance.strokes_reconstructed,
                appearance.before_fill_count, appearance.after_fill_count, appearance.before_stroke_count,
                appearance.after_stroke_count, appearance.before_color_count, appearance.after_color_count,
                appearance.alpha_analysis_time_ms, appearance.stroke_geometry_analysis_time_ms,
                appearance.centerline_fitting_time_ms, appearance.raster_validation_time_ms);
            for decision in &appearance.diagnostics {
                println!("    {}: alpha={} {:.1}% opacity={:?} stroke={:?} width={:?}px local={:?} {} / {}",
                    decision.shape_id, decision.alpha_class, decision.alpha_confidence*100.0,
                    decision.inferred_opacity, decision.stroke_kind, decision.stroke_width_px,
                    decision.local_fidelity_delta, decision.alpha_decision, decision.stroke_decision);
            }
        }
        if let Some(compositing) = &traced.compositing {
            println!("  Composite:  groups={} accepted={} graph={:.3}ms evidence={:.3}ms solve={:.3}ms raster={:.3}ms cache_hits={} skip={:?}",
                compositing.groups_evaluated, compositing.groups_reconstructed,
                compositing.overlap_graph_time_ms, compositing.evidence_analysis_time_ms,
                compositing.candidate_solving_time_ms, compositing.raster_validation_time_ms,
                compositing.cache_hits, compositing.skip_reason);
            for group in &compositing.diagnostics {
                println!(
                    "    group {} {:?}: {} overlap={} agreement={:.2}% global={:.4}->{:.4}",
                    group.group_id,
                    group.shape_ids,
                    group.reason,
                    group.overlap_pixels,
                    group.overlap_agreement * 100.0,
                    group.global_fidelity_before,
                    group.global_fidelity_after
                );
            }
        }
        if let Some(pretrace) = &traced.pretrace {
            println!("  Pretrace:   eligible={} accepted={} layers={} background={:.3}ms inversion={:.3}ms pseudo={:.3}ms segmentation={:.3}ms edges={:.3}ms geometry={:.3}ms alternate={:.3}ms validation={:.3}ms overlap_iou={:.2}% paint={:.2}% fidelity={:.4}->{:.4} {}",
                pretrace.eligible, pretrace.accepted, pretrace.layers.len(),
                pretrace.background_analysis_time_ms, pretrace.inversion_time_ms,
                pretrace.pseudo_alpha_time_ms,
                pretrace.segmentation_time_ms, pretrace.edge_analysis_time_ms,
                pretrace.geometry_hypothesis_time_ms, pretrace.alternate_trace_time_ms,
                pretrace.validation_time_ms, pretrace.overlap_iou * 100.0,
                pretrace.paint_agreement * 100.0, pretrace.vtracer_fidelity,
                pretrace.layer_fidelity, pretrace.reason);
            if let Some(background) = &pretrace.background {
                println!("    background: {} confidence={:.2}% border={:.2}% coverage={:.2}% connected={:.2}% variance={:.5} source={}",
                    background.color, background.confidence * 100.0, background.border_ratio * 100.0,
                    background.coverage_ratio * 100.0, background.connected_ratio * 100.0,
                    background.variance, background.source);
            }
            for inversion in &pretrace.inversion {
                println!("    inversion {}: {} -> {} opacity={:.4} residual={:.5} channels={:.5} confidence={:.2}% {}",
                    inversion.layer, inversion.observed_composite, inversion.foreground,
                    inversion.object_opacity, inversion.residual, inversion.channel_alpha_disagreement,
                    inversion.confidence * 100.0, inversion.condition);
            }
            for layer in &pretrace.layers {
                println!("    {}: {} {} opacity={:.3} observed={:.1}% extrapolated={:.1}% rms={:.3}px confidence={:.1}%",
                    layer.id, layer.primitive, layer.estimated_color, layer.estimated_opacity,
                    layer.observed_boundary_ratio * 100.0, layer.extrapolated_boundary_ratio * 100.0,
                    layer.fit_rms_px, layer.geometry_confidence * 100.0);
            }
        }
        if let Some(structure) = &traced.structure {
            println!("  Structure: candidates={} accepted={} mirrors={} repeats={} radii={} dimensions={} alignments={} spacing={} rotations={} discovery={:.3}ms matching={:.3}ms fitting={:.3}ms raster={:.3}ms",
                structure.candidates_evaluated, structure.relations_accepted, structure.mirror_groups,
                structure.repeated_groups, structure.shared_radii, structure.shared_dimensions,
                structure.alignments, structure.equal_spacing_groups, structure.rotational_groups,
                structure.discovery_time_ms, structure.geometry_matching_time_ms,
                structure.joint_fitting_time_ms, structure.raster_validation_time_ms);
            for relation in &structure.relations {
                println!(
                    "    {} {:?}: {} confidence={:.2}% rms={:.3}px raster={:+.4}",
                    relation.kind,
                    relation.member_shapes,
                    if relation.accepted {
                        "ACCEPT"
                    } else {
                        "RETAIN"
                    },
                    relation.confidence * 100.0,
                    relation.geometric_error,
                    relation.raster_delta
                );
            }
        }
        if let Some(lowres) = &traced.low_resolution {
            println!("  Low-res: eligible={} accepted={} raster={}x{} apparent={}x{} scale={}x class={} confidence={:.2}% primitives={} fidelity={:.4}->{:.4} classify={:.3}ms grid={:.3}ms edges={:.3}ms fit={:.3}ms mask={:.3}ms validation={:.3}ms {}",
                lowres.eligible, lowres.accepted, lowres.raster_width, lowres.raster_height,
                lowres.apparent_width, lowres.apparent_height, lowres.apparent_pixel_scale,
                lowres.degradation_class, lowres.confidence * 100.0, lowres.primitives.len(),
                lowres.baseline_fidelity, lowres.candidate_fidelity, lowres.classification_time_ms,
                lowres.source_grid_time_ms, lowres.edge_extraction_time_ms,
                lowres.primitive_fitting_time_ms, lowres.mask_tracing_time_ms,
                lowres.validation_time_ms, lowres.reason);
        }
        if fixture.slug.starts_with("composite-") || fixture.slug == "alpha-overlap-circles" {
            benchmark_known_geometry(&reference_document, &source.pixels, fixture.slug)?;
        }
        if fixture.slug == "structure-flagship-lowres" {
            benchmark_known_structure(&reference_document, &source.pixels)?;
        }
        println!(
            "  Errors:     perceptual={:.6} alpha={:.6} edge={:.6} pixel_mae={:.6}",
            traced.validation.perceptual_color_error,
            traced.validation.alpha_error,
            traced.validation.edge_error,
            traced.validation.mean_absolute_pixel_error
        );
        println!(
            "  Delta:      fidelity={:+.4}% nodes={:+} svg={:+}B\n",
            traced.validation.raster_fidelity - reference.raster_fidelity,
            traced.node_count as isize - reference_stats.node_count as isize,
            traced.svg_bytes as isize - reference_svg.len() as isize
        );
    }
    if filters.is_empty()
        || filters
            .iter()
            .any(|filter| "lowres-native-32".contains(filter))
    {
        benchmark_native_lowres(&fixture_dir)?;
    }
    if filters.is_empty()
        || filters
            .iter()
            .any(|filter| "lowres-freeform-native-32".contains(filter))
    {
        benchmark_native_freeform(&fixture_dir)?;
    }
    Ok(())
}

fn benchmark_native_freeform(fixture_dir: &std::path::Path) -> Result<(), String> {
    benchmark_one_freeform(fixture_dir, "flagship", "lowres-freeform-flagship.svg", 32)?;
    benchmark_one_freeform(fixture_dir, "leaf", "lowres-freeform-leaf.svg", 24)
}

fn benchmark_one_freeform(
    fixture_dir: &std::path::Path,
    name: &str,
    file: &str,
    size: u32,
) -> Result<(), String> {
    let svg = fs::read_to_string(fixture_dir.join(file)).map_err(|e| e.to_string())?;
    let source = render_svg(&svg, size, size)?;
    let png = encode_png(&source.pixels, size, size)?;
    let request = VectorizationRequest {
        filename: format!("lowres-freeform-{name}-{size}.png"),
        bytes: png,
        options: VectorizationOptions {
            mode: ProcessingMode::Balanced,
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
    };
    let before = vectorize_without_semantics(request.clone())?;
    let after = vectorize(request)?;
    let low = after
        .low_resolution
        .as_ref()
        .ok_or("missing low-resolution freeform diagnostics")?;
    println!(
        "Native low-res freeform {name} {size}x{size}: fidelity={:.4}->{:.4}% competition={:.4}->{:.4}% edge={:.6}->{:.6} shapes={}->{} paths={}->{} nodes={}->{} commands={}->{} svg={}B->{}B class={} confidence={:.2}% accepted={} mask={:.3}ms validation={:.3}ms total={}ms",
        before.validation.raster_fidelity,
        after.validation.raster_fidelity,
        low.baseline_fidelity,
        low.candidate_fidelity,
        before.validation.edge_error,
        after.validation.edge_error,
        before.shape_count,
        after.shape_count,
        before.primitive_types.get("Path").copied().unwrap_or(0),
        after.primitive_types.get("Path").copied().unwrap_or(0),
        before.node_count,
        after.node_count,
        before.path_command_count,
        after.path_command_count,
        before.svg_bytes,
        after.svg_bytes,
        low.degradation_class,
        low.confidence * 100.0,
        low.accepted,
        low.mask_tracing_time_ms,
        low.validation_time_ms,
        after.processing_time_ms
    );
    for freeform in &low.freeforms {
        println!(
            "  {}: pixels={} scale={}x topology={} component(s)/{} hole(s) stable={:.2}% corners={} cusps={} boundary rms={:.3}px max={:.3}px nodes={}->{} accepted={} {}",
            freeform.shape_id,
            freeform.source_pixels,
            freeform.analytical_scale,
            freeform.components,
            freeform.holes,
            freeform.feature_stability * 100.0,
            freeform.corners_protected,
            freeform.cusps_protected,
            freeform.boundary_rms_px,
            freeform.maximum_deviation_px,
            freeform.original_nodes,
            freeform.stabilized_nodes,
            freeform.accepted,
            freeform.reason
        );
        println!(
            "    coverage={:.3}ms distance={:.3}ms contour={:.3}ms stabilize={:.3}ms raster={:.3}ms trace={:.3}ms simplify={:.3}ms persistence={:.3}ms {}",
            freeform.coverage_time_ms, freeform.distance_field_time_ms,
            freeform.contour_time_ms, freeform.contour_stabilization_time_ms,
            freeform.mask_rasterization_time_ms, freeform.geometry_trace_time_ms,
            freeform.simplification_time_ms, freeform.persistence_time_ms,
            freeform.simplification_reason
        );
    }
    Ok(())
}

fn benchmark_native_lowres(fixture_dir: &std::path::Path) -> Result<(), String> {
    let svg =
        fs::read_to_string(fixture_dir.join("lowres-flagship.svg")).map_err(|e| e.to_string())?;
    let source = render_svg(&svg, 32, 32)?;
    let png = encode_png(&source.pixels, 32, 32)?;
    let request = VectorizationRequest {
        filename: "lowres-native-32.png".into(),
        bytes: png,
        options: VectorizationOptions {
            mode: ProcessingMode::Balanced,
            preset: Preset::Logo,
            color_precision: 8,
            filter_speckle: 2,
            path_precision: 3,
            corner_threshold: 60,
            length_threshold: 2.0,
            splice_threshold: 45,
            hierarchical: true,
            background: Default::default(),
            structure: Default::default(),
        },
    };
    let before = vectorize_without_semantics(request.clone())?;
    let after = vectorize(request)?;
    let low = after
        .low_resolution
        .as_ref()
        .ok_or("missing low-resolution diagnostics")?;
    println!("Native low-res flagship 32x32: fidelity={:.4}->{:.4}% lowres={:.4}->{:.4}% shapes={}->{} paths={}->{} primitives={} nodes={}->{} svg={}B->{}B class={} confidence={:.2}% accepted={} analysis={:.3}ms validation={:.3}ms total={}ms",
        before.validation.raster_fidelity,after.validation.raster_fidelity,low.baseline_fidelity,low.candidate_fidelity,before.shape_count,after.shape_count,
        before.primitive_types.get("Path").copied().unwrap_or(0),after.primitive_types.get("Path").copied().unwrap_or(0),
        after.shape_count-after.primitive_types.get("Path").copied().unwrap_or(0),before.node_count,after.node_count,
        before.svg_bytes,after.svg_bytes,low.degradation_class,low.confidence*100.0,low.accepted,
        low.classification_time_ms+low.source_grid_time_ms+low.edge_extraction_time_ms+low.primitive_fitting_time_ms,
        low.validation_time_ms,after.processing_time_ms);
    Ok(())
}

fn benchmark_known_structure(reference: &VectorDocument, source: &[u8]) -> Result<(), String> {
    let mut observed = reference.clone();
    for (index, shape) in observed.shapes.iter_mut().enumerate() {
        match &mut shape.geometry {
            vectorlab_lib::svg::scene::Geometry::Circle { cx, cy, radius } if *radius > 5.0 => {
                *radius += [-0.18, 0.14, 0.07][index % 3];
                *cy += [-0.16, 0.12, 0.04][index % 3];
            }
            vectorlab_lib::svg::scene::Geometry::RoundedRect {
                x, width, rx, ry, ..
            } => {
                let delta = if *x < 64.0 { -0.16 } else { 0.19 };
                *width += delta;
                *rx += delta * 0.25;
                *ry += delta * 0.25;
            }
            _ => {}
        }
    }
    let before_svg = observed.to_svg(SvgSerializationOptions::default());
    let before = compare_rgba(
        source,
        &render_svg(&before_svg, 128, 128)?.pixels,
        128,
        128,
        FidelityWeights::default(),
    )?;
    let controls = Default::default();
    let summary = reconstruct_structure(
        &mut observed,
        source,
        128,
        128,
        StructureConfig::for_options(&Preset::Logo, &ProcessingMode::Balanced, &controls),
    )?;
    let after_svg = observed.to_svg(SvgSerializationOptions::default());
    let after = compare_rgba(
        source,
        &render_svg(&after_svg, 128, 128)?.pixels,
        128,
        128,
        FidelityWeights::default(),
    )?;
    println!("  Controlled structure: fidelity={:.4}->{:.4}% svg={}B->{}B accepted={} mirrors={} radii={} dimensions={} alignments={} spacing={} rotations={} discovery={:.3}ms matching={:.3}ms fitting={:.3}ms raster={:.3}ms",
        before.raster_fidelity, after.raster_fidelity, before_svg.len(), after_svg.len(),
        summary.relations_accepted, summary.mirror_groups, summary.shared_radii,
        summary.shared_dimensions, summary.alignments, summary.equal_spacing_groups,
        summary.rotational_groups, summary.discovery_time_ms, summary.geometry_matching_time_ms,
        summary.joint_fitting_time_ms, summary.raster_validation_time_ms);
    for relation in summary
        .relations
        .iter()
        .filter(|relation| relation.accepted)
    {
        println!(
            "    recovered {} {:?}: confidence={:.2}% rms={:.3}px raster={:+.4}",
            relation.kind,
            relation.member_shapes,
            relation.confidence * 100.0,
            relation.geometric_error,
            relation.raster_delta
        );
    }
    Ok(())
}

fn benchmark_known_geometry(
    reference: &VectorDocument,
    source: &[u8],
    slug: &str,
) -> Result<(), String> {
    let transparent_canvas = source.chunks_exact(4).take(128).all(|pixel| pixel[3] <= 4);
    let mut seed = reference.clone();
    for shape in &mut seed.shapes {
        if shape.fill.opacity < 0.999 {
            shape.fill.paint = Paint::Color("#555555".into());
            if transparent_canvas {
                shape.fill.opacity = 1.0;
            }
        }
        if let Some(stroke) = &mut shape.stroke {
            if stroke.opacity < 0.999 {
                stroke.paint = Paint::Color("#555555".into());
                if transparent_canvas {
                    stroke.opacity = 1.0;
                }
            }
        }
    }
    let before_svg = seed.to_svg(SvgSerializationOptions::default());
    let before_raster = render_svg(&before_svg, 128, 128)?;
    let before = compare_rgba(
        source,
        &before_raster.pixels,
        128,
        128,
        FidelityWeights::default(),
    )?;
    let summary = reconstruct_compositing(
        &mut seed,
        source,
        128,
        128,
        CompositingConfig::for_mode(&ProcessingMode::Balanced),
    )?;
    let after_svg = seed.to_svg(SvgSerializationOptions::default());
    let after_raster = render_svg(&after_svg, 128, 128)?;
    let after = compare_rgba(
        source,
        &after_raster.pixels,
        128,
        128,
        FidelityWeights::default(),
    )?;
    println!("  Known geometry ({slug}): fidelity={:.4}->{:.4}% perceptual={:.6}->{:.6} alpha={:.6}->{:.6} edge={:.6}->{:.6} svg={}B->{}B groups={}/{} graph={:.3}ms evidence={:.3}ms solve={:.3}ms raster={:.3}ms",
        before.raster_fidelity, after.raster_fidelity,
        before.perceptual_color_error, after.perceptual_color_error,
        before.alpha_error, after.alpha_error, before.edge_error, after.edge_error,
        before_svg.len(), after_svg.len(), summary.groups_reconstructed,
        summary.groups_evaluated, summary.overlap_graph_time_ms,
        summary.evidence_analysis_time_ms, summary.candidate_solving_time_ms,
        summary.raster_validation_time_ms);
    for group in &summary.diagnostics {
        println!("    known group {} accepted={} overlap={} perceptual={:.6}->{:.6} alpha={:.6}->{:.6} order={:?}->{:?}",
            group.group_id, group.accepted, group.overlap_pixels,
            group.overlap_perceptual_before, group.overlap_perceptual_after,
            group.overlap_alpha_before, group.overlap_alpha_after,
            group.original_order, group.final_order);
        for layer in &group.layers {
            println!(
                "      {} {} opacity={:.6} exclusive={:.2}% confidence={:.2}%",
                layer.shape_id,
                layer.color,
                layer.opacity,
                layer.exclusive_area_ratio * 100.0,
                layer.confidence * 100.0
            );
        }
    }
    Ok(())
}

fn low_resolution_noise(source: &[u8], width: usize, height: usize) -> Vec<u8> {
    let mut result = source.to_vec();
    for block_y in (0..height).step_by(4) {
        for block_x in (0..width).step_by(4) {
            let mut sums = [0u32; 4];
            let mut count = 0u32;
            for y in block_y..(block_y + 4).min(height) {
                for x in block_x..(block_x + 4).min(width) {
                    let index = (y * width + x) * 4;
                    for channel in 0..4 {
                        sums[channel] += u32::from(source[index + channel]);
                    }
                    count += 1;
                }
            }
            for y in block_y..(block_y + 4).min(height) {
                for x in block_x..(block_x + 4).min(width) {
                    let index = (y * width + x) * 4;
                    let noise = ((x * 17 + y * 29) % 5) as i16 - 2;
                    for channel in 0..4 {
                        result[index + channel] =
                            ((sums[channel] / count) as i16 + noise).clamp(0, 255) as u8;
                    }
                }
            }
        }
    }
    result
}

fn nearest_upscale(source: &[u8], width: usize, height: usize, scale: usize) -> Vec<u8> {
    let mut output = vec![0; width * scale * height * scale * 4];
    for y in 0..height * scale {
        for x in 0..width * scale {
            let from = ((y / scale) * width + x / scale) * 4;
            let to = (y * width * scale + x) * 4;
            output[to..to + 4].copy_from_slice(&source[from..from + 4]);
        }
    }
    output
}

fn add_jpeg_like_quantization(pixels: &mut [u8], width: usize) {
    for (index, pixel) in pixels.chunks_exact_mut(4).enumerate() {
        let block_bias = (((index % width) / 8 + (index / width) / 8) % 3) as i16 - 1;
        for channel in &mut pixel[..3] {
            *channel = (((i16::from(*channel) + block_bias * 2).clamp(0, 255) / 8) * 8) as u8;
        }
    }
}

fn contaminate_with_white_matte(pixels: &mut [u8]) {
    for pixel in pixels.chunks_exact_mut(4) {
        let alpha = f64::from(pixel[3]) / 255.0;
        if alpha > 0.0 && alpha < 1.0 {
            for channel in &mut pixel[..3] {
                *channel = (alpha * f64::from(*channel) + (1.0 - alpha) * 255.0).round() as u8;
            }
        }
    }
}

fn encode_png(rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
    let mut output = Vec::new();
    PngEncoder::new(&mut output)
        .write_image(rgba, width, height, ExtendedColorType::Rgba8)
        .map_err(|error| error.to_string())?;
    Ok(output)
}
