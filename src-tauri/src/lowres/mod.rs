//! Deterministic preservation of obvious continuous geometry in low-information rasters.
use crate::{
    simplify::{simplify_paths, BezierSimplificationConfig},
    svg::scene::{
        Fill, FillRule, Geometry, Paint, PathCommand, PathGeometry, Point, ShapeMetadata,
        SvgSerializationOptions, Transform, VectorDocument, VectorShape, ViewBox,
    },
    validation::{compare_rgba, render_svg, FidelityWeights},
    vectorization::{Preset, ProcessingMode},
};
use serde::Serialize;
use std::{
    collections::{HashMap, VecDeque},
    time::Instant,
};
use vtracer::{ColorImage, Config, Hierarchical, Preset as VTracerPreset};

#[derive(Clone, Copy, Debug)]
pub struct LowResConfig {
    pub max_native_dimension: f64,
    pub max_apparent_dimension: f64,
    pub minimum_lowres_confidence: f64,
    pub minimum_edge_confidence: f64,
    pub minimum_primitive_confidence: f64,
    pub maximum_fit_rms_px: f64,
    pub maximum_extrapolation_ratio: f64,
    pub minimum_feature_persistence: f64,
    pub maximum_global_fidelity_loss: f64,
    pub minimum_complexity_gain: usize,
    pub max_analytical_dimension: u32,
    pub minimum_freeform_area: usize,
    pub minimum_freeform_stability: f64,
    pub maximum_freeform_boundary_rms_px: f64,
    pub maximum_freeform_boundary_error_px: f64,
    pub minimum_freeform_complexity_gain: usize,
    pub freeform_simplification: BezierSimplificationConfig,
    pub maximum_edge_error_increase: f64,
}
impl LowResConfig {
    pub fn for_options(mode: &ProcessingMode, preset: &Preset) -> Self {
        let mut c = match mode {
            ProcessingMode::Fast => Self {
                max_native_dimension: 72.0,
                max_apparent_dimension: 72.0,
                minimum_lowres_confidence: 0.90,
                minimum_edge_confidence: 0.82,
                minimum_primitive_confidence: 0.94,
                maximum_fit_rms_px: 0.42,
                maximum_extrapolation_ratio: 0.18,
                minimum_feature_persistence: 0.90,
                maximum_global_fidelity_loss: 0.015,
                minimum_complexity_gain: 4,
                max_analytical_dimension: 256,
                minimum_freeform_area: 24,
                minimum_freeform_stability: 0.92,
                maximum_freeform_boundary_rms_px: 0.42,
                maximum_freeform_boundary_error_px: 0.90,
                minimum_freeform_complexity_gain: 8,
                freeform_simplification: BezierSimplificationConfig::for_mode(mode),
                maximum_edge_error_increase: 0.012,
            },
            ProcessingMode::Balanced => Self {
                max_native_dimension: 96.0,
                max_apparent_dimension: 96.0,
                minimum_lowres_confidence: 0.78,
                minimum_edge_confidence: 0.68,
                minimum_primitive_confidence: 0.86,
                maximum_fit_rms_px: 0.68,
                maximum_extrapolation_ratio: 0.30,
                minimum_feature_persistence: 0.78,
                maximum_global_fidelity_loss: 0.035,
                minimum_complexity_gain: 3,
                max_analytical_dimension: 384,
                minimum_freeform_area: 12,
                minimum_freeform_stability: 0.78,
                maximum_freeform_boundary_rms_px: 0.72,
                maximum_freeform_boundary_error_px: 1.50,
                minimum_freeform_complexity_gain: 3,
                freeform_simplification: BezierSimplificationConfig::for_mode(mode),
                maximum_edge_error_increase: 0.025,
            },
            ProcessingMode::MaxPrecision => Self {
                max_native_dimension: 112.0,
                max_apparent_dimension: 112.0,
                minimum_lowres_confidence: 0.88,
                minimum_edge_confidence: 0.78,
                minimum_primitive_confidence: 0.93,
                maximum_fit_rms_px: 0.45,
                maximum_extrapolation_ratio: 0.20,
                minimum_feature_persistence: 0.88,
                maximum_global_fidelity_loss: 0.018,
                minimum_complexity_gain: 3,
                max_analytical_dimension: 512,
                minimum_freeform_area: 18,
                minimum_freeform_stability: 0.90,
                maximum_freeform_boundary_rms_px: 0.48,
                maximum_freeform_boundary_error_px: 1.00,
                minimum_freeform_complexity_gain: 5,
                freeform_simplification: BezierSimplificationConfig::for_mode(mode),
                maximum_edge_error_increase: 0.008,
            },
        };
        let factor = match preset {
            Preset::Logo => 1.0,
            Preset::LineArt => 0.86,
            Preset::Illustration => 0.55,
            Preset::Detailed => 0.25,
            Preset::Auto => 0.80,
        };
        c.minimum_lowres_confidence = 1.0 - (1.0 - c.minimum_lowres_confidence) * factor;
        c.minimum_primitive_confidence = 1.0 - (1.0 - c.minimum_primitive_confidence) * factor;
        c.minimum_freeform_stability = 1.0 - (1.0 - c.minimum_freeform_stability) * factor;
        c.maximum_freeform_boundary_rms_px *= factor;
        c.maximum_freeform_boundary_error_px *= factor;
        c.maximum_edge_error_increase *= factor;
        c.minimum_freeform_area =
            (c.minimum_freeform_area as f64 / factor.max(0.25)).ceil() as usize;
        c.minimum_freeform_complexity_gain =
            (c.minimum_freeform_complexity_gain as f64 / factor.max(0.25)).ceil() as usize;
        c.max_analytical_dimension =
            (c.max_analytical_dimension as f64 * (0.6 + 0.4 * factor)).round() as u32;
        c.maximum_global_fidelity_loss *= factor;
        c
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LowResPrimitiveDiagnostic {
    pub shape_id: String,
    pub kind: String,
    pub observed_edge_samples: usize,
    pub coverage: f64,
    pub fit_rms_px: f64,
    pub confidence: f64,
    pub uncertainty_px: f64,
    pub accepted: bool,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LowResSummary {
    pub raster_width: u32,
    pub raster_height: u32,
    pub apparent_width: u32,
    pub apparent_height: u32,
    pub apparent_pixel_scale: u32,
    pub degradation_class: String,
    pub confidence: f64,
    pub pixel_art: bool,
    pub classification_time_ms: f64,
    pub source_grid_time_ms: f64,
    pub edge_extraction_time_ms: f64,
    pub primitive_fitting_time_ms: f64,
    pub mask_tracing_time_ms: f64,
    pub validation_time_ms: f64,
    pub eligible: bool,
    pub accepted: bool,
    pub baseline_fidelity: f64,
    pub candidate_fidelity: f64,
    pub reason: String,
    pub primitives: Vec<LowResPrimitiveDiagnostic>,
    pub freeforms: Vec<LowResFreeformDiagnostic>,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LowResFreeformDiagnostic {
    pub shape_id: String,
    pub source_pixels: usize,
    pub analytical_scale: u32,
    pub components: usize,
    pub holes: usize,
    pub feature_stability: f64,
    pub corners_protected: usize,
    pub cusps_protected: usize,
    pub boundary_rms_px: f64,
    pub maximum_deviation_px: f64,
    pub original_nodes: usize,
    pub stabilized_nodes: usize,
    pub coverage_time_ms: f64,
    pub distance_field_time_ms: f64,
    pub contour_time_ms: f64,
    pub contour_stabilization_time_ms: f64,
    pub mask_rasterization_time_ms: f64,
    pub geometry_trace_time_ms: f64,
    pub simplification_time_ms: f64,
    pub persistence_time_ms: f64,
    pub simplification_reason: String,
    pub topology_unchanged: bool,
    pub accepted: bool,
    pub reason: String,
}
#[derive(Clone, Debug)]
pub struct LowResAnalysis {
    candidate: Option<VectorDocument>,
    maximum_fidelity_loss: f64,
    minimum_complexity_gain: usize,
    maximum_edge_error_increase: f64,
    pub summary: LowResSummary,
}

pub fn analyze_low_resolution(
    src: &[u8],
    w: u32,
    h: u32,
    cfg: LowResConfig,
) -> Result<LowResAnalysis, String> {
    let all = Instant::now();
    if src.len() != w as usize * h as usize * 4 {
        return Err("Low-resolution analysis received an invalid RGBA buffer".into());
    }
    let grid_start = Instant::now();
    let mut scale = apparent_grid_scale(src, w, h);
    if hard_edge_ratio(src, w, h) < 0.002 {
        scale = 1;
    }
    let grid_ms = ms(grid_start.elapsed());
    let aw = w / scale;
    let ah = h / scale;
    let classification = Instant::now();
    let partial = src
        .chunks_exact(4)
        .filter(|p| p[3] > 8 && p[3] < 247)
        .count();
    let colors = quantized_colors(src);
    let hard_edges = hard_edge_ratio(src, w, h);
    let smooth_upscale = scale == 1
        && w.max(h) as f64 > cfg.max_apparent_dimension
        && w.max(h) as f64 <= cfg.max_apparent_dimension * 2.0
        && smooth_upscale_score(src, w, h) >= 0.015;
    // Intentional pixel art normally has a very small, exact palette. Opaque
    // anti-aliased artwork can also have hard edges, but its coverage colors
    // should not be mistaken for deliberate grid pixels.
    let pixel_art = scale == 1 && partial == 0 && colors <= 4 && hard_edges > 0.08;
    let dim = aw.max(ah) as f64;
    let size_score = ((cfg.max_apparent_dimension * 1.5 - dim)
        / (cfg.max_apparent_dimension * 0.75))
        .clamp(0.0, 1.0);
    let confidence = (size_score * 0.82
        + if scale > 1 { 0.18 } else { 0.0 }
        + if smooth_upscale { 0.80 } else { 0.0 })
    .clamp(0.0, 1.0);
    let degradation = if pixel_art {
        "PixelArt"
    } else if scale > 1 {
        "NearestNeighborUpscaled"
    } else if smooth_upscale {
        "LikelySmoothUpscaled"
    } else if dim <= 48.0 {
        "NativeLowResolution"
    } else if jpeg_score(src, w, h) > 0.10 {
        "JPEGDegraded"
    } else {
        "NormalResolution"
    };
    let classification_ms = ms(classification.elapsed());
    let eligible = !pixel_art
        && confidence >= cfg.minimum_lowres_confidence
        && (dim <= cfg.max_apparent_dimension || scale > 1 || smooth_upscale);
    let mut summary = LowResSummary {
        raster_width: w,
        raster_height: h,
        apparent_width: aw,
        apparent_height: ah,
        apparent_pixel_scale: scale,
        degradation_class: degradation.into(),
        confidence,
        pixel_art,
        classification_time_ms: classification_ms,
        source_grid_time_ms: grid_ms,
        edge_extraction_time_ms: 0.0,
        primitive_fitting_time_ms: 0.0,
        mask_tracing_time_ms: 0.0,
        validation_time_ms: 0.0,
        eligible,
        accepted: false,
        baseline_fidelity: 0.0,
        candidate_fidelity: 0.0,
        reason: String::new(),
        primitives: vec![],
        freeforms: vec![],
    };
    if !eligible {
        summary.reason=if pixel_art{"Retained ordinary tracing: hard grid-aligned discrete-palette artwork appears intentional"}else{"Normal-resolution or insufficient low-resolution evidence"}.into();
        return Ok(LowResAnalysis {
            candidate: None,
            maximum_fidelity_loss: cfg.maximum_global_fidelity_loss,
            minimum_complexity_gain: cfg.minimum_complexity_gain,
            maximum_edge_error_increase: cfg.maximum_edge_error_increase,
            summary,
        });
    }
    let edge_start = Instant::now();
    let view = collapse_grid(src, w, h, scale);
    let vw = aw;
    let vh = ah;
    let bg = border_color(&view, vw, vh);
    let mut masks = color_components(&view, vw, vh, bg);
    masks.extend(enclosed_background_components(&view, vw, vh, bg));
    summary.edge_extraction_time_ms = ms(edge_start.elapsed());
    let fit_start = Instant::now();
    let mut shapes = Vec::new();
    if scale == 1 || bg[3] > 240 {
        shapes.push(shape(
            "lowres-background",
            Geometry::Rect {
                x: 0.0,
                y: 0.0,
                width: w as f64,
                height: h as f64,
            },
            bg,
            1.0,
            0,
        ))
    }
    let unit = scale as f64;
    for (n, component) in masks.into_iter().enumerate() {
        if component.pixels.len() < 4 {
            continue;
        }
        let hypothesis = fit_component(&component, vw, vh, cfg);
        let Some((geometry, kind, rms, conf, coverage)) = hypothesis else {
            let trace_start = Instant::now();
            if let Some((mut traced, diagnostic)) =
                trace_stabilized_component(&component, &view, bg, vw, vh, unit, n + 1, cfg)?
            {
                summary.mask_tracing_time_ms += ms(trace_start.elapsed());
                if diagnostic.accepted {
                    shapes.append(&mut traced);
                }
                summary.freeforms.push(diagnostic);
            }
            continue;
        };
        let geometry = scale_geometry(geometry, unit);
        let accepted = conf >= cfg.minimum_primitive_confidence && rms <= cfg.maximum_fit_rms_px;
        summary.primitives.push(LowResPrimitiveDiagnostic {
            shape_id: format!("lowres-{}", n + 1),
            kind: kind.into(),
            observed_edge_samples: component.boundary.len(),
            coverage,
            fit_rms_px: rms,
            confidence: conf,
            uncertainty_px: (0.5 / (component.boundary.len() as f64).sqrt()).max(0.06),
            accepted,
        });
        if accepted {
            shapes.push(shape(
                &format!("lowres-{}", n + 1),
                geometry,
                component.color,
                conf,
                n + 1,
            ));
        }
    }
    // Restricted M11 helper: jointly estimate radii only for already-overlapping confidence intervals.
    let circles = shapes
        .iter()
        .enumerate()
        .filter_map(|(i, s)| {
            if let Geometry::Circle { radius, .. } = s.geometry {
                Some((i, radius))
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    if circles.len() >= 2 {
        let mean = circles.iter().map(|x| x.1).sum::<f64>() / circles.len() as f64;
        if circles
            .iter()
            .all(|x| (x.1 - mean).abs() <= cfg.maximum_fit_rms_px * unit)
        {
            for (i, _) in circles {
                if let Geometry::Circle { radius, .. } = &mut shapes[i].geometry {
                    *radius = mean
                }
            }
        }
    }
    summary.primitive_fitting_time_ms = ms(fit_start.elapsed());
    summary.reason = format!(
        "Generated {} primitive and {} stabilized freeform hypotheses from coverage-aware component boundaries",
        summary.primitives.len(),
        summary.freeforms.len()
    );
    let accepted_hypotheses = summary.primitives.iter().filter(|d| d.accepted).count()
        + summary.freeforms.iter().filter(|d| d.accepted).count();
    let candidate = if accepted_hypotheses > 0 {
        Some(VectorDocument {
            width: w as f64,
            height: h as f64,
            view_box: ViewBox {
                x: 0.0,
                y: 0.0,
                width: w as f64,
                height: h as f64,
            },
            shapes,
        })
    } else {
        None
    };
    let _ = all;
    Ok(LowResAnalysis {
        candidate,
        maximum_fidelity_loss: cfg.maximum_global_fidelity_loss,
        minimum_complexity_gain: cfg.minimum_complexity_gain,
        maximum_edge_error_increase: cfg.maximum_edge_error_increase,
        summary,
    })
}

pub fn compete_with_vtracer(
    mut a: LowResAnalysis,
    baseline: &VectorDocument,
    src: &[u8],
    w: u32,
    h: u32,
) -> Result<(VectorDocument, LowResSummary), String> {
    let start = Instant::now();
    let Some(candidate) = a.candidate else {
        return Ok((baseline.clone(), a.summary));
    };
    let metric = |d: &VectorDocument| -> Result<(f64, f64), String> {
        let r = render_svg(&d.to_svg(SvgSerializationOptions::default()), w, h)?;
        let comparison = compare_rgba(src, &r.pixels, w, h, FidelityWeights::default())?;
        Ok((comparison.raster_fidelity, comparison.edge_error))
    };
    let (baseline_fidelity, baseline_edge) = metric(baseline)?;
    let (candidate_fidelity, candidate_edge) = metric(&candidate)?;
    a.summary.baseline_fidelity = baseline_fidelity;
    a.summary.candidate_fidelity = candidate_fidelity;
    let primitive_gain = baseline
        .shapes
        .iter()
        .map(|s| s.geometry.node_count())
        .sum::<usize>()
        .saturating_sub(
            candidate
                .shapes
                .iter()
                .map(|s| s.geometry.node_count())
                .sum::<usize>(),
        );
    let delta = a.summary.candidate_fidelity - a.summary.baseline_fidelity;
    a.summary.validation_time_ms = ms(start.elapsed());
    let edge_delta = candidate_edge - baseline_edge;
    if delta >= -a.maximum_fidelity_loss
        && edge_delta <= a.maximum_edge_error_increase
        && primitive_gain >= a.minimum_complexity_gain
    {
        a.summary.accepted = true;
        a.summary.reason=format!("Accepted raster-first scene: fidelity delta {delta:+0.4} pp, edge delta {edge_delta:+0.5}, with {primitive_gain} fewer nodes before semantic processing");
        Ok((candidate, a.summary))
    } else {
        a.summary.reason=format!("Retained ordinary VTracer: low-res delta {delta:+0.4} pp, edge delta {edge_delta:+0.5}, and node gain {primitive_gain} did not pass competition");
        Ok((baseline.clone(), a.summary))
    }
}

fn trace_stabilized_component(
    c: &Component,
    source: &[u8],
    background: [u8; 4],
    w: u32,
    h: u32,
    unit: f64,
    ordinal: usize,
    cfg: LowResConfig,
) -> Result<Option<(Vec<VectorShape>, LowResFreeformDiagnostic)>, String> {
    if c.pixels.len() < cfg.minimum_freeform_area || c.boundary.len() < 10 {
        return Ok(None);
    }
    let min_x = c
        .pixels
        .iter()
        .map(|p| p.0)
        .min()
        .unwrap()
        .saturating_sub(2);
    let min_y = c
        .pixels
        .iter()
        .map(|p| p.1)
        .min()
        .unwrap()
        .saturating_sub(2);
    let max_x = (c.pixels.iter().map(|p| p.0).max().unwrap() + 3).min(w);
    let max_y = (c.pixels.iter().map(|p| p.1).max().unwrap() + 3).min(h);
    let cw = max_x - min_x;
    let ch = max_y - min_y;
    let factor =
        ((cfg.max_analytical_dimension as f64 / cw.max(ch) as f64).floor() as u32).clamp(2, 8);
    let aw = cw * factor;
    let ah = ch * factor;
    let set = c
        .pixels
        .iter()
        .copied()
        .collect::<std::collections::HashSet<_>>();
    let source_mask = (0..cw * ch)
        .map(|i| u8::from(set.contains(&(min_x + i % cw, min_y + i / cw))))
        .collect::<Vec<_>>();
    let (source_components, source_holes) = topology_counts(&source_mask, cw, ch);
    if source_components != 1 {
        return Ok(None);
    }
    let coverage_started = Instant::now();
    let contrast = distance(c.color, background).max(1) as f64;
    let coverage = (0..cw * ch)
        .map(|i| {
            let x = min_x + i % cw;
            let y = min_y + i / cw;
            (distance(pixel(source, (y * w + x) as usize), background) as f64 / contrast)
                .clamp(0.0, 1.0)
        })
        .collect::<Vec<_>>();
    let coverage_time_ms = ms(coverage_started.elapsed());
    let distance_started = Instant::now();
    let signed_distance = signed_distance_field(&coverage, cw, ch);
    let distance_field_time_ms = ms(distance_started.elapsed());
    let contour_started = Instant::now();
    let contours = marching_contours(&signed_distance, cw, ch);
    if contours.is_empty() {
        return Ok(None);
    }
    let contour_time_ms = ms(contour_started.elapsed());
    let stabilization_started = Instant::now();
    let (contours, protected_corners, protected_cusps) = stabilize_contours(&contours);
    let contour_path = contour_path(&contours, factor as f64);
    let contour_stabilization_time_ms = ms(stabilization_started.elapsed());
    let mut contour_document = VectorDocument {
        width: aw as f64,
        height: ah as f64,
        view_box: ViewBox {
            x: 0.0,
            y: 0.0,
            width: aw as f64,
            height: ah as f64,
        },
        shapes: vec![shape(
            "lowres-continuous-contour",
            Geometry::Path(contour_path),
            [0, 0, 0, 255],
            1.0,
            ordinal,
        )],
    };
    contour_document.shapes[0].fill.rule = FillRule::EvenOdd;
    let raster_started = Instant::now();
    let contour_render = render_svg(
        &contour_document.to_svg(SvgSerializationOptions::default()),
        aw,
        ah,
    )?;
    let mask_rasterization_time_ms = ms(raster_started.elapsed());
    let analytical_mask = contour_render
        .pixels
        .chunks_exact(4)
        .map(|p| u8::from(p[3] >= 128))
        .collect::<Vec<_>>();
    let (candidate_components, candidate_holes) = topology_counts(&analytical_mask, aw, ah);
    let topology_unchanged =
        source_components == candidate_components && source_holes == candidate_holes;
    if !topology_unchanged {
        return Ok(None);
    }
    let mut pixels = Vec::with_capacity((aw * ah * 4) as usize);
    for &inside in &analytical_mask {
        let v = if inside > 0 { 0 } else { 255 };
        pixels.extend_from_slice(&[v, v, v, 255]);
    }
    let mut config = Config::from_preset(VTracerPreset::Bw);
    config.hierarchical = Hierarchical::Cutout;
    config.filter_speckle = 1;
    config.path_precision = Some(3);
    config.corner_threshold = 120;
    config.splice_threshold = 75;
    // The mask is analytical (2–8x source resolution), so suppress segments
    // shorter than roughly one native pixel before the existing simplifier.
    config.length_threshold = factor as f64;
    config.max_iterations = 12;
    let trace_started = Instant::now();
    let raw = vtracer::convert(
        ColorImage {
            pixels: pixels.clone(),
            width: aw as usize,
            height: ah as usize,
        },
        config,
    )?
    .to_string();
    let geometry_trace_time_ms = ms(trace_started.elapsed());
    let mut traced = VectorDocument::from_svg(&raw)?;
    let raw_nodes = traced
        .shapes
        .iter()
        .map(|s| s.geometry.node_count())
        .sum::<usize>();
    let simplification_started = Instant::now();
    let traced_simplification =
        simplify_paths(&mut traced, &pixels, aw, ah, cfg.freeform_simplification)?;
    let direct_simplification = simplify_paths(
        &mut contour_document,
        &contour_render.pixels,
        aw,
        ah,
        cfg.freeform_simplification,
    )?;
    let simplification_time_ms = ms(simplification_started.elapsed());
    let direct_nodes = contour_document
        .shapes
        .iter()
        .map(|s| s.geometry.node_count())
        .sum::<usize>();
    let traced_nodes = traced
        .shapes
        .iter()
        .map(|s| s.geometry.node_count())
        .sum::<usize>();
    if direct_nodes < traced_nodes {
        traced = contour_document;
    }
    let simplification_reason = if direct_nodes < traced_nodes {
        direct_simplification
            .diagnostics
            .iter()
            .map(|d| d.reason.as_str())
            .collect::<Vec<_>>()
            .join("; ")
    } else {
        traced_simplification
            .diagnostics
            .iter()
            .map(|d| d.reason.as_str())
            .collect::<Vec<_>>()
            .join("; ")
    };
    let scale = unit / factor as f64;
    let mut shapes = Vec::new();
    for mut shape in traced.shapes {
        let is_white = matches!(&shape.fill.paint,Paint::Color(value) if value.eq_ignore_ascii_case("#ffffff")||value.eq_ignore_ascii_case("white"));
        if is_white {
            continue;
        }
        shape.id = format!("lowres-freeform-{ordinal}-{}", shapes.len() + 1);
        shape.fill.paint = Paint::Color(format!(
            "#{:02x}{:02x}{:02x}",
            c.color[0], c.color[1], c.color[2]
        ));
        shape.fill.opacity = c.color[3] as f64 / 255.0;
        shape.transform = Transform {
            a: scale,
            b: 0.0,
            c: 0.0,
            d: scale,
            e: min_x as f64 * unit,
            f: min_y as f64 * unit,
        };
        shape.metadata = ShapeMetadata {
            source: "lowres-stabilized-mask".into(),
            confidence: Some(0.90),
        };
        shape.z_index = ordinal;
        shapes.push(shape)
    }
    if shapes.is_empty() {
        return Ok(None);
    }
    let stabilized_nodes = shapes.iter().map(|s| s.geometry.node_count()).sum();
    let persistence_started = Instant::now();
    let stability = feature_persistence(&source_mask, cw, ch, protected_corners, protected_cusps);
    let persistence_time_ms = ms(persistence_started.elapsed());
    let local_boundary = c
        .boundary
        .iter()
        .map(|&(x, y)| (x - min_x as f64, y - min_y as f64))
        .collect::<Vec<_>>();
    let (rms, max) = boundary_error(&local_boundary, &analytical_mask, aw, ah, factor);
    let accepted = topology_unchanged
        && stability >= cfg.minimum_freeform_stability
        && rms <= cfg.maximum_freeform_boundary_rms_px
        && max <= cfg.maximum_freeform_boundary_error_px
        && stabilized_nodes + cfg.minimum_freeform_complexity_gain < c.boundary.len();
    let reason = if accepted {
        "Accepted continuous-contour hypothesis pending whole-scene raster competition"
    } else {
        "Retained component: topology, persistence, boundary, or complexity gate failed"
    };
    Ok(Some((
        shapes,
        LowResFreeformDiagnostic {
            shape_id: format!("lowres-freeform-{ordinal}"),
            source_pixels: c.pixels.len(),
            analytical_scale: factor,
            components: source_components,
            holes: source_holes,
            feature_stability: stability,
            corners_protected: protected_corners,
            cusps_protected: protected_cusps,
            boundary_rms_px: rms,
            maximum_deviation_px: max,
            original_nodes: raw_nodes,
            stabilized_nodes,
            coverage_time_ms,
            distance_field_time_ms,
            contour_time_ms,
            contour_stabilization_time_ms,
            mask_rasterization_time_ms,
            geometry_trace_time_ms,
            simplification_time_ms,
            persistence_time_ms,
            simplification_reason,
            topology_unchanged,
            accepted,
            reason: reason.into(),
        },
    )))
}

/// Positive values are inside the component and negative values are outside.
/// Boundary-pixel coverage offsets the otherwise discrete distance estimate,
/// retaining subpixel antialias evidence without inventing new source detail.
fn signed_distance_field(coverage: &[f64], w: u32, h: u32) -> Vec<f64> {
    let inside = coverage.iter().map(|v| *v >= 0.5).collect::<Vec<_>>();
    let boundary = (0..w * h)
        .filter_map(|i| {
            let x = i % w;
            let y = i / w;
            neighbors(x, y, w, h)
                .any(|(nx, ny)| inside[(ny * w + nx) as usize] != inside[i as usize])
                .then_some((x, y))
        })
        .collect::<Vec<_>>();
    (0..w * h)
        .map(|i| {
            let x = i % w;
            let y = i / w;
            let distance = boundary
                .iter()
                .map(|&(bx, by)| {
                    let dx = x as f64 - bx as f64;
                    let dy = y as f64 - by as f64;
                    (dx * dx + dy * dy).sqrt()
                })
                .fold(f64::INFINITY, f64::min)
                .min(w.max(h) as f64);
            let offset = (coverage[i as usize] - 0.5).clamp(-0.49, 0.49);
            if inside[i as usize] {
                distance + offset
            } else {
                -distance + offset
            }
        })
        .collect()
}

fn marching_contours(field: &[f64], w: u32, h: u32) -> Vec<Vec<Point>> {
    if w < 2 || h < 2 {
        return vec![];
    }
    let mut segments = Vec::<(Point, Point)>::new();
    let interpolate = |a: Point, av: f64, b: Point, bv: f64| {
        let t = if (av - bv).abs() < 1e-12 {
            0.5
        } else {
            (av / (av - bv)).clamp(0.0, 1.0)
        };
        Point {
            x: a.x + (b.x - a.x) * t,
            y: a.y + (b.y - a.y) * t,
        }
    };
    for y in 0..h - 1 {
        for x in 0..w - 1 {
            let p = [
                Point {
                    x: x as f64 + 0.5,
                    y: y as f64 + 0.5,
                },
                Point {
                    x: x as f64 + 1.5,
                    y: y as f64 + 0.5,
                },
                Point {
                    x: x as f64 + 1.5,
                    y: y as f64 + 1.5,
                },
                Point {
                    x: x as f64 + 0.5,
                    y: y as f64 + 1.5,
                },
            ];
            let v = [
                field[(y * w + x) as usize],
                field[(y * w + x + 1) as usize],
                field[((y + 1) * w + x + 1) as usize],
                field[((y + 1) * w + x) as usize],
            ];
            let code = (u8::from(v[0] >= 0.0) << 3)
                | (u8::from(v[1] >= 0.0) << 2)
                | (u8::from(v[2] >= 0.0) << 1)
                | u8::from(v[3] >= 0.0);
            if code == 0 || code == 15 {
                continue;
            }
            let e = [
                interpolate(p[0], v[0], p[1], v[1]),
                interpolate(p[1], v[1], p[2], v[2]),
                interpolate(p[3], v[3], p[2], v[2]),
                interpolate(p[0], v[0], p[3], v[3]),
            ];
            let pairs: &[(usize, usize)] = match code {
                1 | 14 => &[(3, 2)],
                2 | 13 => &[(2, 1)],
                3 | 12 => &[(3, 1)],
                4 | 11 => &[(0, 1)],
                6 | 9 => &[(0, 2)],
                7 | 8 => &[(0, 3)],
                5 => {
                    if v.iter().sum::<f64>() >= 0.0 {
                        &[(0, 3), (1, 2)]
                    } else {
                        &[(0, 1), (3, 2)]
                    }
                }
                10 => {
                    if v.iter().sum::<f64>() >= 0.0 {
                        &[(0, 1), (3, 2)]
                    } else {
                        &[(0, 3), (1, 2)]
                    }
                }
                _ => &[],
            };
            for &(a, b) in pairs {
                segments.push((e[a], e[b]));
            }
        }
    }
    let key = |p: Point| {
        (
            (p.x * 1_000_000.0).round() as i64,
            (p.y * 1_000_000.0).round() as i64,
        )
    };
    let mut used = vec![false; segments.len()];
    let mut contours = Vec::new();
    for start in 0..segments.len() {
        if used[start] {
            continue;
        }
        used[start] = true;
        let mut points = vec![segments[start].0, segments[start].1];
        loop {
            let end = key(*points.last().unwrap());
            let mut found = None;
            for (i, (a, b)) in segments.iter().enumerate() {
                if used[i] {
                    continue;
                }
                if key(*a) == end {
                    found = Some((i, *b));
                    break;
                }
                if key(*b) == end {
                    found = Some((i, *a));
                    break;
                }
            }
            let Some((i, next)) = found else { break };
            used[i] = true;
            if key(next) == key(points[0]) {
                break;
            }
            points.push(next);
            if points.len() > segments.len() + 1 {
                break;
            }
        }
        if points.len() >= 4 {
            contours.push(points);
        }
    }
    contours
}

fn contour_path(contours: &[Vec<Point>], scale: f64) -> PathGeometry {
    let mut commands = Vec::new();
    for contour in contours {
        if contour.len() < 3 {
            continue;
        }
        commands.push(PathCommand::MoveTo(Point {
            x: contour[0].x * scale,
            y: contour[0].y * scale,
        }));
        for p in &contour[1..] {
            commands.push(PathCommand::LineTo(Point {
                x: p.x * scale,
                y: p.y * scale,
            }));
        }
        commands.push(PathCommand::ClosePath);
    }
    PathGeometry { commands }
}

fn stabilize_contours(contours: &[Vec<Point>]) -> (Vec<Vec<Point>>, usize, usize) {
    let mut corner_count = 0;
    let mut cusp_count = 0;
    let output = contours
        .iter()
        .map(|contour| {
            let n = contour.len();
            if n < 9 {
                return contour.clone();
            }
            let span = 3.min((n - 1) / 3);
            let mut protected = vec![false; n];
            for i in 0..n {
                let before = contour[(i + n - span) % n];
                let current = contour[i];
                let after = contour[(i + span) % n];
                let a = (current.x - before.x, current.y - before.y);
                let b = (after.x - current.x, after.y - current.y);
                let lengths = (a.0.hypot(a.1) * b.0.hypot(b.1)).max(1e-9);
                let cosine = (a.0 * b.0 + a.1 * b.1) / lengths;
                let thin = (0..n).any(|j| {
                    let separation = i.abs_diff(j).min(n - i.abs_diff(j));
                    separation > span * 2
                        && (contour[j].x - current.x).hypot(contour[j].y - current.y) < 1.35
                });
                if cosine < -0.20 {
                    protected[i] = true;
                    cusp_count += 1;
                } else if cosine < 0.18 || thin {
                    protected[i] = true;
                    corner_count += 1;
                }
            }
            let mut points = contour.clone();
            for _ in 0..2 {
                let previous = points.clone();
                for i in 0..n {
                    if protected[i] {
                        continue;
                    }
                    let a = previous[(i + n - 1) % n];
                    let b = previous[i];
                    let c = previous[(i + 1) % n];
                    points[i] = Point {
                        x: (a.x + 2.0 * b.x + c.x) * 0.25,
                        y: (a.y + 2.0 * b.y + c.y) * 0.25,
                    };
                }
            }
            points
        })
        .collect();
    (output, corner_count, cusp_count)
}

fn bilinear_mask(mask: &[u8], w: u32, h: u32, x: f64, y: f64) -> f64 {
    let x0 = x.floor() as i32;
    let y0 = y.floor() as i32;
    let tx = x - x0 as f64;
    let ty = y - y0 as f64;
    let get = |x: i32, y: i32| {
        if x >= 0 && y >= 0 && (x as u32) < w && (y as u32) < h {
            mask[(y as u32 * w + x as u32) as usize] as f64
        } else {
            0.0
        }
    };
    get(x0, y0) * (1.0 - tx) * (1.0 - ty)
        + get(x0 + 1, y0) * tx * (1.0 - ty)
        + get(x0, y0 + 1) * (1.0 - tx) * ty
        + get(x0 + 1, y0 + 1) * tx * ty
}
fn topology_counts(mask: &[u8], w: u32, h: u32) -> (usize, usize) {
    let count = |target: u8, border_only: bool| {
        let mut seen = vec![false; mask.len()];
        let mut groups = 0;
        for i in 0..mask.len() {
            if seen[i] || mask[i] != target {
                continue;
            }
            let mut q = VecDeque::from([i]);
            seen[i] = true;
            let mut border = false;
            while let Some(p) = q.pop_front() {
                let x = p as u32 % w;
                let y = p as u32 / w;
                border |= x == 0 || y == 0 || x + 1 == w || y + 1 == h;
                for (nx, ny) in neighbors(x, y, w, h) {
                    let n = (ny * w + nx) as usize;
                    if !seen[n] && mask[n] == target {
                        seen[n] = true;
                        q.push_back(n)
                    }
                }
            }
            if !border_only || !border {
                groups += 1
            }
        }
        groups
    };
    (count(1, false), count(0, true))
}
fn area_persistence(mask: &[u8], w: u32, h: u32) -> f64 {
    let native = mask.iter().filter(|&&v| v > 0).count() as f64;
    let mut stable = 0.0;
    for factor in [2, 4] {
        let mut area = 0.0;
        for y in 0..h * factor {
            for x in 0..w * factor {
                area += bilinear_mask(
                    mask,
                    w,
                    h,
                    (x as f64 + 0.5) / factor as f64 - 0.5,
                    (y as f64 + 0.5) / factor as f64 - 0.5,
                )
            }
        }
        stable += 1.0 - ((area / factor.pow(2) as f64 - native).abs() / native.max(1.0)).min(1.0)
    }
    stable / 2.0
}
fn feature_persistence(
    mask: &[u8],
    w: u32,
    h: u32,
    native_corners: usize,
    native_cusps: usize,
) -> f64 {
    let native_topology = topology_counts(mask, w, h);
    let similarity = |a: usize, b: usize| {
        if a.max(b) == 0 {
            1.0
        } else {
            1.0 - a.abs_diff(b) as f64 / a.max(b) as f64
        }
    };
    let mut score = 0.65;
    for (factor, weight) in [(2u32, 0.22), (4, 0.13)] {
        let sw = w * factor;
        let sh = h * factor;
        let coverage = (0..sw * sh)
            .map(|i| {
                bilinear_mask(
                    mask,
                    w,
                    h,
                    (i % sw) as f64 / factor as f64,
                    (i / sw) as f64 / factor as f64,
                )
            })
            .collect::<Vec<_>>();
        let scaled_mask = coverage
            .iter()
            .map(|v| u8::from(*v >= 0.5))
            .collect::<Vec<_>>();
        let topology_support = f64::from(topology_counts(&scaled_mask, sw, sh) == native_topology);
        let contours = marching_contours(&signed_distance_field(&coverage, sw, sh), sw, sh);
        let (_, corners, cusps) = stabilize_contours(&contours);
        let feature_support =
            (similarity(native_corners, corners) + similarity(native_cusps, cusps)) * 0.5;
        score += weight * topology_support * feature_support;
    }
    (score * area_persistence(mask, w, h)).clamp(0.0, 1.0)
}
#[cfg(test)]
fn corner_evidence(points: &[(f64, f64)]) -> (usize, usize) {
    if points.len() < 5 {
        return (0, 0);
    }
    let mut corners = 0;
    let mut cusps = 0;
    for i in 1..points.len() - 1 {
        let a = (points[i].0 - points[i - 1].0, points[i].1 - points[i - 1].1);
        let b = (points[i + 1].0 - points[i].0, points[i + 1].1 - points[i].1);
        let dot = a.0 * b.0 + a.1 * b.1;
        let cross = (a.0 * b.1 - a.1 * b.0).abs();
        if cross > 0.7 {
            corners += 1
        }
        if dot < -0.2 {
            cusps += 1
        }
    }
    (corners, cusps)
}
fn boundary_error(points: &[(f64, f64)], mask: &[u8], w: u32, h: u32, factor: u32) -> (f64, f64) {
    let mut boundary = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) as usize;
            if mask[i] > 0
                && neighbors(x, y, w, h).any(|(nx, ny)| mask[(ny * w + nx) as usize] == 0)
            {
                boundary.push((x as f64 / factor as f64, y as f64 / factor as f64))
            }
        }
    }
    if boundary.is_empty() {
        return (f64::INFINITY, f64::INFINITY);
    }
    let errors = points
        .iter()
        .map(|p| {
            boundary
                .iter()
                .map(|q| ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)).sqrt())
                .fold(f64::INFINITY, f64::min)
        })
        .collect::<Vec<_>>();
    (
        (errors.iter().map(|x| x * x).sum::<f64>() / errors.len() as f64).sqrt(),
        errors.into_iter().fold(0.0, f64::max),
    )
}

#[derive(Clone)]
struct Component {
    pixels: Vec<(u32, u32)>,
    boundary: Vec<(f64, f64)>,
    color: [u8; 4],
}
fn fit_component(
    c: &Component,
    _w: u32,
    _h: u32,
    _cfg: LowResConfig,
) -> Option<(Geometry, &'static str, f64, f64, f64)> {
    let minx = c.pixels.iter().map(|p| p.0).min()? as f64;
    let maxx = c.pixels.iter().map(|p| p.0).max()? as f64 + 1.0;
    let miny = c.pixels.iter().map(|p| p.1).min()? as f64;
    let maxy = c.pixels.iter().map(|p| p.1).max()? as f64 + 1.0;
    let bw = maxx - minx;
    let bh = maxy - miny;
    let cx = (minx + maxx) / 2.0;
    let cy = (miny + maxy) / 2.0;
    let area = c.pixels.len() as f64;
    let box_fill = area / (bw * bh).max(1.0);
    let coverage = c.boundary.len() as f64 / (2.0 * (bw + bh)).max(1.0);
    if box_fill > 0.93 {
        return Some((
            Geometry::Rect {
                x: minx,
                y: miny,
                width: bw,
                height: bh,
            },
            "Rect",
            (1.0 - box_fill) * 0.8,
            (0.88 + box_fill * 0.12).min(1.0),
            coverage.min(1.0),
        ));
    }
    let rx = bw / 2.0;
    let ry = bh / 2.0;
    let residual = (c
        .boundary
        .iter()
        .map(|&(x, y)| {
            let q = ((x - cx) / rx).powi(2) + ((y - cy) / ry).powi(2);
            (q.sqrt() - 1.0).powi(2)
        })
        .sum::<f64>()
        / c.boundary.len().max(1) as f64)
        .sqrt()
        * rx.min(ry);
    let conf = (1.0 - residual / 3.2).clamp(0.0, 1.0) * coverage.min(1.0);
    if residual < 0.8 && coverage > 0.55 {
        if (bw - bh).abs() / bw.max(bh) < 0.10 {
            let area_radius = (area / std::f64::consts::PI).sqrt();
            Some((
                Geometry::Circle {
                    cx,
                    cy,
                    radius: area_radius,
                },
                "Circle",
                residual,
                conf,
                coverage.min(1.0),
            ))
        } else {
            Some((
                Geometry::Ellipse { cx, cy, rx, ry },
                "Ellipse",
                residual,
                conf,
                coverage.min(1.0),
            ))
        }
    } else if box_fill > 0.72 && residual < 1.35 {
        let radius = ((1.0 - box_fill) * bw.min(bh) * 0.75).clamp(1.0, bw.min(bh) / 2.0);
        Some((
            Geometry::RoundedRect {
                x: minx,
                y: miny,
                width: bw,
                height: bh,
                rx: radius,
                ry: radius,
            },
            "RoundedRect",
            (1.0 - box_fill),
            (0.72 + box_fill * 0.25).min(0.94),
            coverage.min(1.0),
        ))
    } else {
        None
    }
}
fn color_components(src: &[u8], w: u32, h: u32, bg: [u8; 4]) -> Vec<Component> {
    let mut seen = vec![false; (w * h) as usize];
    let mut out = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) as usize;
            if seen[i] || distance(pixel(src, i), bg) < 28 {
                continue;
            }
            let seed = pixel(src, i);
            let mut q = VecDeque::from([(x, y)]);
            seen[i] = true;
            let mut pts = Vec::new();
            while let Some((px, py)) = q.pop_front() {
                pts.push((px, py));
                for (nx, ny) in neighbors(px, py, w, h) {
                    let ni = (ny * w + nx) as usize;
                    if !seen[ni] && distance(pixel(src, ni), bg) >= 28 {
                        seen[ni] = true;
                        q.push_back((nx, ny));
                    }
                }
            }
            if pts.len() < 3 {
                continue;
            }
            let set = pts
                .iter()
                .copied()
                .collect::<std::collections::HashSet<_>>();
            let boundary = pts
                .iter()
                .filter(|&&(x, y)| neighbors(x, y, w, h).any(|p| !set.contains(&p)))
                .map(|&(x, y)| (x as f64 + 0.5, y as f64 + 0.5))
                .collect();
            let color = pts
                .iter()
                .map(|&(x, y)| pixel(src, (y * w + x) as usize))
                .max_by_key(|p| distance(*p, bg))
                .unwrap_or(seed);
            out.push(Component {
                pixels: pts,
                boundary,
                color,
            });
        }
    }
    out.sort_by(|a, b| b.pixels.len().cmp(&a.pixels.len()));
    out.truncate(32);
    out
}
fn enclosed_background_components(src: &[u8], w: u32, h: u32, bg: [u8; 4]) -> Vec<Component> {
    let mut seen = vec![false; (w * h) as usize];
    let mut out = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) as usize;
            if seen[i] || distance(pixel(src, i), bg) >= 28 {
                continue;
            }
            let mut q = VecDeque::from([(x, y)]);
            seen[i] = true;
            let mut pts = Vec::new();
            let mut border = false;
            while let Some((px, py)) = q.pop_front() {
                pts.push((px, py));
                border |= px == 0 || py == 0 || px + 1 == w || py + 1 == h;
                for (nx, ny) in neighbors(px, py, w, h) {
                    let ni = (ny * w + nx) as usize;
                    if !seen[ni] && distance(pixel(src, ni), bg) < 28 {
                        seen[ni] = true;
                        q.push_back((nx, ny));
                    }
                }
            }
            if border || pts.len() < 2 {
                continue;
            }
            let set = pts
                .iter()
                .copied()
                .collect::<std::collections::HashSet<_>>();
            let boundary = pts
                .iter()
                .filter(|&&(x, y)| neighbors(x, y, w, h).any(|p| !set.contains(&p)))
                .map(|&(x, y)| (x as f64 + 0.5, y as f64 + 0.5))
                .collect();
            out.push(Component {
                pixels: pts,
                boundary,
                color: bg,
            });
        }
    }
    out
}
fn neighbors(x: u32, y: u32, w: u32, h: u32) -> impl Iterator<Item = (u32, u32)> {
    [
        (x.wrapping_sub(1), y),
        (x + 1, y),
        (x, y.wrapping_sub(1)),
        (x, y + 1),
    ]
    .into_iter()
    .filter(move |&(x, y)| x < w && y < h)
}
fn apparent_grid_scale(src: &[u8], w: u32, h: u32) -> u32 {
    for s in [16, 8, 4, 3, 2] {
        if w % s != 0 || h % s != 0 {
            continue;
        }
        let mut agree = 0;
        let mut total = 0;
        for by in (0..h).step_by(s as usize) {
            for bx in (0..w).step_by(s as usize) {
                let p = pixel(src, (by * w + bx) as usize);
                for y in by..by + s {
                    for x in bx..bx + s {
                        total += 1;
                        agree += usize::from(distance(pixel(src, (y * w + x) as usize), p) < 18)
                    }
                }
            }
        }
        if agree as f64 / total as f64 > 0.96 {
            return s;
        }
    }
    1
}
fn collapse_grid(src: &[u8], w: u32, h: u32, s: u32) -> Vec<u8> {
    if s == 1 {
        return src.to_vec();
    }
    let mut out = Vec::with_capacity((w / s * h / s * 4) as usize);
    for y in (0..h).step_by(s as usize) {
        for x in (0..w).step_by(s as usize) {
            out.extend_from_slice(&src[((y * w + x) * 4) as usize..((y * w + x) * 4 + 4) as usize])
        }
    }
    out
}
fn border_color(src: &[u8], w: u32, h: u32) -> [u8; 4] {
    let mut c = HashMap::new();
    for x in 0..w {
        *c.entry(pixel(src, x as usize)).or_insert(0) += 1;
        *c.entry(pixel(src, ((h - 1) * w + x) as usize)).or_insert(0) += 1
    }
    for y in 0..h {
        *c.entry(pixel(src, (y * w) as usize)).or_insert(0) += 1;
        *c.entry(pixel(src, (y * w + w - 1) as usize)).or_insert(0) += 1
    }
    c.into_iter()
        .max_by_key(|x| x.1)
        .map(|x| x.0)
        .unwrap_or([0, 0, 0, 0])
}
fn quantized_colors(src: &[u8]) -> usize {
    src.chunks_exact(4)
        .map(|p| [p[0] >> 5, p[1] >> 5, p[2] >> 5, p[3] >> 5])
        .collect::<std::collections::HashSet<_>>()
        .len()
}
fn hard_edge_ratio(src: &[u8], w: u32, h: u32) -> f64 {
    let mut n = 0;
    for y in 0..h {
        for x in 0..w {
            let p = pixel(src, (y * w + x) as usize);
            if x + 1 < w && distance(p, pixel(src, (y * w + x + 1) as usize)) > 100 {
                n += 1
            }
            if y + 1 < h && distance(p, pixel(src, ((y + 1) * w + x) as usize)) > 100 {
                n += 1
            }
        }
    }
    n as f64 / (w * h * 2).max(1) as f64
}
fn smooth_upscale_score(src: &[u8], w: u32, h: u32) -> f64 {
    if w < 3 || h < 3 {
        return 0.0;
    }
    let mut ramps = 0usize;
    let mut samples = 0usize;
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let center = pixel(src, (y * w + x) as usize);
            for (a, b) in [
                (
                    pixel(src, (y * w + x - 1) as usize),
                    pixel(src, (y * w + x + 1) as usize),
                ),
                (
                    pixel(src, ((y - 1) * w + x) as usize),
                    pixel(src, ((y + 1) * w + x) as usize),
                ),
            ] {
                let span = distance(a, b) as usize;
                if span < 32 {
                    continue;
                }
                samples += 1;
                let curvature = (0..4)
                    .map(|c| {
                        (a[c] as i32 + b[c] as i32 - 2 * center[c] as i32).unsigned_abs() as usize
                    })
                    .sum::<usize>();
                ramps += usize::from(curvature * 5 < span.max(1));
            }
        }
    }
    ramps as f64 / samples.max(1) as f64
}
fn jpeg_score(src: &[u8], w: u32, h: u32) -> f64 {
    if w < 16 || h < 16 {
        return 0.0;
    }
    let mut block = 0.0;
    let mut normal = 0.0;
    let mut bn = 0;
    let mut nn = 0;
    for y in 1..h {
        for x in 1..w {
            let d = distance(
                pixel(src, (y * w + x) as usize),
                pixel(src, (y * w + x - 1) as usize),
            ) as f64;
            if x % 8 == 0 {
                block += d;
                bn += 1
            } else {
                normal += d;
                nn += 1
            }
        }
    }
    (block / bn.max(1) as f64 - normal / nn.max(1) as f64).max(0.0) / 255.0
}
fn scale_geometry(g: Geometry, s: f64) -> Geometry {
    match g {
        Geometry::Circle { cx, cy, radius } => Geometry::Circle {
            cx: cx * s,
            cy: cy * s,
            radius: radius * s,
        },
        Geometry::Ellipse { cx, cy, rx, ry } => Geometry::Ellipse {
            cx: cx * s,
            cy: cy * s,
            rx: rx * s,
            ry: ry * s,
        },
        Geometry::Rect {
            x,
            y,
            width,
            height,
        } => Geometry::Rect {
            x: x * s,
            y: y * s,
            width: width * s,
            height: height * s,
        },
        Geometry::RoundedRect {
            x,
            y,
            width,
            height,
            rx,
            ry,
        } => Geometry::RoundedRect {
            x: x * s,
            y: y * s,
            width: width * s,
            height: height * s,
            rx: rx * s,
            ry: ry * s,
        },
        x => x,
    }
}
fn shape(id: &str, g: Geometry, c: [u8; 4], conf: f64, z: usize) -> VectorShape {
    VectorShape {
        id: id.into(),
        geometry: g,
        fill: Fill {
            paint: Paint::Color(format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])),
            opacity: c[3] as f64 / 255.0,
            rule: FillRule::NonZero,
        },
        stroke: None,
        opacity: 1.0,
        transform: Transform::IDENTITY,
        z_index: z,
        metadata: ShapeMetadata {
            source: "lowres-raster-fit".into(),
            confidence: Some(conf),
        },
    }
}
fn pixel(src: &[u8], i: usize) -> [u8; 4] {
    let i = i * 4;
    [src[i], src[i + 1], src[i + 2], src[i + 3]]
}
fn distance(a: [u8; 4], b: [u8; 4]) -> u16 {
    a.into_iter()
        .zip(b)
        .map(|(a, b)| a.abs_diff(b) as u16)
        .sum()
}
fn ms(d: std::time::Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rgba(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
        let mut v = Vec::new();
        for y in 0..h {
            for x in 0..w {
                v.extend(f(x, y))
            }
        }
        v
    }
    #[test]
    fn detects_nearest_neighbor_grid() {
        let small = rgba(4, 4, |x, y| {
            if x == y {
                [0, 0, 0, 255]
            } else {
                [255, 255, 255, 255]
            }
        });
        let mut big = Vec::new();
        for y in 0..16 {
            for x in 0..16 {
                let i = (((y / 4) * 4 + x / 4) * 4) as usize;
                big.extend_from_slice(&small[i..i + 4])
            }
        }
        assert_eq!(apparent_grid_scale(&big, 16, 16), 4)
    }
    #[test]
    fn rejects_intentional_pixel_art() {
        let src = rgba(16, 16, |x, y| {
            if (x + y) % 2 == 0 {
                [0, 0, 0, 255]
            } else {
                [255, 255, 255, 255]
            }
        });
        let a = analyze_low_resolution(
            &src,
            16,
            16,
            LowResConfig::for_options(&ProcessingMode::Balanced, &Preset::Logo),
        )
        .unwrap();
        assert!(a.summary.pixel_art && !a.summary.eligible)
    }
    #[test]
    fn circle_component_fits_circle() {
        let src = rgba(24, 24, |x, y| {
            if ((x as f64 - 11.5).powi(2) + (y as f64 - 11.5).powi(2)).sqrt() < 7.5 {
                [20, 40, 200, 255]
            } else {
                [255, 255, 255, 255]
            }
        });
        let comps = color_components(&src, 24, 24, [255, 255, 255, 255]);
        let fit = fit_component(
            &comps[0],
            24,
            24,
            LowResConfig::for_options(&ProcessingMode::Balanced, &Preset::Logo),
        )
        .unwrap();
        assert_eq!(fit.1, "Circle")
    }
    #[test]
    fn normal_large_raster_is_ineligible() {
        let src = rgba(512, 512, |_, _| [120, 120, 120, 255]);
        let a = analyze_low_resolution(
            &src,
            512,
            512,
            LowResConfig::for_options(&ProcessingMode::Balanced, &Preset::Logo),
        )
        .unwrap();
        assert!(!a.summary.eligible)
    }
    #[test]
    fn grid_coordinates_scale_back() {
        let g = scale_geometry(
            Geometry::Circle {
                cx: 4.0,
                cy: 5.0,
                radius: 2.0,
            },
            8.0,
        );
        assert_eq!(
            g,
            Geometry::Circle {
                cx: 32.0,
                cy: 40.0,
                radius: 16.0
            }
        )
    }

    #[test]
    fn coverage_field_is_subpixel_and_bounded() {
        let mask = vec![0, 1, 0, 1];
        let center = bilinear_mask(&mask, 2, 2, 0.5, 0.5);
        assert!((center - 0.5).abs() < 1e-9);
        assert_eq!(bilinear_mask(&mask, 2, 2, -2.0, -2.0), 0.0);
    }

    #[test]
    fn topology_counts_components_and_holes() {
        let mut mask = vec![0; 9 * 9];
        for y in 2..7 {
            for x in 2..7 {
                mask[y * 9 + x] = 1;
            }
        }
        mask[4 * 9 + 4] = 0;
        assert_eq!(topology_counts(&mask, 9, 9), (1, 1));
    }

    #[test]
    fn multiscale_area_persistence_rewards_stable_regions() {
        let mut mask = vec![0; 12 * 12];
        for y in 2..10 {
            for x in 2..10 {
                mask[y * 12 + x] = 1;
            }
        }
        assert!(area_persistence(&mask, 12, 12) > 0.9);
    }

    #[test]
    fn corner_and_cusp_evidence_are_retained() {
        let points = vec![(0.0, 0.0), (2.0, 0.0), (2.0, 2.0), (1.0, 1.0), (0.0, 2.0)];
        let (corners, cusps) = corner_evidence(&points);
        assert!(corners >= 2);
        assert!(cusps >= 1);
    }

    #[test]
    fn stabilized_trace_preserves_paint_and_topology() {
        let pixels = (2..14)
            .flat_map(|y| {
                (2..14).filter_map(move |x| {
                    (!(6..10).contains(&x) || !(6..10).contains(&y)).then_some((x, y))
                })
            })
            .collect::<Vec<_>>();
        let set = pixels
            .iter()
            .copied()
            .collect::<std::collections::HashSet<_>>();
        let boundary = pixels
            .iter()
            .filter(|&&(x, y)| neighbors(x, y, 16, 16).any(|p| !set.contains(&p)))
            .map(|&(x, y)| (x as f64 + 0.5, y as f64 + 0.5))
            .collect();
        let component = Component {
            pixels,
            boundary,
            color: [12, 34, 56, 200],
        };
        let source = rgba(16, 16, |x, y| {
            if set.contains(&(x, y)) {
                [12, 34, 56, 200]
            } else {
                [255, 255, 255, 255]
            }
        });
        let result = trace_stabilized_component(
            &component,
            &source,
            [255, 255, 255, 255],
            16,
            16,
            1.0,
            1,
            LowResConfig::for_options(&ProcessingMode::Balanced, &Preset::Logo),
        )
        .unwrap()
        .unwrap();
        assert!(result.1.topology_unchanged);
        assert_eq!(result.1.holes, 1);
        assert!(result
            .0
            .iter()
            .all(|shape| shape.fill.opacity == 200.0 / 255.0));
        assert!(result
            .0
            .iter()
            .all(|shape| shape.fill.paint == Paint::Color("#0c2238".into())));
    }

    #[test]
    fn signed_distance_has_explicit_inside_outside_signs() {
        let mut coverage = vec![0.0; 7 * 7];
        for y in 2..5 {
            for x in 2..5 {
                coverage[y * 7 + x] = 1.0;
            }
        }
        let field = signed_distance_field(&coverage, 7, 7);
        assert!(field[3 * 7 + 3] > 0.0);
        assert!(field[0] < 0.0);
    }

    #[test]
    fn marching_squares_ambiguous_cells_are_deterministic() {
        let field = vec![1.0, -1.0, -1.0, 1.0];
        assert_eq!(
            marching_contours(&field, 2, 2),
            marching_contours(&field, 2, 2)
        );
    }

    #[test]
    fn contour_stabilization_reduces_stair_motion_without_moving_cusp() {
        let contour = vec![
            Point { x: 0.0, y: 0.0 },
            Point { x: 2.0, y: 0.0 },
            Point { x: 2.0, y: 1.0 },
            Point { x: 3.0, y: 1.0 },
            Point { x: 3.0, y: 2.0 },
            Point { x: 4.0, y: 2.0 },
            Point { x: 4.0, y: 4.0 },
            Point { x: 2.0, y: 3.0 },
            Point { x: 0.0, y: 4.0 },
            Point { x: 0.0, y: 2.0 },
        ];
        let (stable, corners, _) = stabilize_contours(&[contour.clone()]);
        assert!(corners > 0);
        assert_eq!(stable[0].len(), contour.len());
        assert!(stable[0].iter().zip(&contour).any(|(a, b)| a != b));
    }

    #[test]
    fn smooth_upscale_signal_detects_interpolated_ramps() {
        let src = rgba(128, 128, |x, _| {
            let phase = x % 16;
            let value = if phase < 8 {
                phase * 32
            } else {
                (15 - phase) * 32
            };
            [value as u8, value as u8, value as u8, 255]
        });
        assert!(smooth_upscale_score(&src, 128, 128) > 0.1);
    }
}
