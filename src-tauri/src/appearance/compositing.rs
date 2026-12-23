//! Bounded reconstruction of independently observable source-over layers.
//!
//! RGBA samples are straight-alpha bytes. Source-over prediction converts them
//! to encoded-sRGB premultiplied values, composites, then unpremultiplies. This
//! matches the SVG/resvg behavior covered by the renderer fixture test below;
//! no linear-light assumption is made for ordinary SVG opacity compositing.

use crate::timing::Instant;
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::{
    semantic::{shape_bounds, Bounds},
    svg::scene::{Geometry, Paint, SvgSerializationOptions, VectorDocument, VectorShape},
    validation::{compare_rgba, render_svg, FidelityWeights, RgbaRaster},
    vectorization::ProcessingMode,
};

const CACHE_LIMIT: usize = 32;
const MAX_ELIGIBLE_SHAPES: usize = 6;
const MAX_SOURCE_PIXELS: usize = 4_000_000;
static CACHE: OnceLock<Mutex<VecDeque<(String, (VectorDocument, CompositingSummary))>>> =
    OnceLock::new();

#[derive(Clone, Copy, Debug)]
pub struct CompositingConfig {
    pub minimum_exclusive_ratio: f64,
    pub minimum_exclusive_pixels: usize,
    pub minimum_overlap_pixels: usize,
    pub maximum_alpha_mad: f64,
    pub minimum_paint_confidence: f64,
    pub minimum_overlap_agreement: f64,
    pub minimum_global_improvement: f64,
    pub minimum_local_improvement: f64,
    pub maximum_exclusive_error_increase: f64,
    pub refinement_alpha_step: f64,
    pub raster_candidates: usize,
    pub allow_reverse_order: bool,
}

