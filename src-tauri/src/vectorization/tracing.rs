use crate::timing::Instant;
use std::collections::HashSet;

use image::GenericImageView;
use vtracer::{ColorImage, Config, Hierarchical, Preset as VTracerPreset};

use super::{
    Preset, ProcessingMode, TransparencySafetyDiagnostics, VectorizationRequest,
    VectorizationResult,
};
use crate::{
    adaptive::{refine_max_precision_with_context, AdaptiveContext},
    appearance::{
        compositing::{reconstruct_compositing, CompositingConfig},
        reconstruct_appearance, AppearanceConfig,
    },
    lowres::{analyze_low_resolution, compete_with_vtracer as compete_lowres, LowResConfig},
    pretrace::{analyze_with_background as analyze_pretrace, compete_with_vtracer},
    semantic::{reconstruct_semantic_geometry, SemanticGeometryConfig},
    simplify::{simplify_paths, BezierSimplificationConfig},
    structure::{reconstruct_structure, StructureConfig},
    svg::{
        scene::{Paint, SvgSerializationOptions, VectorDocument, VectorShape},
        validation::validate_svg,
    },
    validation::{render_svg, validate_cached, ValidationOptions},
};

const MAX_INPUT_BYTES: usize = 64 * 1024 * 1024;
const MAX_PIXELS: u64 = 64_000_000;

pub fn trace(
    request: VectorizationRequest,
    semantic_reconstruction: bool,
    freeform_simplification: bool,
    appearance_reconstruction: bool,
    compositing_reconstruction: bool,
    pretrace_reconstruction: bool,
) -> Result<VectorizationResult, String> {
    let started = Instant::now();
    if request.bytes.is_empty() || request.bytes.len() > MAX_INPUT_BYTES {
        return Err("Image is empty or exceeds the 64 MB input limit".into());
    }

    let decoded = image::load_from_memory(&request.bytes)
        .map_err(|error| format!("Could not decode {}: {error}", request.filename))?;
    let (width, height) = decoded.dimensions();
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err("Image dimensions exceed the current 64 megapixel safety limit".into());
    }

    let source_rgba = decoded.into_rgba8();
    // Max Precision starts from the proven Balanced reconstruction policy and
    // spends its additional budget on validated adaptive alternatives.  This
    // avoids treating denser initial traces as inherently more precise.
    let pipeline_mode = if matches!(request.options.mode, ProcessingMode::MaxPrecision) {
        ProcessingMode::Balanced
    } else {
        request.options.mode.clone()
    };
    let lowres_analysis = if pretrace_reconstruction {
        Some(analyze_low_resolution(
            source_rgba.as_raw(),
            width,
            height,
            LowResConfig::for_options(&pipeline_mode, &request.options.preset),
        )?)
    } else {
        None
    };
    let pretrace_analysis = if pretrace_reconstruction {
        Some(analyze_pretrace(
            source_rgba.as_raw(),
            width,
            height,
            &pipeline_mode,
            &format!("{:?}", request.options),
            &request.options.background,
        )?)
    } else {
        None
    };
    let has_transparency = source_rgba.pixels().any(|pixel| pixel[3] < 255);
    let sentinel = if has_transparency {
        choose_transparency_sentinel(source_rgba.as_raw())
    } else {
        None
    };
    let evidence = if has_transparency {
        TransparentTraceEvidence::build(source_rgba.as_raw(), width, height, sentinel)
    } else {
        None
    };
    let mut rgba = source_rgba.clone();
    if let Some([r, g, b]) = sentinel {
        for pixel in rgba.pixels_mut() {
            if pixel[3] < 16 {
                *pixel = image::Rgba([r, g, b, 255]);
            } else if pixel[3] < 255 {
                let alpha = f32::from(pixel[3]) / 255.0;
                pixel[0] =
                    (f32::from(pixel[0]) * alpha + f32::from(r) * (1.0 - alpha)).round() as u8;
                pixel[1] =
                    (f32::from(pixel[1]) * alpha + f32::from(g) * (1.0 - alpha)).round() as u8;
                pixel[2] =
                    (f32::from(pixel[2]) * alpha + f32::from(b) * (1.0 - alpha)).round() as u8;
                pixel[3] = 255;
            }
        }
    }
    let is_transparent_lowres_monochrome =
        has_transparency && width.max(height) <= 32 && is_monochrome_source(source_rgba.as_raw());
    let detected_preset = if is_transparent_lowres_monochrome {
        Preset::LineArt
    } else {
        classify_image(rgba.as_raw(), width, height, has_transparency)
    };
    let selected_preset = match request.options.preset {
        Preset::Auto => detected_preset.clone(),
        ref preset => preset.clone(),
    };
    let mut config = Config::from_preset(match selected_preset {
        Preset::LineArt => VTracerPreset::Bw,
        Preset::Detailed => VTracerPreset::Photo,
        _ => VTracerPreset::Poster,
    });
    config.color_precision = request.options.color_precision.clamp(1, 8);
    config.filter_speckle = request.options.filter_speckle;
    config.path_precision = Some(request.options.path_precision.min(6));
    config.corner_threshold = request.options.corner_threshold.clamp(0, 180);
    config.length_threshold = request.options.length_threshold.clamp(0.25, 32.0);
    config.splice_threshold = request.options.splice_threshold.clamp(0, 180);
    // A removed transparency-sentinel layer cannot safely expose stacked color
    // underlays. Cutout mode keeps every retained transparent-image region local.
    config.hierarchical = if has_transparency {
        Hierarchical::Cutout
    } else if request.options.hierarchical {
        Hierarchical::Stacked
    } else {
        Hierarchical::Cutout
    };
    match pipeline_mode {
        ProcessingMode::Fast => {
            config.max_iterations = config.max_iterations.min(4);
            config.length_threshold = config.length_threshold.max(6.0);
        }
        ProcessingMode::Balanced => {
            config.max_iterations = config.max_iterations.clamp(6, 12);
        }
        ProcessingMode::MaxPrecision => {
            config.max_iterations = config.max_iterations.max(16).min(24);
            config.length_threshold = config.length_threshold.min(2.5);
        }
    }

    let input = ColorImage {
        pixels: rgba.into_raw(),
        width: width as usize,
        height: height as usize,
    };
    let tracing_started = Instant::now();
    let traced = vtracer::convert(input, config)?;
    let tracing_time_ms = tracing_started.elapsed().as_millis();
    let raw_svg = traced.to_string();
    let parsing_started = Instant::now();
    let mut document = VectorDocument::from_svg(&raw_svg)?;
    let (sentinel_derived_regions, rejected_background_regions) = if let Some(evidence) = &evidence
    {
        remove_transparency_background(&mut document, evidence, width, height)
    } else {
        (0, 0)
    };
    if document.shapes.is_empty() {
        return Err("Tracing produced no visible vector geometry".into());
    }
    for shape in &mut document.shapes {
        shape.metadata.source = "vtracer".into();
    }
    let scene_parsing_time_ms = parsing_started.elapsed().as_millis();
    let low_resolution = if let Some(analysis) = lowres_analysis {
        let baseline = document.clone();
        let (chosen, mut summary) =
            compete_lowres(analysis, &document, source_rgba.as_raw(), width, height)?;
        if summary.accepted
            && document_has_valid_geometry(&chosen)
            && candidate_preserves_transparency(&chosen, &evidence, width, height)
        {
            document = chosen;
        } else {
            document = baseline;
            if summary.accepted {
                summary.accepted = false;
                summary.reason =
                    "Rejected: candidate contained invalid geometry or transparency leakage".into();
            }
        }
        Some(summary)
    } else {
        None
    };
    let pretrace = if let Some(analysis) = pretrace_analysis {
        let baseline = document.clone();
        let (chosen, mut summary) = compete_with_vtracer(
            analysis,
            &document,
            source_rgba.as_raw(),
            width,
            height,
            &pipeline_mode,
        )?;
        if summary.accepted
            && document_has_valid_geometry(&chosen)
            && candidate_preserves_transparency(&chosen, &evidence, width, height)
        {
            document = chosen;
        } else {
            document = baseline;
            if summary.accepted {
                summary.accepted = false;
                summary.reason =
                    "Rejected: candidate contained invalid geometry or transparency leakage".into();
            }
        }
        Some(summary)
    } else {
        None
    };
    let semantic = if semantic_reconstruction {
        Some(reconstruct_semantic_geometry(
            &mut document,
            source_rgba.as_raw(),
            width,
            height,
            SemanticGeometryConfig::for_options(&selected_preset, &pipeline_mode),
        )?)
    } else {
        None
    };
    let simplification = if freeform_simplification {
        Some(simplify_paths(
            &mut document,
            source_rgba.as_raw(),
            width,
            height,
            BezierSimplificationConfig::for_mode(&pipeline_mode),
        )?)
    } else {
        None
    };
    let appearance = if appearance_reconstruction {
        Some(reconstruct_appearance(
            &mut document,
            source_rgba.as_raw(),
            width,
            height,
            AppearanceConfig::for_mode(&pipeline_mode),
        )?)
    } else {
        None
    };
    let has_composite_evidence = appearance.as_ref().is_some_and(|summary| {
        summary
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.alpha_class == "compositeAmbiguous")
    }) || document
        .shapes
        .iter()
        .filter(|shape| {
            shape.fill.opacity < 0.985
                || shape
                    .stroke
                    .as_ref()
                    .is_some_and(|stroke| stroke.opacity < 0.985)
        })
        .take(2)
        .count()
        >= 2;
    let compositing = if compositing_reconstruction && has_composite_evidence {
        Some(reconstruct_compositing(
            &mut document,
            source_rgba.as_raw(),
            width,
            height,
            CompositingConfig::for_mode(&pipeline_mode),
        )?)
    } else {
        None
    };
    let structure = if semantic_reconstruction {
        Some(reconstruct_structure(
            &mut document,
            source_rgba.as_raw(),
            width,
            height,
            StructureConfig::for_options(
                &selected_preset,
                &pipeline_mode,
                &request.options.structure,
            ),
        )?)
    } else {
        None
    };
    let balanced_candidate = document.clone();
    let mut adaptive_refinement = if semantic_reconstruction
        && matches!(request.options.mode, ProcessingMode::MaxPrecision)
    {
        Some(refine_max_precision_with_context(
            &mut document,
            source_rgba.as_raw(),
            width,
            height,
            &selected_preset,
            AdaptiveContext {
                structure: structure.as_ref(),
                low_resolution: low_resolution.as_ref(),
                compositing: compositing.as_ref(),
            },
        )?)
    } else {
        None
    };
    let max_selection_reason = if adaptive_refinement.is_some() {
        Some(select_max_candidate(
            &mut document,
            &balanced_candidate,
            source_rgba.as_raw(),
            width,
            height,
        )?)
    } else {
        None
    };
    if appearance_reconstruction {
        let _ = crate::appearance::gradient::reconstruct_gradients(
            &mut document,
            source_rgba.as_raw(),
            width,
            height,
            &request.options.mode,
        )?;
    }
    let serialization_started = Instant::now();
    let svg = document.to_svg(SvgSerializationOptions {
        precision: request.options.path_precision.min(6) as usize,
        pretty: true,
    });
    validate_svg(&svg)?;
    let serialization_time_ms = serialization_started.elapsed().as_millis();
    let statistics = document.statistics();
    let vectorization_time_ms = started.elapsed().as_millis();
    let validation = validate_cached(
        source_rgba.as_raw(),
        &svg,
        width,
        height,
        ValidationOptions::default(),
    )?;
    let mut warnings = Vec::new();
    if let Some(reason) = max_selection_reason {
        warnings.push(format!("Max Precision candidate selection: {reason}."));
        if reason.starts_with("balanced retained") {
            if let Some(summary) = &mut adaptive_refinement {
                summary.accepted_changes = 0;
                summary.final_fidelity = summary.initial_fidelity;
                summary.early_exit_reason = Some(reason.to_string());
            }
        }
    }
    if has_transparency
        && appearance
            .as_ref()
            .is_some_and(|summary| summary.opacity_fills_reconstructed == 0)
    {
        warnings.push("Transparency was preserved conservatively; ambiguous overlap or insufficient uniform-interior evidence prevented opacity reconstruction.".into());
    }
    if matches!(detected_preset, Preset::Detailed) {
        warnings.push("This image appears complex or photo-like; clean semantic vector reconstruction may require many shapes.".into());
    }
    if rejected_background_regions > 0 {
        warnings.push(format!("Transparency trace safety: removed {rejected_background_regions} sentinel background region(s)."));
    }
    let transparency_safety = evidence.as_ref().map(|ev| {
        let (leak_ratio, paint_agreement) = if sentinel_derived_regions > 0
            || is_transparent_lowres_monochrome
            || ev.stable_transparent_count == 0
        {
            compute_transparency_metrics(&document, ev, width, height)
        } else {
            (0.0, 1.0)
        };
        let stable_transparent_ratio = ev.stable_transparent_count as f64 / (width * height) as f64;
        let is_safe = leak_ratio <= 0.15;
        TransparencySafetyDiagnostics {
            source_transparency: true,
            stable_transparent_ratio,
            sentinel_derived_regions,
            rejected_background_regions,
            transparent_leak_ratio: leak_ratio,
            visible_paint_agreement: paint_agreement,
            decision: if is_safe {
                "SAFE".into()
            } else {
                "RETAIN BASELINE".into()
            },
            reason: if is_safe {
                None
            } else {
                Some("sentinel/foreground trace region merged".into())
            },
        }
    });

    Ok(VectorizationResult {
        svg_bytes: svg.len(),
        svg,
        width,
        height,
        shape_count: statistics.shape_count,
        node_count: statistics.node_count,
        color_count: statistics.color_count,
        fill_count: statistics.fill_count,
        stroke_count: statistics.stroke_count,
        has_opacity: statistics.has_opacity,
        path_command_count: statistics.path_command_count,
        primitive_types: statistics.primitive_types,
        vectorization_time_ms,
        tracing_time_ms,
        scene_parsing_time_ms,
        serialization_time_ms,
        processing_time_ms: started.elapsed().as_millis(),
        has_transparency,
        detected_preset,
        warnings,
        semantic,
        simplification,
        appearance,
        compositing,
        pretrace,
        structure,
        low_resolution,
        adaptive_refinement,
        transparency_safety,
        validation,
    })
}