impl CompositingConfig {
    pub fn for_mode(mode: &ProcessingMode) -> Self {
        match mode {
            ProcessingMode::Fast => Self {
                minimum_exclusive_ratio: 0.30,
                minimum_exclusive_pixels: 96,
                minimum_overlap_pixels: 64,
                maximum_alpha_mad: 0.012,
                minimum_paint_confidence: 0.95,
                minimum_overlap_agreement: 0.96,
                minimum_global_improvement: 0.10,
                minimum_local_improvement: 0.15,
                maximum_exclusive_error_increase: 0.005,
                refinement_alpha_step: 0.0,
                raster_candidates: 1,
                allow_reverse_order: false,
            },
            ProcessingMode::Balanced => Self {
                minimum_exclusive_ratio: 0.12,
                minimum_exclusive_pixels: 48,
                minimum_overlap_pixels: 32,
                maximum_alpha_mad: 0.025,
                minimum_paint_confidence: 0.88,
                minimum_overlap_agreement: 0.90,
                minimum_global_improvement: 0.03,
                minimum_local_improvement: 0.05,
                maximum_exclusive_error_increase: 0.012,
                refinement_alpha_step: 0.01,
                raster_candidates: 3,
                allow_reverse_order: true,
            },
            ProcessingMode::MaxPrecision => Self {
                minimum_exclusive_ratio: 0.15,
                minimum_exclusive_pixels: 80,
                minimum_overlap_pixels: 48,
                maximum_alpha_mad: 0.015,
                minimum_paint_confidence: 0.93,
                minimum_overlap_agreement: 0.94,
                minimum_global_improvement: 0.02,
                minimum_local_improvement: 0.04,
                maximum_exclusive_error_increase: 0.007,
                refinement_alpha_step: 0.005,
                raster_candidates: 4,
                allow_reverse_order: true,
            },
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LayerEvidence {
    pub shape_id: String,
    pub exclusive_area_ratio: f64,
    pub exclusive_pixels: usize,
    pub color: String,
    pub opacity: f64,
    pub alpha_mad: f64,
    pub color_mad: f64,
    pub confidence: f64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompositeDiagnostic {
    pub group_id: usize,
    pub shape_ids: Vec<String>,
    pub overlap_pixels: usize,
    pub layers: Vec<LayerEvidence>,
    pub original_order: Vec<String>,
    pub final_order: Vec<String>,
    pub overlap_agreement: f64,
    pub overlap_perceptual_before: f64,
    pub overlap_perceptual_after: f64,
    pub overlap_alpha_before: f64,
    pub overlap_alpha_after: f64,
    pub local_fidelity_before: f64,
    pub local_fidelity_after: f64,
    pub global_fidelity_before: f64,
    pub global_fidelity_after: f64,
    pub accepted: bool,
    pub reason: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompositingSummary {
    pub overlap_graph_time_ms: f64,
    pub evidence_analysis_time_ms: f64,
    pub candidate_solving_time_ms: f64,
    pub raster_validation_time_ms: f64,
    pub cache_hits: usize,
    pub groups_evaluated: usize,
    pub groups_reconstructed: usize,
    pub skip_reason: Option<String>,
    pub diagnostics: Vec<CompositeDiagnostic>,
}

#[derive(Clone, Copy, Debug)]
struct PaintEstimate {
    rgb: [u8; 3],
    alpha: f64,
    alpha_mad: f64,
    color_mad: f64,
    confidence: f64,
}

#[derive(Clone, Debug)]
struct PairAnalysis {
    a: usize,
    b: usize,
    mask_a: Arc<Vec<u8>>,
    mask_b: Arc<Vec<u8>>,
    exclusive_a: Vec<usize>,
    exclusive_b: Vec<usize>,
    overlap: Vec<usize>,
    estimate_a: PaintEstimate,
    estimate_b: PaintEstimate,
    background: [u8; 4],
}

#[derive(Clone, Copy, Debug)]
struct AnalyticCandidate {
    alpha_a: f64,
    alpha_b: f64,
    reverse: bool,
    error: f64,
    agreement: f64,
}

pub fn reconstruct_compositing(
    document: &mut VectorDocument,
    source: &[u8],
    width: u32,
    height: u32,
    config: CompositingConfig,
) -> Result<CompositingSummary, String> {
    let key = digest(
        format!(
            "{}|{}|{:?}",
            digest(source),
            document.to_svg(SvgSerializationOptions::default()),
            config
        )
        .as_bytes(),
    );
    if let Some((cached_document, mut summary)) = cache_get(&key) {
        *document = cached_document;
        summary.cache_hits += 1;
        return Ok(summary);
    }

    let mut graph_time = Duration::ZERO;
    let mut evidence_time = Duration::ZERO;
    let mut solving_time = Duration::ZERO;
    let mut raster_time = Duration::ZERO;
    let mut diagnostics = Vec::new();
    let mut reconstructed = 0;
    let pixels = width as usize * height as usize;
    if pixels == 0 || pixels > MAX_SOURCE_PIXELS || source.len() != pixels * 4 {
        let summary = empty_summary("Source exceeds the bounded compositing analysis limit");
        cache_put(key, document.clone(), summary.clone());
        return Ok(summary);
    }

    let graph_started = Instant::now();
    let eligible: Vec<usize> = document
        .shapes
        .iter()
        .enumerate()
        .filter(|(_, shape)| eligible_shape(shape) && !canvas_background(document, shape))
        .map(|(index, _)| index)
        .take(MAX_ELIGIBLE_SHAPES + 1)
        .collect();
    if eligible.len() > MAX_ELIGIBLE_SHAPES {
        let summary = empty_summary("Too many potentially interacting shapes for bounded solving");
        cache_put(key, document.clone(), summary.clone());
        return Ok(summary);
    }
    let mut pairs = Vec::new();
    for (position, &a) in eligible.iter().enumerate() {
        for &b in &eligible[position + 1..] {
            if paint_bounds(&document.shapes[a])
                .zip(paint_bounds(&document.shapes[b]))
                .is_some_and(|(a, b)| bounds_overlap(a, b))
            {
                pairs.push((a, b));
            }
        }
    }
    graph_time += graph_started.elapsed();

    let mut used = BTreeSet::new();
    let mut masks: BTreeMap<usize, Arc<Vec<u8>>> = BTreeMap::new();
    let mut baseline_render: Option<RgbaRaster> = None;
    let mut baseline_global = None;
    let background = estimate_canvas_background(source, width, height);
    for (group_id, (a, b)) in pairs.into_iter().enumerate() {
        if used.contains(&a) || used.contains(&b) {
            continue;
        }
        let evidence_started = Instant::now();
        if let std::collections::btree_map::Entry::Vacant(entry) = masks.entry(a) {
            entry.insert(Arc::new(render_mask(document, a, width, height)?));
        }
        if let std::collections::btree_map::Entry::Vacant(entry) = masks.entry(b) {
            entry.insert(Arc::new(render_mask(document, b, width, height)?));
        }
        let mask_a = masks[&a].clone();
        let mask_b = masks[&b].clone();
        let regions = extract_regions(&mask_a, &mask_b, width, height);
        let triple = eligible.iter().copied().any(|other| {
            if other == a || other == b {
                return false;
            }
            let Some(ob) = paint_bounds(&document.shapes[other]) else {
                return false;
            };
            let pair_bounds = paint_bounds(&document.shapes[a])
                .zip(paint_bounds(&document.shapes[b]))
                .map(|(x, y)| bounds_intersection(x, y));
            pair_bounds
                .flatten()
                .is_some_and(|value| bounds_overlap(value, ob))
        });
        let mut rejection = None;
        if triple {
            rejection = Some("Retained: three-way overlap is outside the two-layer solver".into());
        }
        if regions.2.len() < config.minimum_overlap_pixels {
            rejection = Some("Retained: no meaningful shared-coverage region".into());
        }
        let total_a = core_count(&mask_a, width, height).max(1);
        let total_b = core_count(&mask_b, width, height).max(1);
        let ratio_a = regions.0.len() as f64 / total_a as f64;
        let ratio_b = regions.1.len() as f64 / total_b as f64;
        if regions.0.len() < config.minimum_exclusive_pixels
            || regions.1.len() < config.minimum_exclusive_pixels
            || ratio_a < config.minimum_exclusive_ratio
            || ratio_b < config.minimum_exclusive_ratio
        {
            rejection = Some(format!(
                "Retained: insufficient exclusive evidence ({:.1}% / {:.1}%)",
                ratio_a * 100.0,
                ratio_b * 100.0
            ));
        }
        let estimate_a = estimate_paint(
            source,
            &regions.0,
            existing_alpha(&document.shapes[a]),
            background,
            config,
        );
        let estimate_b = estimate_paint(
            source,
            &regions.1,
            existing_alpha(&document.shapes[b]),
            background,
            config,
        );
        if estimate_a.is_none() || estimate_b.is_none() {
            rejection =
                Some("Retained: independent paint or opacity evidence is ill-conditioned".into());
        }
        evidence_time += evidence_started.elapsed();
        if let Some(reason) = rejection {
            diagnostics.push(rejected_diagnostic(
                group_id + 1,
                document,
                a,
                b,
                regions.2.len(),
                ratio_a,
                ratio_b,
                regions.0.len(),
                regions.1.len(),
                estimate_a,
                estimate_b,
                reason,
            ));
            continue;
        }
        let analysis = PairAnalysis {
            a,
            b,
            mask_a,
            mask_b,
            exclusive_a: regions.0,
            exclusive_b: regions.1,
            overlap: regions.2,
            estimate_a: estimate_a.unwrap(),
            estimate_b: estimate_b.unwrap(),
            background,
        };
        if analysis.estimate_a.confidence < config.minimum_paint_confidence
            || analysis.estimate_b.confidence < config.minimum_paint_confidence
        {
            diagnostics.push(rejected_from_analysis(
                group_id + 1,
                document,
                &analysis,
                "Retained: paint confidence below the configured threshold",
            ));
            continue;
        }

        let solving_started = Instant::now();
        let candidates = analytic_candidates(source, &analysis, config);
        solving_time += solving_started.elapsed();
        let Some(best_analytic) = candidates.first().copied() else {
            diagnostics.push(rejected_from_analysis(
                group_id + 1,
                document,
                &analysis,
                "Retained: normal source-over prediction did not agree with the overlap",
            ));
            continue;
        };
        if best_analytic.agreement < config.minimum_overlap_agreement {
            diagnostics.push(rejected_from_analysis(
                group_id + 1,
                document,
                &analysis,
                "Retained: overlap agreement below the configured threshold",
            ));
            continue;
        }

        let raster_started = Instant::now();
        if baseline_render.is_none() {
            let rendered = render_svg(
                &document.to_svg(SvgSerializationOptions::default()),
                width,
                height,
            )?;
            baseline_global = Some(
                compare_rgba(
                    source,
                    &rendered.pixels,
                    width,
                    height,
                    FidelityWeights::default(),
                )?
                .raster_fidelity,
            );
            baseline_render = Some(rendered);
        }
        let baseline = baseline_render.as_ref().unwrap();
        let baseline_global_value = baseline_global.unwrap();
        let bounds = paint_bounds(&document.shapes[a])
            .zip(paint_bounds(&document.shapes[b]))
            .map(|(x, y)| union_bounds(x, y).expanded(2.5));
        let crop = bounds.and_then(|value| pixel_region(document, value, width, height));
        let baseline_local = crop
            .map(|region| compare_crop(source, &baseline.pixels, width, region))
            .transpose()?
            .unwrap_or(baseline_global_value);
        let before_overlap = region_metrics(source, &baseline.pixels, &analysis.overlap)?;
        let before_exclusive = region_absolute_error(
            source,
            &baseline.pixels,
            analysis
                .exclusive_a
                .iter()
                .chain(&analysis.exclusive_b)
                .copied(),
        );
        let original_order = ordered_ids(document, a, b);
        let mut accepted = None;
        for candidate in candidates.into_iter().take(config.raster_candidates) {
            let mut candidate_document = document.clone();
            apply_estimate(
                &mut candidate_document.shapes[a],
                analysis.estimate_a.rgb,
                candidate.alpha_a,
            );
            apply_estimate(
                &mut candidate_document.shapes[b],
                analysis.estimate_b.rgb,
                candidate.alpha_b,
            );
            if candidate.reverse {
                let za = candidate_document.shapes[a].z_index;
                candidate_document.shapes[a].z_index = candidate_document.shapes[b].z_index;
                candidate_document.shapes[b].z_index = za;
            }
            let rendered = render_svg(
                &candidate_document.to_svg(SvgSerializationOptions::default()),
                width,
                height,
            )?;
            let global = compare_rgba(
                source,
                &rendered.pixels,
                width,
                height,
                FidelityWeights::default(),
            )?
            .raster_fidelity;
            let local = crop
                .map(|region| compare_crop(source, &rendered.pixels, width, region))
                .transpose()?
                .unwrap_or(global);
            let after_overlap = region_metrics(source, &rendered.pixels, &analysis.overlap)?;
            let after_exclusive = region_absolute_error(
                source,
                &rendered.pixels,
                analysis
                    .exclusive_a
                    .iter()
                    .chain(&analysis.exclusive_b)
                    .copied(),
            );
            if global - baseline_global_value >= config.minimum_global_improvement
                && local - baseline_local >= config.minimum_local_improvement
                && after_exclusive - before_exclusive <= config.maximum_exclusive_error_increase
                && after_overlap.0 <= before_overlap.0
                && after_overlap.1 <= before_overlap.1 + 1e-9
            {
                accepted = Some((
                    candidate_document,
                    rendered,
                    global,
                    local,
                    after_overlap,
                    candidate,
                ));
                break;
            }
        }
        raster_time += raster_started.elapsed();
        if let Some((candidate_document, rendered, global, local, after_overlap, candidate)) =
            accepted
        {
            *document = candidate_document;
            baseline_render = Some(rendered);
            baseline_global = Some(global);
            reconstructed += 1;
            used.insert(a);
            used.insert(b);
            diagnostics.push(accepted_diagnostic(
                group_id + 1,
                document,
                &analysis,
                original_order,
                candidate,
                before_overlap,
                after_overlap,
                baseline_local,
                local,
                baseline_global_value,
                global,
            ));
        } else {
            diagnostics.push(rejected_from_analysis(
                group_id + 1,
                document,
                &analysis,
                "Retained: candidate did not improve overlap, local, and global raster evidence",
            ));
        }
    }

    let summary = CompositingSummary {
        overlap_graph_time_ms: graph_time.as_secs_f64() * 1000.0,
        evidence_analysis_time_ms: evidence_time.as_secs_f64() * 1000.0,
        candidate_solving_time_ms: solving_time.as_secs_f64() * 1000.0,
        raster_validation_time_ms: raster_time.as_secs_f64() * 1000.0,
        cache_hits: 0,
        groups_evaluated: diagnostics.len(),
        groups_reconstructed: reconstructed,
        skip_reason: None,
        diagnostics,
    };
    cache_put(key, document.clone(), summary.clone());
    Ok(summary)
}

fn eligible_shape(shape: &VectorShape) -> bool {
    if shape.opacity < 0.999_999 || !shape.transform.a.is_finite() {
        return false;
    }
    let fill = shape.fill.paint != Paint::None;
    let stroke = shape
        .stroke
        .as_ref()
        .is_some_and(|value| value.paint != Paint::None);
    fill ^ stroke
        && matches!(
            shape.geometry,
            Geometry::Circle { .. }
                | Geometry::Ellipse { .. }
                | Geometry::Rect { .. }
                | Geometry::RoundedRect { .. }
                | Geometry::Polygon { .. }
                | Geometry::Path(_)
                | Geometry::Line { .. }
                | Geometry::Polyline { .. }
        )
}

fn canvas_background(document: &VectorDocument, shape: &VectorShape) -> bool {
    shape.stroke.is_none()
        && shape.fill.paint != Paint::None
        && shape.fill.opacity >= 0.999
        && shape_bounds(shape).is_some_and(|bounds| {
            bounds.width >= document.view_box.width * 0.98
                && bounds.height >= document.view_box.height * 0.98
        })
}

fn paint_bounds(shape: &VectorShape) -> Option<Bounds> {
    let bounds = shape_bounds(shape)?;
    if shape.fill.paint == Paint::None {
        let expansion = shape.stroke.as_ref()?.width * 0.5;
        Some(bounds.expanded(expansion))
    } else {
        Some(bounds)
    }
}

fn existing_alpha(shape: &VectorShape) -> f64 {
    if shape.fill.paint != Paint::None {
        shape.fill.opacity
    } else {
        shape.stroke.as_ref().map_or(1.0, |stroke| stroke.opacity)
    }
}

fn apply_estimate(shape: &mut VectorShape, rgb: [u8; 3], alpha: f64) {
    let paint = Paint::Color(hex(rgb));
    if shape.fill.paint != Paint::None {
        shape.fill.paint = paint;
        shape.fill.opacity = alpha;
    } else if let Some(stroke) = &mut shape.stroke {
        stroke.paint = paint;
        stroke.opacity = alpha;
    }
    shape.metadata.source = "compositing-reconstruction".into();
}

fn render_mask(
    document: &VectorDocument,
    index: usize,
    width: u32,
    height: u32,
) -> Result<Vec<u8>, String> {
    let mut shape = document.shapes[index].clone();
    shape.opacity = 1.0;
    if shape.fill.paint != Paint::None {
        shape.fill.paint = Paint::Color("#ffffff".into());
        shape.fill.opacity = 1.0;
        shape.stroke = None;
    } else if let Some(stroke) = &mut shape.stroke {
        stroke.paint = Paint::Color("#ffffff".into());
        stroke.opacity = 1.0;
    }
    shape.z_index = 0;
    let isolated = VectorDocument {
        width: document.width,
        height: document.height,
        view_box: document.view_box,
        shapes: vec![shape],
    };
    let rendered = render_svg(
        &isolated.to_svg(SvgSerializationOptions::default()),
        width,
        height,
    )?;
    Ok(rendered
        .pixels
        .chunks_exact(4)
        .map(|pixel| pixel[3])
        .collect())
}

fn extract_regions(
    a: &[u8],
    b: &[u8],
    width: u32,
    height: u32,
) -> (Vec<usize>, Vec<usize>, Vec<usize>) {
    let mut only_a = Vec::new();
    let mut only_b = Vec::new();
    let mut overlap = Vec::new();
    for y in 1..height.saturating_sub(1) as usize {
        for x in 1..width.saturating_sub(1) as usize {
            let index = y * width as usize + x;
            let core_a = core(a, width as usize, index);
            let core_b = core(b, width as usize, index);
            if core_a && core_b {
                overlap.push(index);
            } else if core_a && b[index] <= 4 {
                only_a.push(index);
            } else if core_b && a[index] <= 4 {
                only_b.push(index);
            }
        }
    }
    (only_a, only_b, overlap)
}

fn core(mask: &[u8], width: usize, index: usize) -> bool {
    let offsets = [
        index - width - 1,
        index - width,
        index - width + 1,
        index - 1,
        index,
        index + 1,
        index + width - 1,
        index + width,
        index + width + 1,
    ];
    offsets.into_iter().all(|value| mask[value] >= 250)
}

fn core_count(mask: &[u8], width: u32, height: u32) -> usize {
    (1..height.saturating_sub(1) as usize)
        .flat_map(|y| (1..width.saturating_sub(1) as usize).map(move |x| y * width as usize + x))
        .filter(|index| core(mask, width as usize, *index))
        .count()
}

fn estimate_paint(
    source: &[u8],
    indices: &[usize],
    existing: f64,
    background: [u8; 4],
    config: CompositingConfig,
) -> Option<PaintEstimate> {
    if indices.len() < config.minimum_exclusive_pixels {
        return None;
    }
    let mut alpha_values: Vec<f64> = indices
        .iter()
        .map(|index| f64::from(source[index * 4 + 3]) / 255.0)
        .collect();
    let observed_alpha = median(&mut alpha_values);
    let alpha = if observed_alpha < 0.985 {
        observed_alpha
    } else if (0.08..=0.98).contains(&existing) {
        existing
    } else {
        return None;
    };
    if !(0.08..=0.98).contains(&alpha) {
        return None;
    }
    let mut alpha_deviation: Vec<f64> = alpha_values
        .iter()
        .map(|value| (value - observed_alpha).abs())
        .collect();
    let alpha_mad = median(&mut alpha_deviation);
    if alpha_mad > config.maximum_alpha_mad {
        return None;
    }
    let mut rgb = [0; 3];
    let mut channel_mads = [0.0; 3];
    for channel in 0..3 {
        let mut values: Vec<u8> = indices
            .iter()
            .filter(|index| {
                (f64::from(source[*index * 4 + 3]) / 255.0 - observed_alpha).abs() <= 0.04
            })
            .map(|index| source[index * 4 + channel])
            .collect();
        values.sort_unstable();
        let observed = *values.get(values.len() / 2)?;
        rgb[channel] = if observed_alpha >= 0.985 && background[3] >= 250 {
            let value =
                (f64::from(observed) - (1.0 - alpha) * f64::from(background[channel])) / alpha;
            if !(-3.0..=258.0).contains(&value) || !value.is_finite() {
                return None;
            }
            value.clamp(0.0, 255.0).round() as u8
        } else {
            observed
        };
        let mut deviations: Vec<f64> = values
            .iter()
            .map(|value| f64::from(value.abs_diff(observed)) / 255.0)
            .collect();
        channel_mads[channel] = median(&mut deviations);
    }
    if background[3] >= 250
        && rgb
            .iter()
            .zip(background)
            .map(|(a, b)| u16::from(a.abs_diff(b)))
            .sum::<u16>()
            < 12
    {
        return None;
    }
    let color_mad = channel_mads.into_iter().sum::<f64>() / 3.0;
    let stability = (1.0 - alpha_mad / config.maximum_alpha_mad.max(1e-9)).clamp(0.0, 1.0);
    let color_stability = (1.0 - color_mad / 0.04).clamp(0.0, 1.0);
    let sample_score =
        (indices.len() as f64 / (config.minimum_exclusive_pixels * 4) as f64).clamp(0.0, 1.0);
    Some(PaintEstimate {
        rgb,
        alpha,
        alpha_mad,
        color_mad,
        confidence: (0.70 + 0.14 * stability + 0.10 * color_stability + 0.06 * sample_score)
            .min(0.999),
    })
}

fn analytic_candidates(
    source: &[u8],
    analysis: &PairAnalysis,
    config: CompositingConfig,
) -> Vec<AnalyticCandidate> {
    let offsets: &[f64] = if config.refinement_alpha_step > 0.0 {
        &[-1.0, 0.0, 1.0]
    } else {
        &[0.0]
    };
    let mut candidates = Vec::new();
    for da in offsets {
        for db in offsets {
            for reverse in [false, true] {
                if reverse && !config.allow_reverse_order {
                    continue;
                }
                let alpha_a = (analysis.estimate_a.alpha + da * config.refinement_alpha_step)
                    .clamp(0.08, 0.98);
                let alpha_b = (analysis.estimate_b.alpha + db * config.refinement_alpha_step)
                    .clamp(0.08, 0.98);
                let top = if reverse {
                    (analysis.estimate_a.rgb, alpha_a)
                } else {
                    (analysis.estimate_b.rgb, alpha_b)
                };
                let bottom = if reverse {
                    (analysis.estimate_b.rgb, alpha_b)
                } else {
                    (analysis.estimate_a.rgb, alpha_a)
                };
                let bottom_composite = source_over(
                    [bottom.0[0], bottom.0[1], bottom.0[2], alpha_byte(bottom.1)],
                    analysis.background,
                );
                let predicted = source_over(
                    [top.0[0], top.0[1], top.0[2], alpha_byte(top.1)],
                    bottom_composite,
                );
                let error = analysis
                    .overlap
                    .iter()
                    .map(|index| pixel_error(pixel(source, *index), predicted))
                    .sum::<f64>()
                    / analysis.overlap.len().max(1) as f64;
                candidates.push(AnalyticCandidate {
                    alpha_a,
                    alpha_b,
                    reverse,
                    error,
                    agreement: (1.0 - error).clamp(0.0, 1.0),
                });
            }
        }
    }
    candidates.sort_by(|a, b| a.error.total_cmp(&b.error));
    candidates.dedup_by(|a, b| {
        (a.alpha_a - b.alpha_a).abs() < 1e-9
            && (a.alpha_b - b.alpha_b).abs() < 1e-9
            && a.reverse == b.reverse
    });
    candidates
}

/// Straight-alpha, encoded-sRGB source-over. Alpha-zero RGB is normalized to zero.
pub fn source_over(foreground: [u8; 4], background: [u8; 4]) -> [u8; 4] {
    let af = f64::from(foreground[3]) / 255.0;
    let ab = f64::from(background[3]) / 255.0;
    let ao = af + ab * (1.0 - af);
    if ao <= 1e-12 {
        return [0, 0, 0, 0];
    }
    let mut output = [0; 4];
    for channel in 0..3 {
        let premultiplied = f64::from(foreground[channel]) / 255.0 * af
            + f64::from(background[channel]) / 255.0 * ab * (1.0 - af);
        output[channel] = (premultiplied / ao * 255.0).round().clamp(0.0, 255.0) as u8;
    }
    output[3] = (ao * 255.0).round().clamp(0.0, 255.0) as u8;
    output
}

fn pixel_error(a: [u8; 4], b: [u8; 4]) -> f64 {
    let aa = f64::from(a[3]) / 255.0;
    let ab = f64::from(b[3]) / 255.0;
    let mut error = (aa - ab).abs();
    for channel in 0..3 {
        error += (f64::from(a[channel]) / 255.0 * aa - f64::from(b[channel]) / 255.0 * ab).abs();
    }
    error / 4.0
}

fn region_metrics(source: &[u8], rendered: &[u8], indices: &[usize]) -> Result<(f64, f64), String> {
    if indices.is_empty() {
        return Ok((1.0, 1.0));
    }
    let mut a = Vec::with_capacity(indices.len() * 4);
    let mut b = Vec::with_capacity(indices.len() * 4);
    for index in indices {
        a.extend_from_slice(&source[index * 4..index * 4 + 4]);
        b.extend_from_slice(&rendered[index * 4..index * 4 + 4]);
    }
    let metrics = compare_rgba(&a, &b, indices.len() as u32, 1, FidelityWeights::default())?;
    Ok((metrics.perceptual_color_error, metrics.alpha_error))
}

fn region_absolute_error(
    source: &[u8],
    rendered: &[u8],
    indices: impl Iterator<Item = usize>,
) -> f64 {
    let mut sum = 0.0;
    let mut count = 0usize;
    for index in indices {
        sum += pixel_error(pixel(source, index), pixel(rendered, index));
        count += 1;
    }
    sum / count.max(1) as f64
}

fn rejected_diagnostic(
    group_id: usize,
    document: &VectorDocument,
    a: usize,
    b: usize,
    overlap: usize,
    ratio_a: f64,
    ratio_b: f64,
    exclusive_a: usize,
    exclusive_b: usize,
    estimate_a: Option<PaintEstimate>,
    estimate_b: Option<PaintEstimate>,
    reason: String,
) -> CompositeDiagnostic {
    let mut layers = Vec::new();
    if let Some(value) = estimate_a {
        layers.push(layer_evidence(
            &document.shapes[a],
            ratio_a,
            exclusive_a,
            value,
        ));
    }
    if let Some(value) = estimate_b {
        layers.push(layer_evidence(
            &document.shapes[b],
            ratio_b,
            exclusive_b,
            value,
        ));
    }
    CompositeDiagnostic {
        group_id,
        shape_ids: vec![document.shapes[a].id.clone(), document.shapes[b].id.clone()],
        overlap_pixels: overlap,
        layers,
        original_order: ordered_ids(document, a, b),
        final_order: ordered_ids(document, a, b),
        overlap_agreement: 0.0,
        overlap_perceptual_before: 0.0,
        overlap_perceptual_after: 0.0,
        overlap_alpha_before: 0.0,
        overlap_alpha_after: 0.0,
        local_fidelity_before: 0.0,
        local_fidelity_after: 0.0,
        global_fidelity_before: 0.0,
        global_fidelity_after: 0.0,
        accepted: false,
        reason,
    }
}

fn rejected_from_analysis(
    group_id: usize,
    document: &VectorDocument,
    analysis: &PairAnalysis,
    reason: &str,
) -> CompositeDiagnostic {
    rejected_diagnostic(
        group_id,
        document,
        analysis.a,
        analysis.b,
        analysis.overlap.len(),
        analysis.exclusive_a.len() as f64
            / core_count(
                &analysis.mask_a,
                document.width as u32,
                document.height as u32,
            )
            .max(1) as f64,
        analysis.exclusive_b.len() as f64
            / core_count(
                &analysis.mask_b,
                document.width as u32,
                document.height as u32,
            )
            .max(1) as f64,
        analysis.exclusive_a.len(),
        analysis.exclusive_b.len(),
        Some(analysis.estimate_a),
        Some(analysis.estimate_b),
        reason.into(),
    )
}

#[allow(clippy::too_many_arguments)]
fn accepted_diagnostic(
    group_id: usize,
    document: &VectorDocument,
    analysis: &PairAnalysis,
    original_order: Vec<String>,
    candidate: AnalyticCandidate,
    before_overlap: (f64, f64),
    after_overlap: (f64, f64),
    local_before: f64,
    local_after: f64,
    global_before: f64,
    global_after: f64,
) -> CompositeDiagnostic {
    CompositeDiagnostic {
        group_id,
        shape_ids: vec![
            document.shapes[analysis.a].id.clone(),
            document.shapes[analysis.b].id.clone(),
        ],
        overlap_pixels: analysis.overlap.len(),
        layers: vec![
            layer_evidence(
                &document.shapes[analysis.a],
                analysis.exclusive_a.len() as f64
                    / core_count(
                        &analysis.mask_a,
                        document.width as u32,
                        document.height as u32,
                    )
                    .max(1) as f64,
                analysis.exclusive_a.len(),
                PaintEstimate {
                    alpha: candidate.alpha_a,
                    ..analysis.estimate_a
                },
            ),
            layer_evidence(
                &document.shapes[analysis.b],
                analysis.exclusive_b.len() as f64
                    / core_count(
                        &analysis.mask_b,
                        document.width as u32,
                        document.height as u32,
                    )
                    .max(1) as f64,
                analysis.exclusive_b.len(),
                PaintEstimate {
                    alpha: candidate.alpha_b,
                    ..analysis.estimate_b
                },
            ),
        ],
        original_order,
        final_order: ordered_ids(document, analysis.a, analysis.b),
        overlap_agreement: candidate.agreement,
        overlap_perceptual_before: before_overlap.0,
        overlap_perceptual_after: after_overlap.0,
        overlap_alpha_before: before_overlap.1,
        overlap_alpha_after: after_overlap.1,
        local_fidelity_before: local_before,
        local_fidelity_after: local_after,
        global_fidelity_before: global_before,
        global_fidelity_after: global_after,
        accepted: true,
        reason: "Accepted: independent paints reproduce exclusive and overlap evidence".into(),
    }
}

fn layer_evidence(
    shape: &VectorShape,
    ratio: f64,
    pixels: usize,
    estimate: PaintEstimate,
) -> LayerEvidence {
    LayerEvidence {
        shape_id: shape.id.clone(),
        exclusive_area_ratio: ratio,
        exclusive_pixels: pixels,
        color: hex(estimate.rgb),
        opacity: estimate.alpha,
        alpha_mad: estimate.alpha_mad,
        color_mad: estimate.color_mad,
        confidence: estimate.confidence,
    }
}

fn ordered_ids(document: &VectorDocument, a: usize, b: usize) -> Vec<String> {
    let mut values = vec![a, b];
    values.sort_by_key(|index| document.shapes[*index].z_index);
    values
        .into_iter()
        .map(|index| document.shapes[index].id.clone())
        .collect()
}

fn compare_crop(
    source: &[u8],
    rendered: &[u8],
    width: u32,
    crop: PixelRegion,
) -> Result<f64, String> {
    let a = extract_crop(source, width, crop);
    let b = extract_crop(rendered, width, crop);
    Ok(compare_rgba(&a, &b, crop.width, crop.height, FidelityWeights::default())?.raster_fidelity)
}

#[derive(Clone, Copy)]
struct PixelRegion {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

fn pixel_region(
    document: &VectorDocument,
    bounds: Bounds,
    width: u32,
    height: u32,
) -> Option<PixelRegion> {
    let sx = width as f64 / document.view_box.width;
    let sy = height as f64 / document.view_box.height;
    let x0 = ((bounds.x - document.view_box.x) * sx)
        .floor()
        .clamp(0.0, width as f64) as u32;
    let y0 = ((bounds.y - document.view_box.y) * sy)
        .floor()
        .clamp(0.0, height as f64) as u32;
    let x1 = ((bounds.x + bounds.width - document.view_box.x) * sx)
        .ceil()
        .clamp(0.0, width as f64) as u32;
    let y1 = ((bounds.y + bounds.height - document.view_box.y) * sy)
        .ceil()
        .clamp(0.0, height as f64) as u32;
    (x1 > x0 && y1 > y0).then_some(PixelRegion {
        x: x0,
        y: y0,
        width: x1 - x0,
        height: y1 - y0,
    })
}

fn extract_crop(source: &[u8], width: u32, crop: PixelRegion) -> Vec<u8> {
    let mut output = Vec::with_capacity(crop.width as usize * crop.height as usize * 4);
    for y in crop.y..crop.y + crop.height {
        let start = ((y * width + crop.x) * 4) as usize;
        output.extend_from_slice(&source[start..start + crop.width as usize * 4]);
    }
    output
}

fn bounds_overlap(a: Bounds, b: Bounds) -> bool {
    a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
}

fn estimate_canvas_background(source: &[u8], width: u32, height: u32) -> [u8; 4] {
    let mut samples = Vec::new();
    for x in 0..width {
        samples.push(pixel(source, x as usize));
        if height > 1 {
            samples.push(pixel(source, ((height - 1) * width + x) as usize));
        }
    }
    for y in 1..height.saturating_sub(1) {
        samples.push(pixel(source, (y * width) as usize));
        if width > 1 {
            samples.push(pixel(source, (y * width + width - 1) as usize));
        }
    }
    let mut output = [0; 4];
    for channel in 0..4 {
        let mut values: Vec<u8> = samples.iter().map(|sample| sample[channel]).collect();
        output[channel] = median(&mut values);
    }
    if output[3] <= 4 {
        [0, 0, 0, 0]
    } else {
        output
    }
}

fn bounds_intersection(a: Bounds, b: Bounds) -> Option<Bounds> {
    let x = a.x.max(b.x);
    let y = a.y.max(b.y);
    let right = (a.x + a.width).min(b.x + b.width);
    let bottom = (a.y + a.height).min(b.y + b.height);
    (right > x && bottom > y).then_some(Bounds {
        x,
        y,
        width: right - x,
        height: bottom - y,
    })
}

fn union_bounds(a: Bounds, b: Bounds) -> Bounds {
    let x = a.x.min(b.x);
    let y = a.y.min(b.y);
    let right = (a.x + a.width).max(b.x + b.width);
    let bottom = (a.y + a.height).max(b.y + b.height);
    Bounds {
        x,
        y,
        width: right - x,
        height: bottom - y,
    }
}

fn empty_summary(reason: &str) -> CompositingSummary {
    CompositingSummary {
        overlap_graph_time_ms: 0.0,
        evidence_analysis_time_ms: 0.0,
        candidate_solving_time_ms: 0.0,
        raster_validation_time_ms: 0.0,
        cache_hits: 0,
        groups_evaluated: 0,
        groups_reconstructed: 0,
        skip_reason: (!reason.is_empty()).then(|| reason.to_owned()),
        diagnostics: Vec::new(),
    }
}

fn cache_get(key: &str) -> Option<(VectorDocument, CompositingSummary)> {
    let cache = CACHE.get_or_init(|| Mutex::new(VecDeque::new()));
    let mut entries = cache.lock().ok()?;
    let index = entries.iter().position(|(candidate, _)| candidate == key)?;
    let entry = entries.remove(index)?;
    let value = entry.1.clone();
    entries.push_front(entry);
    Some(value)
}

fn cache_put(key: String, document: VectorDocument, summary: CompositingSummary) {
    if let Ok(mut entries) = CACHE.get_or_init(|| Mutex::new(VecDeque::new())).lock() {
        entries.push_front((key, (document, summary)));
        while entries.len() > CACHE_LIMIT {
            entries.pop_back();
        }
    }
}

fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|value| format!("{value:02x}"))
        .collect()
}

fn median<T: Copy + PartialOrd>(values: &mut [T]) -> T {
    values.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    values[values.len() / 2]
}

fn alpha_byte(value: f64) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn pixel(source: &[u8], index: usize) -> [u8; 4] {
    [
        source[index * 4],
        source[index * 4 + 1],
        source[index * 4 + 2],
        source[index * 4 + 3],
    ]
}

fn hex(rgb: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn two_circle_scene() -> (VectorDocument, Vec<u8>) {
        let reference = r##"<svg xmlns="http://www.w3.org/2000/svg" width="96" height="64"><circle id="a" cx="34" cy="32" r="24" fill="#ef334f" fill-opacity="0.5"/><circle id="b" cx="62" cy="32" r="24" fill="#2878ef" fill-opacity="0.5"/></svg>"##;
        let baseline = r##"<svg xmlns="http://www.w3.org/2000/svg" width="96" height="64"><circle id="a" cx="34" cy="32" r="24" fill="#781a28"/><circle id="b" cx="62" cy="32" r="24" fill="#143c78"/></svg>"##;
        let source = render_svg(reference, 96, 64).unwrap().pixels;
        (VectorDocument::from_svg(baseline).unwrap(), source)
    }

    #[test]
    fn source_over_handles_straight_and_premultiplied_alpha_edges() {
        assert_eq!(source_over([255, 0, 0, 0], [0, 0, 0, 0]), [0, 0, 0, 0]);
        assert_eq!(
            source_over([255, 0, 0, 255], [0, 0, 255, 128]),
            [255, 0, 0, 255]
        );
        assert_eq!(
            source_over([255, 0, 0, 128], [0, 0, 255, 128]),
            [170, 0, 85, 192]
        );
        assert_eq!(
            source_over([255, 255, 255, 3], [0, 0, 0, 0]),
            [255, 255, 255, 3]
        );
    }

    #[test]
    fn resvg_ordinary_opacity_matches_encoded_srgb_source_over() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><rect width="8" height="8" fill="#0000ff" fill-opacity="0.5"/><rect width="8" height="8" fill="#ff0000" fill-opacity="0.5"/></svg>"##;
        let raster = render_svg(svg, 8, 8).unwrap();
        let observed = pixel(&raster.pixels, 4 * 8 + 4);
        let predicted = source_over([255, 0, 0, 128], [0, 0, 255, 128]);
        assert!(observed
            .iter()
            .zip(predicted)
            .all(|(a, b)| a.abs_diff(b) <= 1));
    }

    #[test]
    fn reconstructs_two_independently_visible_layers_without_splitting_geometry() {
        let (mut document, source) = two_circle_scene();
        let before =
            render_svg(&document.to_svg(SvgSerializationOptions::default()), 96, 64).unwrap();
        let before_fidelity =
            compare_rgba(&source, &before.pixels, 96, 64, FidelityWeights::default())
                .unwrap()
                .raster_fidelity;
        let summary = reconstruct_compositing(
            &mut document,
            &source,
            96,
            64,
            CompositingConfig::for_mode(&ProcessingMode::Balanced),
        )
        .unwrap();
        assert_eq!(summary.groups_reconstructed, 1);
        assert_eq!(document.shapes.len(), 2);
        assert!(document
            .shapes
            .iter()
            .all(|shape| matches!(shape.geometry, Geometry::Circle { .. })));
        assert!(document
            .shapes
            .iter()
            .all(|shape| (shape.fill.opacity - 0.5).abs() < 0.02));
        let after =
            render_svg(&document.to_svg(SvgSerializationOptions::default()), 96, 64).unwrap();
        let after_fidelity =
            compare_rgba(&source, &after.pixels, 96, 64, FidelityWeights::default())
                .unwrap()
                .raster_fidelity;
        assert!(after_fidelity > 99.9);
        assert!(after_fidelity > before_fidelity + 5.0);
        assert!(
            summary.diagnostics[0].local_fidelity_after
                > summary.diagnostics[0].local_fidelity_before
        );
        assert!(
            summary.diagnostics[0].global_fidelity_after
                > summary.diagnostics[0].global_fidelity_before
        );
    }

    #[test]
    fn tiny_exclusive_region_and_three_way_overlap_are_retained() {
        let reference = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><circle id="a" cx="32" cy="32" r="24" fill="red" fill-opacity="0.5"/><circle id="b" cx="33" cy="32" r="24" fill="blue" fill-opacity="0.5"/></svg>"##;
        let mut document = VectorDocument::from_svg(reference).unwrap();
        for shape in &mut document.shapes {
            shape.fill.opacity = 1.0;
        }
        let source = render_svg(reference, 64, 64).unwrap();
        let summary = reconstruct_compositing(
            &mut document,
            &source.pixels,
            64,
            64,
            CompositingConfig::for_mode(&ProcessingMode::Balanced),
        )
        .unwrap();
        assert_eq!(summary.groups_reconstructed, 0);

        let triple = r##"<svg xmlns="http://www.w3.org/2000/svg" width="96" height="64"><circle cx="30" cy="32" r="22" fill="red" fill-opacity="0.5"/><circle cx="48" cy="32" r="22" fill="blue" fill-opacity="0.5"/><circle cx="66" cy="32" r="22" fill="green" fill-opacity="0.5"/></svg>"##;
        let mut triple_document = VectorDocument::from_svg(triple).unwrap();
        for shape in &mut triple_document.shapes {
            shape.fill.opacity = 1.0;
        }
        let triple_source = render_svg(triple, 96, 64).unwrap();
        let summary = reconstruct_compositing(
            &mut triple_document,
            &triple_source.pixels,
            96,
            64,
            CompositingConfig::for_mode(&ProcessingMode::Balanced),
        )
        .unwrap();
        assert_eq!(summary.groups_reconstructed, 0);
        assert_eq!(triple_document.shapes.len(), 3);
    }

    #[test]
    fn result_is_deterministic_and_cached() {
        let (document, source) = two_circle_scene();
        let mut first = document.clone();
        reconstruct_compositing(
            &mut first,
            &source,
            96,
            64,
            CompositingConfig::for_mode(&ProcessingMode::Balanced),
        )
        .unwrap();
        let mut second = document;
        let summary = reconstruct_compositing(
            &mut second,
            &source,
            96,
            64,
            CompositingConfig::for_mode(&ProcessingMode::Balanced),
        )
        .unwrap();
        assert!(summary.cache_hits > 0);
        assert_eq!(first, second);
    }

    #[test]
    fn exclusive_regions_are_eroded_and_do_not_include_overlap() {
        let document = VectorDocument::from_svg(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="40"><rect x="4" y="6" width="32" height="28" fill="red"/><rect x="28" y="6" width="32" height="28" fill="blue"/></svg>"##,
        )
        .unwrap();
        let a = render_mask(&document, 0, 64, 40).unwrap();
        let b = render_mask(&document, 1, 64, 40).unwrap();
        let (only_a, only_b, overlap) = extract_regions(&a, &b, 64, 40);
        assert!(!only_a.is_empty() && !only_b.is_empty() && !overlap.is_empty());
        assert!(only_a.iter().all(|index| b[*index] <= 4));
        assert!(only_b.iter().all(|index| a[*index] <= 4));
        assert!(overlap
            .iter()
            .all(|index| a[*index] >= 250 && b[*index] >= 250));
    }

    #[test]
    fn bounded_order_test_recovers_red_over_blue() {
        let source_svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="96" height="64"><circle id="blue" cx="62" cy="32" r="24" fill="#2878ef" fill-opacity=".5"/><circle id="red" cx="34" cy="32" r="24" fill="#ef334f" fill-opacity=".5"/></svg>"##;
        let baseline_svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="96" height="64"><circle id="red" cx="34" cy="32" r="24" fill="#781a28"/><circle id="blue" cx="62" cy="32" r="24" fill="#143c78"/></svg>"##;
        let source = render_svg(source_svg, 96, 64).unwrap();
        let mut document = VectorDocument::from_svg(baseline_svg).unwrap();
        let summary = reconstruct_compositing(
            &mut document,
            &source.pixels,
            96,
            64,
            CompositingConfig::for_mode(&ProcessingMode::Balanced),
        )
        .unwrap();
        assert_eq!(summary.groups_reconstructed, 1);
        assert_eq!(summary.diagnostics[0].final_order, vec!["blue", "red"]);
    }

    #[test]
    fn known_opacity_allows_color_recovery_over_opaque_background() {
        let reference = r##"<svg xmlns="http://www.w3.org/2000/svg" width="96" height="64"><rect width="96" height="64" fill="#16324f"/><circle id="a" cx="34" cy="32" r="24" fill="#f97316" fill-opacity=".55"/><circle id="b" cx="62" cy="32" r="24" fill="#22d3ee" fill-opacity=".42"/></svg>"##;
        let baseline = r##"<svg xmlns="http://www.w3.org/2000/svg" width="96" height="64"><rect width="96" height="64" fill="#16324f"/><circle id="a" cx="34" cy="32" r="24" fill="#777777" fill-opacity=".55"/><circle id="b" cx="62" cy="32" r="24" fill="#777777" fill-opacity=".42"/></svg>"##;
        let source = render_svg(reference, 96, 64).unwrap();
        let mut document = VectorDocument::from_svg(baseline).unwrap();
        let summary = reconstruct_compositing(
            &mut document,
            &source.pixels,
            96,
            64,
            CompositingConfig::for_mode(&ProcessingMode::Balanced),
        )
        .unwrap();
        assert_eq!(summary.groups_reconstructed, 1);
        let Paint::Color(a) = &document.shapes[1].fill.paint else {
            panic!("expected color")
        };
        let Paint::Color(b) = &document.shapes[2].fill.paint else {
            panic!("expected color")
        };
        let close = |actual: &str, expected: [u8; 3]| {
            (0..3).all(|channel| {
                u8::from_str_radix(&actual[1 + channel * 2..3 + channel * 2], 16)
                    .is_ok_and(|value| value.abs_diff(expected[channel]) <= 2)
            })
        };
        assert!(close(a, [0xf9, 0x73, 0x16]), "{a}");
        assert!(close(b, [0x22, 0xd3, 0xee]), "{b}");
    }

    #[test]
    fn near_zero_alpha_and_same_background_color_are_ill_conditioned() {
        let config = CompositingConfig::for_mode(&ProcessingMode::Balanced);
        let mut near_zero = vec![255, 0, 0, 5];
        near_zero.resize(64 * 4, 0);
        let indices: Vec<usize> = (0..64).collect();
        assert!(estimate_paint(&near_zero, &indices, 1.0, [0, 0, 0, 0], config).is_none());

        let same = vec![116, 120, 125, 255].repeat(64);
        assert!(estimate_paint(&same, &indices, 0.5, [116, 120, 125, 255], config).is_none());
    }

    #[test]
    fn repeated_compositing_is_finite_and_clamped() {
        let mut value = [0, 0, 0, 0];
        for _ in 0..100 {
            value = source_over([255, 255, 255, 25], value);
        }
        assert_eq!(value[0..3], [255, 255, 255]);
        assert!(value[3] >= 250);
        let near_one = source_over([12, 240, 90, 254], [250, 1, 200, 255]);
        assert_eq!(near_one[3], 255);
        assert!(near_one[0].abs_diff(12) <= 1 && near_one[1].abs_diff(240) <= 1);
    }

    #[test]
    fn bounded_refinement_is_sorted_and_never_brute_force() {
        let (document, source) = two_circle_scene();
        let mask_a = Arc::new(render_mask(&document, 0, 96, 64).unwrap());
        let mask_b = Arc::new(render_mask(&document, 1, 96, 64).unwrap());
        let (exclusive_a, exclusive_b, overlap) = extract_regions(&mask_a, &mask_b, 96, 64);
        let config = CompositingConfig::for_mode(&ProcessingMode::Balanced);
        let analysis = PairAnalysis {
            a: 0,
            b: 1,
            mask_a,
            mask_b,
            estimate_a: estimate_paint(&source, &exclusive_a, 1.0, [0, 0, 0, 0], config).unwrap(),
            estimate_b: estimate_paint(&source, &exclusive_b, 1.0, [0, 0, 0, 0], config).unwrap(),
            exclusive_a,
            exclusive_b,
            overlap,
            background: [0, 0, 0, 0],
        };
        let candidates = analytic_candidates(&source, &analysis, config);
        assert_eq!(candidates.len(), 18);
        assert!(candidates
            .windows(2)
            .all(|pair| pair[0].error <= pair[1].error));
    }
}