fn document_has_valid_geometry(document: &VectorDocument) -> bool {
    !document.shapes.is_empty()
        && document.shapes.iter().all(|shape| {
            !matches!(&shape.geometry, crate::svg::scene::Geometry::Path(path) if path.commands.is_empty())
        })
}

const MAX_FIDELITY_EQUIVALENCE_BAND: f64 = 0.03;

fn select_max_candidate(
    refined: &mut VectorDocument,
    balanced: &VectorDocument,
    source: &[u8],
    width: u32,
    height: u32,
) -> Result<&'static str, String> {
    let serialization = SvgSerializationOptions {
        precision: 3,
        pretty: false,
    };
    let balanced_svg = balanced.to_svg(serialization);
    let refined_svg = refined.to_svg(serialization);
    if balanced_svg == refined_svg {
        return Ok("balanced retained; adaptive candidate was identical");
    }

    let validation_options = ValidationOptions {
        include_difference_maps: false,
        ..ValidationOptions::default()
    };
    let balanced_fidelity =
        validate_cached(source, &balanced_svg, width, height, validation_options)?.raster_fidelity;
    let refined_fidelity =
        validate_cached(source, &refined_svg, width, height, validation_options)?.raster_fidelity;
    let balanced_stats = balanced.statistics();
    let refined_stats = refined.statistics();

    if refined_stats.shape_count != balanced_stats.shape_count {
        *refined = balanced.clone();
        return Ok("balanced retained; adaptive candidate changed topology proxy");
    }
    if refined_fidelity + f64::EPSILON < balanced_fidelity {
        *refined = balanced.clone();
        return Ok("balanced retained; adaptive candidate reduced raster fidelity");
    }

    let gain = refined_fidelity - balanced_fidelity;
    if gain <= MAX_FIDELITY_EQUIVALENCE_BAND {
        let balanced_primitives = semantic_primitive_count(&balanced_stats.primitive_types);
        let refined_primitives = semantic_primitive_count(&refined_stats.primitive_types);
        let cleaner = refined_primitives > balanced_primitives
            || (refined_primitives == balanced_primitives
                && refined_stats.node_count < balanced_stats.node_count);
        if !cleaner {
            *refined = balanced.clone();
            return Ok("balanced retained; candidates were fidelity-equivalent and Balanced was no more complex");
        }
        return Ok(
            "adaptive candidate selected inside fidelity-equivalence band for cleaner semantics",
        );
    }

    Ok("adaptive candidate selected for meaningful raster-fidelity gain")
}

fn semantic_primitive_count(types: &std::collections::BTreeMap<String, usize>) -> usize {
    [
        "Circle",
        "Ellipse",
        "Rect",
        "RoundedRect",
        "Line",
        "Polygon",
        "Polyline",
    ]
    .into_iter()
    .map(|kind| types.get(kind).copied().unwrap_or(0))
    .sum()
}

fn choose_transparency_sentinel(pixels: &[u8]) -> Option<[u8; 3]> {
    let used: HashSet<[u8; 3]> = pixels
        .chunks_exact(4)
        .filter(|pixel| pixel[3] > 0)
        .map(|pixel| [pixel[0], pixel[1], pixel[2]])
        .collect();
    [
        [255, 0, 255],
        [0, 255, 1],
        [1, 0, 255],
        [255, 127, 0],
        [0, 255, 255],
    ]
    .into_iter()
    .find(|color| !used.contains(color))
}

#[derive(Debug, Clone)]
pub struct TransparentTraceEvidence {
    pub sentinel: [u8; 3],
    #[allow(dead_code)]
    pub source_has_transparency: bool,
    pub stable_transparent_mask: Vec<bool>,
    pub stable_transparent_count: usize,
    pub visible_source_mask: Vec<bool>,
    #[allow(dead_code)]
    pub visible_pixel_count: usize,
    pub visible_colors: HashSet<[u8; 3]>,
}

impl TransparentTraceEvidence {
    pub fn build(
        source: &[u8],
        width: u32,
        height: u32,
        sentinel: Option<[u8; 3]>,
    ) -> Option<Self> {
        let sentinel = sentinel?;
        let w = width as usize;
        let h = height as usize;
        let total = w * h;
        if total == 0 {
            return None;
        }

        let mut visible_source_mask = vec![false; total];
        let mut visible_colors = HashSet::new();
        let mut visible_pixel_count = 0;

        for (i, pixel) in source.chunks_exact(4).enumerate() {
            if pixel[3] >= 16 {
                visible_source_mask[i] = true;
                visible_pixel_count += 1;
                visible_colors.insert([pixel[0], pixel[1], pixel[2]]);
            }
        }

        let mut stable_transparent_mask = vec![false; total];
        let mut stable_transparent_count = 0;

        for y in 0..h {
            for x in 0..w {
                let idx = y * w + x;
                let alpha = source[idx * 4 + 3];
                if alpha <= 16 {
                    let mut is_stable = true;
                    if x > 0 && source[(idx - 1) * 4 + 3] > 32 {
                        is_stable = false;
                    }
                    if x + 1 < w && source[(idx + 1) * 4 + 3] > 32 {
                        is_stable = false;
                    }
                    if y > 0 && source[(idx - w) * 4 + 3] > 32 {
                        is_stable = false;
                    }
                    if y + 1 < h && source[(idx + w) * 4 + 3] > 32 {
                        is_stable = false;
                    }
                    if is_stable {
                        stable_transparent_mask[idx] = true;
                        stable_transparent_count += 1;
                    }
                }
            }
        }

        Some(Self {
            sentinel,
            source_has_transparency: true,
            stable_transparent_mask,
            stable_transparent_count,
            visible_source_mask,
            visible_pixel_count,
            visible_colors,
        })
    }
}

fn is_monochrome_source(pixels: &[u8]) -> bool {
    let mut visible = 0usize;
    let mut grayscale = 0usize;
    for pixel in pixels.chunks_exact(4) {
        if pixel[3] < 16 {
            continue;
        }
        visible += 1;
        if pixel[0].abs_diff(pixel[1]) < 10 && pixel[1].abs_diff(pixel[2]) < 10 {
            grayscale += 1;
        }
    }
    visible > 0 && (grayscale as f32 / visible as f32) > 0.94
}

fn parse_hex_color(color: &str) -> Option<[u8; 3]> {
    let hex = color
        .trim()
        .strip_prefix('#')
        .filter(|hex| hex.len() == 6)?;
    let value = u32::from_str_radix(hex, 16).ok()?;
    Some([
        ((value >> 16) & 0xff) as u8,
        ((value >> 8) & 0xff) as u8,
        (value & 0xff) as u8,
    ])
}

fn manhattan_rgb(a: [u8; 3], b: [u8; 3]) -> u16 {
    u16::from(a[0].abs_diff(b[0])) + u16::from(a[1].abs_diff(b[1])) + u16::from(a[2].abs_diff(b[2]))
}

fn render_single_shape(
    shape: &VectorShape,
    doc_width: f64,
    doc_height: f64,
    view_box: &crate::svg::scene::ViewBox,
    target_w: u32,
    target_h: u32,
) -> Result<Vec<u8>, String> {
    let single_doc = VectorDocument {
        width: doc_width,
        height: doc_height,
        view_box: view_box.clone(),
        shapes: vec![shape.clone()],
    };
    let svg = single_doc.to_svg(SvgSerializationOptions {
        precision: 2,
        pretty: false,
    });
    let rendered = render_svg(&svg, target_w, target_h)?;
    Ok(rendered.pixels)
}

fn remove_transparency_background(
    document: &mut VectorDocument,
    evidence: &TransparentTraceEvidence,
    target_w: u32,
    target_h: u32,
) -> (usize, usize) {
    let mut sentinel_derived_count = 0;
    let mut rejected_count = 0;

    let doc_width = document.width;
    let doc_height = document.height;
    let view_box = document.view_box.clone();

    let mut retained = Vec::with_capacity(document.shapes.len());

    for shape in &document.shapes {
        let shape_color = match &shape.fill.paint {
            Paint::Color(c) => parse_hex_color(c),
            Paint::LinearGradient(_) | Paint::RadialGradient(_) | Paint::None => None,
        };

        let is_candidate = match shape_color {
            Some(rgb) => manhattan_rgb(rgb, evidence.sentinel) <= 25,
            None => false,
        };

        if !is_candidate || evidence.stable_transparent_count == 0 {
            retained.push(shape.clone());
            continue;
        }

        if let Ok(pixels) =
            render_single_shape(shape, doc_width, doc_height, &view_box, target_w, target_h)
        {
            let mut transparent_support = 0usize;
            let mut visible_support = 0usize;
            let mut shape_pixels = 0usize;

            for (i, p) in pixels.chunks_exact(4).enumerate() {
                if p[3] > 32 {
                    shape_pixels += 1;
                    if evidence
                        .stable_transparent_mask
                        .get(i)
                        .copied()
                        .unwrap_or(false)
                    {
                        transparent_support += 1;
                    }
                    if evidence
                        .visible_source_mask
                        .get(i)
                        .copied()
                        .unwrap_or(false)
                    {
                        visible_support += 1;
                    }
                }
            }

            let shape_transparent_ratio = transparent_support as f64 / shape_pixels.max(1) as f64;
            let canvas_transparent_ratio =
                transparent_support as f64 / evidence.stable_transparent_count as f64;
            let visible_support_ratio = visible_support as f64 / shape_pixels.max(1) as f64;

            let rgb = shape_color.unwrap();
            let dist_sentinel = manhattan_rgb(rgb, evidence.sentinel);
            let in_visible_source = evidence
                .visible_colors
                .iter()
                .any(|&c| manhattan_rgb(c, rgb) <= 12);

            // Sentinel collision safety (Rule 23):
            // If the color matches sentinel, but it has strong visible source support and low transparent coverage,
            // it is legitimate foreground geometry and must be retained!
            if in_visible_source && visible_support_ratio > 0.40 && shape_transparent_ratio < 0.25 {
                retained.push(shape.clone());
                continue;
            }

            // High-confidence sentinel background / hole scaffolding:
            // 1. Color is near sentinel (dist_sentinel <= 12):
            //    It represents background or hole scaffolding if shape_transparent_ratio > 0.40 or visible_support_ratio < 0.25.
            // 2. Color is not in visible source:
            //    It represents background or artifact scaffolding if (shape_transparent_ratio > 0.50 || canvas_transparent_ratio > 0.30) and visible_support_ratio < 0.20.
            let near_sentinel = dist_sentinel <= 12;
            let is_background = (near_sentinel
                && (shape_transparent_ratio > 0.40 || visible_support_ratio < 0.25))
                || (!in_visible_source
                    && (shape_transparent_ratio > 0.50 || canvas_transparent_ratio > 0.30)
                    && visible_support_ratio < 0.20);

            if is_background {
                sentinel_derived_count += 1;
                rejected_count += 1;
                continue; // Drop background shape
            }
        }

        retained.push(shape.clone());
    }

    // Full-canvas hard safety (Section 10 & 15):
    // For transparent source artwork: an opaque full-canvas background shape generally
    // cannot be correct if the source contains stable alpha-zero pixels.
    if retained.len() == 1 && evidence.stable_transparent_count > 0 {
        let single_shape = &retained[0];
        if let Ok(pixels) = render_single_shape(
            single_shape,
            doc_width,
            doc_height,
            &view_box,
            target_w,
            target_h,
        ) {
            let transparent_support = pixels
                .chunks_exact(4)
                .enumerate()
                .filter(|(i, p)| {
                    p[3] > 32
                        && evidence
                            .stable_transparent_mask
                            .get(*i)
                            .copied()
                            .unwrap_or(false)
                })
                .count();
            let transparent_support_ratio =
                transparent_support as f64 / evidence.stable_transparent_count as f64;
            if transparent_support_ratio > 0.70 {
                // The only shape is a background/merged shape covering transparent background
                retained.clear();
            }
        }
    }

    document.shapes = retained;
    (sentinel_derived_count, rejected_count)
}

fn compute_transparency_metrics(
    document: &VectorDocument,
    evidence: &TransparentTraceEvidence,
    target_w: u32,
    target_h: u32,
) -> (f64, f64) {
    if evidence.stable_transparent_count == 0 {
        return (0.0, 1.0);
    }
    let svg = document.to_svg(SvgSerializationOptions {
        precision: 2,
        pretty: false,
    });
    let Ok(rendered) = render_svg(&svg, target_w, target_h) else {
        return (1.0, 0.0);
    };

    let mut leak_pixels = 0usize;
    let mut rendered_visible_count = 0usize;
    let mut paint_agreement_count = 0usize;

    for (i, p) in rendered.pixels.chunks_exact(4).enumerate() {
        let alpha = p[3];
        if alpha > 16 {
            if evidence
                .stable_transparent_mask
                .get(i)
                .copied()
                .unwrap_or(false)
            {
                leak_pixels += 1;
            }
            rendered_visible_count += 1;
            let rgb = [p[0], p[1], p[2]];
            if evidence
                .visible_colors
                .iter()
                .any(|&c| manhattan_rgb(c, rgb) <= 30)
            {
                paint_agreement_count += 1;
            }
        }
    }

    let leak_ratio = leak_pixels as f64 / evidence.stable_transparent_count as f64;
    let visible_paint_agreement =
        paint_agreement_count as f64 / rendered_visible_count.max(1) as f64;
    (leak_ratio, visible_paint_agreement)
}

fn candidate_preserves_transparency(
    candidate: &VectorDocument,
    evidence: &Option<TransparentTraceEvidence>,
    width: u32,
    height: u32,
) -> bool {
    let Some(ev) = evidence else {
        return true;
    };
    if ev.stable_transparent_count == 0 {
        return true;
    }
    let (leak, _) = compute_transparency_metrics(candidate, ev, width, height);
    leak <= 0.15
}

fn classify_image(pixels: &[u8], width: u32, height: u32, has_transparency: bool) -> Preset {
    let sample_stride = ((u64::from(width) * u64::from(height) / 16_384).max(1) as usize) * 4;
    let mut colors = HashSet::new();
    let mut opaque = 0usize;
    let mut grayscale = 0usize;
    for pixel in pixels.chunks_exact(4).step_by((sample_stride / 4).max(1)) {
        if pixel[3] < 16 {
            continue;
        }
        opaque += 1;
        let quantized = [pixel[0] >> 4, pixel[1] >> 4, pixel[2] >> 4];
        colors.insert(quantized);
        if pixel[0].abs_diff(pixel[1]) < 10 && pixel[1].abs_diff(pixel[2]) < 10 {
            grayscale += 1;
        }
    }
    let grayscale_ratio = grayscale as f32 / opaque.max(1) as f32;
    if grayscale_ratio > 0.94 && colors.len() < 12 {
        Preset::LineArt
    } else if colors.len() <= 20 || has_transparency && colors.len() <= 36 {
        Preset::Logo
    } else if colors.len() <= 128 {
        Preset::Illustration
    } else {
        Preset::Detailed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::svg::scene::VectorDocument;
    use crate::vectorization::{
        vectorize, Preset, ProcessingMode, VectorizationOptions, VectorizationRequest,
    };

    #[test]
    fn scene_cleanup_removes_quantized_transparency_layer() {
        let raw = "<svg width=\"10\" height=\"20\" viewBox=\"0 0 10 20\"><path d=\"M0 0 h10 v20 h-10 Z\" fill=\"#FE00FE\"/><path d=\"M1 1 h2 v2 h-2 Z\" fill=\"#000000\"/></svg>";
        let mut document = VectorDocument::from_svg(raw).unwrap();
        let mut source = vec![0u8; 10 * 20 * 4];
        source[(1 * 10 + 1) * 4 + 3] = 255;
        let evidence =
            TransparentTraceEvidence::build(&source, 10, 20, Some([255, 0, 255])).unwrap();
        remove_transparency_background(&mut document, &evidence, 10, 20);
        assert_eq!(document.shapes.len(), 1);
        assert_eq!(document.view_box.width, 10.0);
    }

    #[test]
    fn transparent_circle_fixture_becomes_real_vectors() {
        let result = trace(
            VectorizationRequest {
                filename: "circle-transparent.png".into(),
                bytes: include_bytes!("../../../fixtures/circle-transparent.png").to_vec(),
                options: VectorizationOptions {
                    mode: ProcessingMode::Balanced,
                    preset: Preset::Logo,
                    color_precision: 8,
                    filter_speckle: 2,
                    path_precision: 2,
                    corner_threshold: 60,
                    length_threshold: 4.0,
                    splice_threshold: 45,
                    hierarchical: true,
                    background: Default::default(),
                    structure: Default::default(),
                },
            },
            true,
            true,
            true,
            true,
            true,
        )
        .expect("fixture should vectorize");

        assert_eq!((result.width, result.height), (128, 128));
        assert_eq!(result.shape_count, 1);
        assert_eq!(result.color_count, 1);
        assert_eq!(result.path_command_count, 0);
        assert_eq!(result.node_count, 0);
        assert!(result.svg.contains("<circle"));
        assert!(!result.svg.contains("<image"));
        assert!(!result.svg.to_ascii_lowercase().contains("data:image"));
        eprintln!(
            "circle-transparent: shapes={} nodes={} colors={} svg_bytes={} vector_ms={} validation_ms={} fidelity={:.4}",
            result.shape_count,
            result.node_count,
            result.color_count,
            result.svg_bytes,
            result.vectorization_time_ms,
            result.validation.total_validation_time_ms,
            result.validation.raster_fidelity
        );
    }

    #[test]
    fn test_sentinel_provenance() {
        let mut source = vec![0u8; 16 * 16 * 4];
        for y in 4..12 {
            for x in 4..12 {
                let idx = (y * 16 + x) * 4;
                source[idx] = 0;
                source[idx + 1] = 0;
                source[idx + 2] = 0;
                source[idx + 3] = 255;
            }
        }
        let sentinel = choose_transparency_sentinel(&source);
        assert_eq!(sentinel, Some([255, 0, 255]));
        let evidence = TransparentTraceEvidence::build(&source, 16, 16, sentinel).unwrap();
        assert!(evidence.source_has_transparency);
        assert_eq!(evidence.visible_pixel_count, 64);
        assert!(evidence.visible_colors.contains(&[0, 0, 0]));
        assert_eq!(evidence.visible_colors.len(), 1);
        assert!(evidence.stable_transparent_count > 100);
        assert!(!evidence.stable_transparent_mask[8 * 16 + 8]);
        assert!(evidence.visible_source_mask[8 * 16 + 8]);
        assert!(evidence.stable_transparent_mask[0]);
        assert!(!evidence.visible_source_mask[0]);
    }

    #[test]
    fn test_sentinel_background_detection() {
        let mut source = vec![0u8; 16 * 16 * 4];
        for y in 4..12 {
            for x in 4..12 {
                let idx = (y * 16 + x) * 4;
                source[idx + 3] = 255;
            }
        }
        let evidence =
            TransparentTraceEvidence::build(&source, 16, 16, Some([255, 0, 255])).unwrap();
        let svg = "<svg width=\"16\" height=\"16\" viewBox=\"0 0 16 16\"><rect x=\"0\" y=\"0\" width=\"16\" height=\"16\" fill=\"#FF00FF\"/><rect x=\"4\" y=\"4\" width=\"8\" height=\"8\" fill=\"#000000\"/></svg>";
        let mut doc = VectorDocument::from_svg(svg).unwrap();
        let (sentinel_count, rejected_count) =
            remove_transparency_background(&mut doc, &evidence, 16, 16);
        assert_eq!(sentinel_count, 1);
        assert_eq!(rejected_count, 1);
        assert_eq!(doc.shapes.len(), 1);
        assert_eq!(doc.shapes[0].fill.paint, Paint::Color("#000000".into()));
    }

    #[test]
    fn test_transparent_leakage_metric() {
        let mut source = vec![0u8; 16 * 16 * 4];
        for y in 4..12 {
            for x in 4..12 {
                let idx = (y * 16 + x) * 4;
                source[idx + 3] = 255;
            }
        }
        let evidence =
            TransparentTraceEvidence::build(&source, 16, 16, Some([255, 0, 255])).unwrap();
        let good_doc = VectorDocument::from_svg("<svg width=\"16\" height=\"16\" viewBox=\"0 0 16 16\"><rect x=\"4\" y=\"4\" width=\"8\" height=\"8\" fill=\"#000000\"/></svg>").unwrap();
        let (good_leak, good_paint) = compute_transparency_metrics(&good_doc, &evidence, 16, 16);
        assert_eq!(good_leak, 0.0);
        assert_eq!(good_paint, 1.0);

        let leaky_doc = VectorDocument::from_svg("<svg width=\"16\" height=\"16\" viewBox=\"0 0 16 16\"><rect x=\"0\" y=\"0\" width=\"16\" height=\"16\" fill=\"#950095\"/></svg>").unwrap();
        let (leaky_leak, leaky_paint) = compute_transparency_metrics(&leaky_doc, &evidence, 16, 16);
        assert!(leaky_leak > 0.90);
        assert_eq!(leaky_paint, 0.0);
    }

    #[test]
    fn test_aa_safe_transparent_mask() {
        let mut source = vec![0u8; 8 * 8 * 4];
        source[(4 * 8 + 4) * 4 + 3] = 255;
        source[(4 * 8 + 3) * 4 + 3] = 20;
        let evidence = TransparentTraceEvidence::build(&source, 8, 8, Some([255, 0, 255])).unwrap();
        assert!(!evidence.stable_transparent_mask[4 * 8 + 5]);
        assert!(evidence.stable_transparent_mask[0]);
    }

    #[test]
    fn test_full_canvas_sentinel_rejection() {
        let mut source = vec![0u8; 16 * 16 * 4];
        source[(8 * 16 + 8) * 4 + 3] = 255;
        let evidence =
            TransparentTraceEvidence::build(&source, 16, 16, Some([255, 0, 255])).unwrap();
        let svg = "<svg width=\"16\" height=\"16\" viewBox=\"0 0 16 16\"><rect x=\"0\" y=\"0\" width=\"16\" height=\"16\" fill=\"#950095\"/></svg>";
        let mut doc = VectorDocument::from_svg(svg).unwrap();
        remove_transparency_background(&mut doc, &evidence, 16, 16);
        assert!(doc.shapes.is_empty());
    }

    #[test]
    fn test_merged_sentinel_foreground_candidate_fallback() {
        let mut source = vec![0u8; 16 * 16 * 4];
        source[(8 * 16 + 8) * 4 + 3] = 255;
        let evidence = TransparentTraceEvidence::build(&source, 16, 16, Some([255, 0, 255]));
        let candidate = VectorDocument::from_svg("<svg width=\"16\" height=\"16\" viewBox=\"0 0 16 16\"><rect x=\"0\" y=\"0\" width=\"16\" height=\"16\" fill=\"#950095\"/></svg>").unwrap();
        assert!(!candidate_preserves_transparency(
            &candidate, &evidence, 16, 16
        ));
    }

    #[test]
    fn test_visible_source_paint_agreement() {
        let mut source = vec![0u8; 16 * 16 * 4];
        for y in 4..12 {
            for x in 4..12 {
                let idx = (y * 16 + x) * 4;
                source[idx] = 10;
                source[idx + 1] = 20;
                source[idx + 2] = 30;
                source[idx + 3] = 255;
            }
        }
        let evidence =
            TransparentTraceEvidence::build(&source, 16, 16, Some([255, 0, 255])).unwrap();
        let matching_doc = VectorDocument::from_svg("<svg width=\"16\" height=\"16\" viewBox=\"0 0 16 16\"><rect x=\"4\" y=\"4\" width=\"8\" height=\"8\" fill=\"#0a141e\"/></svg>").unwrap();
        let (_, agreement) = compute_transparency_metrics(&matching_doc, &evidence, 16, 16);
        assert!(agreement > 0.95);

        let mismatch_doc = VectorDocument::from_svg("<svg width=\"16\" height=\"16\" viewBox=\"0 0 16 16\"><rect x=\"4\" y=\"4\" width=\"8\" height=\"8\" fill=\"#ff00ff\"/></svg>").unwrap();
        let (_, mismatch_agreement) =
            compute_transparency_metrics(&mismatch_doc, &evidence, 16, 16);
        assert_eq!(mismatch_agreement, 0.0);
    }

    #[test]
    fn test_sentinel_color_collision_safety() {
        let mut source = vec![0u8; 16 * 16 * 4];
        for y in 4..12 {
            for x in 4..12 {
                let idx = (y * 16 + x) * 4;
                source[idx] = 255;
                source[idx + 1] = 0;
                source[idx + 2] = 254;
                source[idx + 3] = 255;
            }
        }
        let sentinel = [255, 0, 255];
        let evidence = TransparentTraceEvidence::build(&source, 16, 16, Some(sentinel)).unwrap();
        let svg = "<svg width=\"16\" height=\"16\" viewBox=\"0 0 16 16\"><rect x=\"4\" y=\"4\" width=\"8\" height=\"8\" fill=\"#FF00FE\"/></svg>";
        let mut doc = VectorDocument::from_svg(svg).unwrap();
        let (sentinel_count, rejected) =
            remove_transparency_background(&mut doc, &evidence, 16, 16);
        assert_eq!(sentinel_count, 0);
        assert_eq!(rejected, 0);
        assert_eq!(doc.shapes.len(), 1);
    }

    #[test]
    fn test_tiny_transparent_monochrome_regression_b036() {
        let bytes =
            std::fs::read("../benchmarks/m16/inputs/B-036.png").expect("B-036.png should exist");
        let result = vectorize(VectorizationRequest {
            filename: "B-036.png".into(),
            bytes,
            options: VectorizationOptions {
                mode: ProcessingMode::Balanced,
                preset: Preset::Auto,
                color_precision: 6,
                filter_speckle: 1,
                path_precision: 3,
                corner_threshold: 60,
                length_threshold: 2.0,
                splice_threshold: 45,
                hierarchical: false,
                background: Default::default(),
                structure: Default::default(),
            },
        })
        .expect("B-036 should vectorize successfully");

        assert_eq!((result.width, result.height), (16, 16));
        assert!(!result.svg.to_ascii_lowercase().contains("#950095"));
        assert!(!result.svg.to_ascii_lowercase().contains("#ff00ff"));
        assert!(!result.svg.to_ascii_lowercase().contains("#da00da"));
        assert!(
            result.validation.raster_fidelity >= 95.0,
            "raster_fidelity was {:.2}%",
            result.validation.raster_fidelity
        );
        assert!(
            result.validation.alpha_error < 0.12,
            "alpha_error was {:.4}",
            result.validation.alpha_error
        );
        if let Some(safety) = &result.transparency_safety {
            assert_eq!(safety.transparent_leak_ratio, 0.0);
            assert_eq!(safety.decision, "SAFE");
        }
    }

    #[test]
    fn test_foreground_touching_canvas_edge() {
        let mut source = vec![0u8; 16 * 16 * 4];
        for y in 0..16 {
            for x in 0..16 {
                if x == 0 || x == 15 || y == 0 || y == 15 {
                    let idx = (y * 16 + x) * 4;
                    source[idx + 3] = 255;
                }
            }
        }
        let evidence =
            TransparentTraceEvidence::build(&source, 16, 16, Some([255, 0, 255])).unwrap();
        let svg = "<svg width=\"16\" height=\"16\" viewBox=\"0 0 16 16\"><path d=\"M0 0 h16 v16 h-16 Z M1 1 v14 h14 v-14 Z\" fill=\"#000000\"/></svg>";
        let mut doc = VectorDocument::from_svg(svg).unwrap();
        remove_transparency_background(&mut doc, &evidence, 16, 16);
        assert_eq!(doc.shapes.len(), 1);
    }

    #[test]
    fn test_topology_preservation() {
        let mut source = vec![0u8; 32 * 32 * 4];
        for y in 0..32 {
            for x in 0..32 {
                let dx = x as f64 - 15.5;
                let dy = y as f64 - 15.5;
                let r = (dx * dx + dy * dy).sqrt();
                if (6.0..14.0).contains(&r) {
                    let idx = (y * 32 + x) * 4;
                    source[idx + 3] = 255;
                }
            }
        }
        let evidence =
            TransparentTraceEvidence::build(&source, 32, 32, Some([255, 0, 255])).unwrap();
        let ring_svg = "<svg width=\"32\" height=\"32\" viewBox=\"0 0 32 32\"><path d=\"M16 2 A14 14 0 1 0 16 30 A14 14 0 1 0 16 2 Z M16 10 A6 6 0 1 1 16 22 A6 6 0 1 1 16 10 Z\" fill=\"#000000\" fill-rule=\"evenodd\"/></svg>";
        let mut doc = VectorDocument::from_svg(ring_svg).unwrap();
        remove_transparency_background(&mut doc, &evidence, 32, 32);
        assert_eq!(doc.shapes.len(), 1);
        let (leak, _) = compute_transparency_metrics(&doc, &evidence, 32, 32);
        assert_eq!(leak, 0.0);
    }

    #[test]
    fn test_deterministic_result() {
        let bytes = std::fs::read("../benchmarks/m16/inputs/B-036.png").expect("B-036.png");
        let req1 = VectorizationRequest {
            filename: "B-036.png".into(),
            bytes: bytes.clone(),
            options: VectorizationOptions {
                mode: ProcessingMode::Balanced,
                preset: Preset::Auto,
                color_precision: 6,
                filter_speckle: 1,
                path_precision: 3,
                corner_threshold: 60,
                length_threshold: 2.0,
                splice_threshold: 45,
                hierarchical: false,
                background: Default::default(),
                structure: Default::default(),
            },
        };
        let req2 = req1.clone();
        let res1 = vectorize(req1).unwrap();
        let res2 = vectorize(req2).unwrap();
        assert_eq!(res1.svg, res2.svg);
        assert_eq!(
            res1.validation.raster_fidelity,
            res2.validation.raster_fidelity
        );
    }
}
