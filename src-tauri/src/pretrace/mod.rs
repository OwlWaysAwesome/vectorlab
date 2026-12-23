//! Alpha-aware preservation of two independently observable translucent layers.
//!
//! This specialized pre-trace path recognizes a constrained A-only/B-only/A+B
//! raster signature. Geometry comes from full masks assembled from those proven
//! regions; paint remains independent and is never delegated to VTracer.

use crate::timing::Instant;
mod known_background;

use std::{
    collections::{HashMap, VecDeque},
    sync::{Mutex, OnceLock},
    time::Duration,
};

use serde::Serialize;
use sha2::{Digest, Sha256};
use vtracer::{ColorImage, Config, Hierarchical, Preset as VTracerPreset};

use crate::{
    appearance::compositing::source_over,
    semantic::{
        fit::{detect_candidates, CandidateKind, GeometryCandidate},
        sampling::SampledPath,
    },
    svg::scene::{
        Fill, FillRule, Geometry, Paint, PathCommand, ShapeMetadata, SvgSerializationOptions,
        Transform, VectorDocument, VectorShape, ViewBox,
    },
    validation::{compare_rgba, render_svg, FidelityWeights},
    vectorization::{BackgroundSelection, ProcessingMode},
};

pub use known_background::{BackgroundEstimate, InversionDiagnostic, KnownBackgroundConfig};

const CACHE_LIMIT: usize = 24;
const MAX_PIXELS: usize = 4_000_000;
static CACHE: OnceLock<Mutex<VecDeque<(String, PretraceAnalysis)>>> = OnceLock::new();

#[derive(Clone, Copy, Debug)]
pub struct PretraceConfig {
    pub minimum_region_pixels: usize,
    pub minimum_paint_agreement: f64,
    pub minimum_observed_boundary_ratio: f64,
    pub maximum_extrapolated_boundary_ratio: f64,
    pub maximum_fit_rms_px: f64,
    pub minimum_overlap_iou: f64,
    pub minimum_candidate_improvement: f64,
    pub minimum_layer_area_ratio: f64,
    pub minimum_partial_alpha_ratio: f64,
    pub maximum_clusters: usize,
    pub allow_mask_trace: bool,
}

impl PretraceConfig {
    pub fn for_mode(mode: &ProcessingMode) -> Self {
        match mode {
            ProcessingMode::Fast => Self {
                minimum_region_pixels: 96,
                minimum_paint_agreement: 0.97,
                minimum_observed_boundary_ratio: 0.68,
                maximum_extrapolated_boundary_ratio: 0.32,
                maximum_fit_rms_px: 0.72,
                minimum_overlap_iou: 0.90,
                minimum_candidate_improvement: 0.50,
                minimum_layer_area_ratio: 0.015,
                minimum_partial_alpha_ratio: 0.08,
                maximum_clusters: 5,
                allow_mask_trace: false,
            },
            ProcessingMode::Balanced => Self {
                minimum_region_pixels: 48,
                minimum_paint_agreement: 0.94,
                minimum_observed_boundary_ratio: 0.55,
                maximum_extrapolated_boundary_ratio: 0.45,
                maximum_fit_rms_px: 1.05,
                minimum_overlap_iou: 0.82,
                minimum_candidate_improvement: 0.25,
                minimum_layer_area_ratio: 0.008,
                minimum_partial_alpha_ratio: 0.04,
                maximum_clusters: 7,
                allow_mask_trace: true,
            },
            ProcessingMode::MaxPrecision => Self {
                minimum_region_pixels: 80,
                minimum_paint_agreement: 0.97,
                minimum_observed_boundary_ratio: 0.65,
                maximum_extrapolated_boundary_ratio: 0.35,
                maximum_fit_rms_px: 0.78,
                minimum_overlap_iou: 0.90,
                minimum_candidate_improvement: 0.20,
                minimum_layer_area_ratio: 0.012,
                minimum_partial_alpha_ratio: 0.05,
                maximum_clusters: 7,
                allow_mask_trace: true,
            },
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PretraceLayerDiagnostic {
    pub id: String,
    pub primitive: String,
    pub estimated_color: String,
    pub estimated_opacity: f64,
    pub paint_confidence: f64,
    pub observed_boundary_ratio: f64,
    pub extrapolated_boundary_ratio: f64,
    pub independent_fragments: usize,
    pub fit_rms_px: f64,
    pub fit_max_error_px: f64,
    pub geometry_confidence: f64,
    pub geometry_support_pixels: usize,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PretraceSummary {
    pub background_analysis_time_ms: f64,
    pub inversion_time_ms: f64,
    pub pseudo_alpha_time_ms: f64,
    pub background: Option<BackgroundEstimate>,
    pub inversion: Vec<InversionDiagnostic>,
    pub eligibility_time_ms: f64,
    pub segmentation_time_ms: f64,
    pub edge_analysis_time_ms: f64,
    pub geometry_hypothesis_time_ms: f64,
    pub alternate_trace_time_ms: f64,
    pub validation_time_ms: f64,
    pub cache_hits: usize,
    pub eligible: bool,
    pub accepted: bool,
    pub layers: Vec<PretraceLayerDiagnostic>,
    pub observed_overlap_pixels: usize,
    pub predicted_overlap_pixels: usize,
    pub overlap_iou: f64,
    pub paint_agreement: f64,
    pub stacking: String,
    pub vtracer_fidelity: f64,
    pub layer_fidelity: f64,
    pub layer_perceptual_error: f64,
    pub layer_alpha_error: f64,
    pub layer_edge_error: f64,
    pub reason: String,
}

#[derive(Clone, Debug)]
pub struct PretraceAnalysis {
    candidate: Option<VectorDocument>,
    pub summary: PretraceSummary,
}

#[derive(Clone, Debug)]
struct StableCluster {
    rgba: [u8; 4],
    count: usize,
}

#[derive(Clone, Debug)]
struct Signature {
    a: StableCluster,
    b: StableCluster,
    overlap: StableCluster,
    a_over_b: bool,
    agreement: f64,
}

#[derive(Clone, Debug)]
struct LayerGeometry {
    geometry: Geometry,
    diagnostic: PretraceLayerDiagnostic,
    mask: Vec<u8>,
    alternate_trace_time: Duration,
}

pub fn analyze(
    source: &[u8],
    width: u32,
    height: u32,
    mode: &ProcessingMode,
    preprocessing_key: &str,
) -> Result<PretraceAnalysis, String> {
    analyze_with_background(
        source,
        width,
        height,
        mode,
        preprocessing_key,
        &BackgroundSelection::default(),
    )
}

pub fn analyze_with_background(
    source: &[u8],
    width: u32,
    height: u32,
    mode: &ProcessingMode,
    preprocessing_key: &str,
    background_selection: &BackgroundSelection,
) -> Result<PretraceAnalysis, String> {
    let config = PretraceConfig::for_mode(mode);
    let key = digest(
        format!(
            "{}|{width}x{height}|{mode:?}|{config:?}|{background_selection:?}|{preprocessing_key}",
            digest(source)
        )
        .as_bytes(),
    );
    if let Some(mut cached) = cache_get(&key) {
        cached.summary.cache_hits += 1;
        return Ok(cached);
    }
    let background_probe_started = Instant::now();
    let background_probe = if source.chunks_exact(4).all(|pixel| pixel[3] >= 250) {
        known_background::estimate_background(
            source,
            width,
            height,
            background_selection,
            KnownBackgroundConfig::for_mode(mode),
        )
    } else {
        None
    };
    let background_probe_time = background_probe_started.elapsed();
    if let Some(recovery) =
        known_background::recover(source, width, height, mode, background_selection)
    {
        let mut analysis = analyze(
            &recovery.pseudo_rgba,
            width,
            height,
            mode,
            &format!("{preprocessing_key}|known-background"),
        )?;
        if let Some(document) = &mut analysis.candidate {
            for shape in &mut document.shapes {
                shape.z_index += 1;
            }
            document.shapes.push(VectorShape {
                id: "known-background".into(),
                geometry: Geometry::Rect {
                    x: 0.0,
                    y: 0.0,
                    width: width as f64,
                    height: height as f64,
                },
                fill: Fill {
                    paint: Paint::Color(recovery.background.color.clone()),
                    opacity: 1.0,
                    rule: FillRule::NonZero,
                },
                stroke: None,
                opacity: 1.0,
                transform: Transform::IDENTITY,
                z_index: 0,
                metadata: ShapeMetadata {
                    source: "known-background".into(),
                    confidence: Some(recovery.background.confidence),
                },
            });
        }
        analysis.summary.background_analysis_time_ms = ms(recovery.background_time);
        analysis.summary.inversion_time_ms = ms(recovery.inversion_time);
        analysis.summary.pseudo_alpha_time_ms = ms(recovery.pseudo_time);
        analysis.summary.background = Some(recovery.background);
        analysis.summary.inversion = recovery.diagnostics;
        if analysis.candidate.is_some() {
            analysis.summary.reason =
                "Known-background inversion produced a pretrace candidate awaiting VTracer comparison"
                    .into();
        }
        cache_put(key, analysis.clone());
        return Ok(analysis);
    }
    let eligibility_started = Instant::now();
    let pixel_count = width as usize * height as usize;
    let partial_count = source
        .chunks_exact(4)
        .filter(|pixel| (16..=247).contains(&pixel[3]))
        .count();
    let border_transparent = transparent_border(source, width, height);
    let eligible = pixel_count > 0
        && pixel_count <= MAX_PIXELS
        && source.len() == pixel_count * 4
        && partial_count >= config.minimum_region_pixels * 3
        && partial_count as f64 / pixel_count as f64 >= config.minimum_partial_alpha_ratio
        && border_transparent;
    let eligibility_time = eligibility_started.elapsed();
    if !eligible {
        let mut analysis = rejected(
            eligibility_time,
            "Pretrace skipped: no bounded two-layer transparent-alpha signature",
        );
        analysis.summary.background_analysis_time_ms = ms(background_probe_time);
        analysis.summary.background = background_probe;
        cache_put(key, analysis.clone());
        return Ok(analysis);
    }

    let segmentation_started = Instant::now();
    let clusters = stable_clusters(source, width, height, config);
    let signature = detect_signature(&clusters, config);
    let segmentation_time = segmentation_started.elapsed();
    let Some(signature) = signature else {
        let mut analysis = rejected(
            eligibility_time,
            "Pretrace retained VTracer: stable regions do not satisfy source-over paint equations",
        );
        analysis.summary.eligible = true;
        analysis.summary.segmentation_time_ms = ms(segmentation_time);
        cache_put(key, analysis.clone());
        return Ok(analysis);
    };

    let edge_started = Instant::now();
    let (mask_a, mask_b, observed_overlap) = build_layer_masks(source, &signature, width, height);
    let minimum_layer_pixels =
        (pixel_count as f64 * config.minimum_layer_area_ratio).ceil() as usize;
    if mask_a.iter().filter(|value| **value > 0).count() < minimum_layer_pixels
        || mask_b.iter().filter(|value| **value > 0).count() < minimum_layer_pixels
    {
        let mut analysis = rejected(
            eligibility_time,
            "Pretrace retained VTracer: one inferred layer is below the safe area threshold",
        );
        analysis.summary.eligible = true;
        analysis.summary.segmentation_time_ms = ms(segmentation_time);
        analysis.summary.paint_agreement = signature.agreement;
        cache_put(key, analysis.clone());
        return Ok(analysis);
    }
    let boundary_a = boundary_evidence(&mask_a, source, signature.overlap.rgba, width, height);
    let boundary_b = boundary_evidence(&mask_b, source, signature.overlap.rgba, width, height);
    let edge_time = edge_started.elapsed();
    let observed_a = boundary_a.0;
    let observed_b = boundary_b.0;
    if observed_a < config.minimum_observed_boundary_ratio
        || observed_b < config.minimum_observed_boundary_ratio
        || 1.0 - observed_a > config.maximum_extrapolated_boundary_ratio
        || 1.0 - observed_b > config.maximum_extrapolated_boundary_ratio
    {
        let mut analysis = rejected(
            eligibility_time,
            "Pretrace retained VTracer: directly observed boundary coverage is insufficient",
        );
        analysis.summary.eligible = true;
        analysis.summary.segmentation_time_ms = ms(segmentation_time);
        analysis.summary.edge_analysis_time_ms = ms(edge_time);
        analysis.summary.paint_agreement = signature.agreement;
        cache_put(key, analysis.clone());
        return Ok(analysis);
    }

    let geometry_started = Instant::now();
    let layer_a = reconstruct_geometry(
        &mask_a,
        source,
        signature.a.rgba,
        observed_a,
        boundary_a.1,
        width,
        height,
        config,
        "pretrace-layer-a",
    )?;
    let layer_b = reconstruct_geometry(
        &mask_b,
        source,
        signature.b.rgba,
        observed_b,
        boundary_b.1,
        width,
        height,
        config,
        "pretrace-layer-b",
    )?;
    let geometry_time = geometry_started.elapsed();
    let (Some(layer_a), Some(layer_b)) = (layer_a, layer_b) else {
        let mut analysis = rejected(
            eligibility_time,
            "Pretrace retained VTracer: partial boundaries did not support a unique safe geometry",
        );
        analysis.summary.eligible = true;
        analysis.summary.segmentation_time_ms = ms(segmentation_time);
        analysis.summary.edge_analysis_time_ms = ms(edge_time);
        analysis.summary.geometry_hypothesis_time_ms = ms(geometry_time);
        analysis.summary.paint_agreement = signature.agreement;
        cache_put(key, analysis.clone());
        return Ok(analysis);
    };

    let predicted_overlap: Vec<u8> = layer_a
        .mask
        .iter()
        .zip(&layer_b.mask)
        .map(|(a, b)| u8::from(*a > 0 && *b > 0))
        .collect();
    let observed_overlap_mask: Vec<u8> = source
        .chunks_exact(4)
        .map(|pixel| u8::from(close_rgba(pixel, signature.overlap.rgba, 4)))
        .collect();
    let overlap_iou = binary_iou(&predicted_overlap, &observed_overlap_mask);
    if overlap_iou < config.minimum_overlap_iou {
        let mut analysis = rejected(
            eligibility_time,
            "Pretrace retained VTracer: predicted layer intersection does not match observed overlap",
        );
        analysis.summary.eligible = true;
        analysis.summary.layers = vec![layer_a.diagnostic, layer_b.diagnostic];
        analysis.summary.observed_overlap_pixels = observed_overlap;
        analysis.summary.predicted_overlap_pixels =
            predicted_overlap.iter().filter(|value| **value > 0).count();
        analysis.summary.overlap_iou = overlap_iou;
        analysis.summary.paint_agreement = signature.agreement;
        analysis.summary.segmentation_time_ms = ms(segmentation_time);
        analysis.summary.edge_analysis_time_ms = ms(edge_time);
        analysis.summary.geometry_hypothesis_time_ms = ms(geometry_time);
        cache_put(key, analysis.clone());
        return Ok(analysis);
    }

    let alternate_trace_time = layer_a.alternate_trace_time + layer_b.alternate_trace_time;
    let candidate = layer_document(width, height, &layer_a, &layer_b, &signature);
    let summary = PretraceSummary {
        background_analysis_time_ms: 0.0,
        inversion_time_ms: 0.0,
        pseudo_alpha_time_ms: 0.0,
        background: None,
        inversion: Vec::new(),
        eligibility_time_ms: ms(eligibility_time),
        segmentation_time_ms: ms(segmentation_time),
        edge_analysis_time_ms: ms(edge_time),
        geometry_hypothesis_time_ms: ms(geometry_time),
        alternate_trace_time_ms: ms(alternate_trace_time),
        validation_time_ms: 0.0,
        cache_hits: 0,
        eligible: true,
        accepted: false,
        layers: vec![layer_a.diagnostic, layer_b.diagnostic],
        observed_overlap_pixels: observed_overlap,
        predicted_overlap_pixels: predicted_overlap.iter().filter(|value| **value > 0).count(),
        overlap_iou,
        paint_agreement: signature.agreement,
        stacking: if signature.a_over_b {
            "A over B".into()
        } else {
            "B over A".into()
        },
        vtracer_fidelity: 0.0,
        layer_fidelity: 0.0,
        layer_perceptual_error: 0.0,
        layer_alpha_error: 0.0,
        layer_edge_error: 0.0,
        reason: "Eligible two-layer hypothesis awaiting VTracer comparison".into(),
    };
    let analysis = PretraceAnalysis {
        candidate: Some(candidate),
        summary,
    };
    cache_put(key, analysis.clone());
    Ok(analysis)
}

pub fn compete_with_vtracer(
    mut analysis: PretraceAnalysis,
    baseline: &VectorDocument,
    source: &[u8],
    width: u32,
    height: u32,
    mode: &ProcessingMode,
) -> Result<(VectorDocument, PretraceSummary), String> {
    let started = Instant::now();
    let Some(candidate) = analysis.candidate else {
        analysis.summary.validation_time_ms = ms(started.elapsed());
        return Ok((baseline.clone(), analysis.summary));
    };
    let baseline_svg = baseline.to_svg(SvgSerializationOptions::default());
    let baseline_raster = render_svg(&baseline_svg, width, height)?;
    let baseline_metrics = compare_rgba(
        source,
        &baseline_raster.pixels,
        width,
        height,
        FidelityWeights::default(),
    )?;
    analysis.summary.vtracer_fidelity = baseline_metrics.raster_fidelity;
    let candidate_svg = candidate.to_svg(SvgSerializationOptions::default());
    let candidate_raster = render_svg(&candidate_svg, width, height)?;
    let candidate_metrics = compare_rgba(
        source,
        &candidate_raster.pixels,
        width,
        height,
        FidelityWeights::default(),
    )?;
    analysis.summary.layer_fidelity = candidate_metrics.raster_fidelity;
    analysis.summary.layer_perceptual_error = candidate_metrics.perceptual_color_error;
    analysis.summary.layer_alpha_error = candidate_metrics.alpha_error;
    analysis.summary.layer_edge_error = candidate_metrics.edge_error;
    analysis.summary.validation_time_ms = ms(started.elapsed());
    let minimum = if analysis.summary.background.is_some() {
        KnownBackgroundConfig::for_mode(mode).minimum_candidate_improvement
    } else {
        PretraceConfig::for_mode(mode).minimum_candidate_improvement
    };
    if candidate_metrics.raster_fidelity - baseline_metrics.raster_fidelity >= minimum {
        analysis.summary.accepted = true;
        analysis.summary.reason = format!(
            "Accepted layer-aware scene: fidelity improved by {:.4} percentage points",
            candidate_metrics.raster_fidelity - baseline_metrics.raster_fidelity
        );
        Ok((candidate, analysis.summary))
    } else {
        analysis.summary.reason = format!(
            "Retained VTracer: layer-aware improvement {:.4} pp is below {:.4} pp",
            candidate_metrics.raster_fidelity - baseline_metrics.raster_fidelity,
            minimum
        );
        Ok((baseline.clone(), analysis.summary))
    }
}

fn stable_clusters(
    source: &[u8],
    width: u32,
    height: u32,
    config: PretraceConfig,
) -> Vec<StableCluster> {
    let mut counts: HashMap<[u8; 4], usize> = HashMap::new();
    for y in 1..height.saturating_sub(1) {
        for x in 1..width.saturating_sub(1) {
            let index = (y * width + x) as usize;
            let rgba = pixel(source, index);
            if !(16..=247).contains(&rgba[3]) || !locally_stable(source, width, x, y, rgba) {
                continue;
            }
            *counts.entry(rgba).or_default() += 1;
        }
    }
    let mut clusters: Vec<_> = counts
        .into_iter()
        .filter(|(_, count)| *count >= config.minimum_region_pixels)
        .map(|(rgba, count)| StableCluster { rgba, count })
        .collect();
    clusters.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.rgba.cmp(&b.rgba)));
    clusters.truncate(config.maximum_clusters);
    clusters
}

fn detect_signature(clusters: &[StableCluster], config: PretraceConfig) -> Option<Signature> {
    // The initial milestone is intentionally limited to A-only, B-only, and
    // A-over-B. Additional stable regions imply another paint/layer and make a
    // two-layer explanation non-unique.
    if clusters.len() != 3 {
        return None;
    }
    let mut best: Option<Signature> = None;
    for a in 0..clusters.len() {
        for b in a + 1..clusters.len() {
            let ca = &clusters[a];
            let cb = &clusters[b];
            let aa = f64::from(ca.rgba[3]) / 255.0;
            let ab = f64::from(cb.rgba[3]) / 255.0;
            if !(0.08..=0.92).contains(&aa) || !(0.08..=0.92).contains(&ab) {
                continue;
            }
            for (a_over_b, predicted) in [
                (true, source_over(ca.rgba, cb.rgba)),
                (false, source_over(cb.rgba, ca.rgba)),
            ] {
                for overlap in clusters {
                    if overlap.rgba == ca.rgba || overlap.rgba == cb.rgba {
                        continue;
                    }
                    let agreement = 1.0 - rgba_error(predicted, overlap.rgba);
                    if agreement < config.minimum_paint_agreement {
                        continue;
                    }
                    let candidate = Signature {
                        a: ca.clone(),
                        b: cb.clone(),
                        overlap: overlap.clone(),
                        a_over_b,
                        agreement,
                    };
                    if best
                        .as_ref()
                        .is_none_or(|current| candidate.agreement > current.agreement)
                    {
                        best = Some(candidate);
                    }
                }
            }
        }
    }
    best
}

fn build_layer_masks(
    source: &[u8],
    signature: &Signature,
    width: u32,
    height: u32,
) -> (Vec<u8>, Vec<u8>, usize) {
    let mut a = vec![0; source.len() / 4];
    let mut b = vec![0; source.len() / 4];
    let mut overlap_count = 0;
    for (index, pixel) in source.chunks_exact(4).enumerate() {
        let is_a = close_rgba(pixel, signature.a.rgba, 4);
        let is_b = close_rgba(pixel, signature.b.rgba, 4);
        let is_overlap = close_rgba(pixel, signature.overlap.rgba, 4);
        a[index] = u8::from(is_a || is_overlap);
        b[index] = u8::from(is_b || is_overlap);
        overlap_count += usize::from(is_overlap);
    }
    // Exact stable-color cores are deliberately conservative. Antialiasing can
    // leave a one-pixel unlabeled seam between an exclusive region and the
    // overlap; a bounded close reconnects that seam without inventing a long
    // hidden contour.
    (
        close_binary_mask(&a, width as usize, height as usize, 2),
        close_binary_mask(&b, width as usize, height as usize, 2),
        overlap_count,
    )
}

fn close_binary_mask(mask: &[u8], width: usize, height: usize, radius: usize) -> Vec<u8> {
    if width == 0 || height == 0 || mask.len() != width * height {
        return mask.to_vec();
    }
    let mut expanded = mask.to_vec();
    for _ in 0..radius {
        let previous = expanded.clone();
        for y in 1..height.saturating_sub(1) {
            for x in 1..width.saturating_sub(1) {
                let index = y * width + x;
                expanded[index] = u8::from(
                    previous[index] > 0
                        || previous[index - 1] > 0
                        || previous[index + 1] > 0
                        || previous[index - width] > 0
                        || previous[index + width] > 0,
                );
            }
        }
    }
    for _ in 0..radius {
        let previous = expanded.clone();
        for y in 1..height.saturating_sub(1) {
            for x in 1..width.saturating_sub(1) {
                let index = y * width + x;
                expanded[index] = u8::from(
                    previous[index] > 0
                        && previous[index - 1] > 0
                        && previous[index + 1] > 0
                        && previous[index - width] > 0
                        && previous[index + width] > 0,
                );
            }
        }
    }
    expanded
}

fn boundary_evidence(
    mask: &[u8],
    source: &[u8],
    overlap: [u8; 4],
    width: u32,
    height: u32,
) -> (f64, usize) {
    let mut statuses = Vec::new();
    let mut points = Vec::new();
    for y in 1..height.saturating_sub(1) as usize {
        for x in 1..width.saturating_sub(1) as usize {
            let index = y * width as usize + x;
            if mask[index] == 0 || !is_boundary(mask, width as usize, index) {
                continue;
            }
            points.push((x, y));
            statuses.push(!close_rgba(&source[index * 4..index * 4 + 4], overlap, 4));
        }
    }
    if statuses.is_empty() {
        return (0.0, 0);
    }
    let center = (
        points.iter().map(|point| point.0 as f64).sum::<f64>() / points.len() as f64,
        points.iter().map(|point| point.1 as f64).sum::<f64>() / points.len() as f64,
    );
    let mut ordered: Vec<_> = points
        .into_iter()
        .zip(statuses)
        .map(|(point, observed)| {
            (
                (point.1 as f64 - center.1).atan2(point.0 as f64 - center.0),
                observed,
            )
        })
        .collect();
    ordered.sort_by(|a, b| a.0.total_cmp(&b.0));
    let observed = ordered.iter().filter(|value| value.1).count();
    let fragments = ordered
        .iter()
        .zip(ordered.iter().cycle().skip(1))
        .filter(|(a, b)| !a.1 && b.1)
        .count()
        .max(usize::from(observed > 0));
    (observed as f64 / ordered.len() as f64, fragments)
}

#[allow(clippy::too_many_arguments)]
fn reconstruct_geometry(
    mask: &[u8],
    _source: &[u8],
    paint: [u8; 4],
    observed_ratio: f64,
    fragments: usize,
    width: u32,
    height: u32,
    config: PretraceConfig,
    id: &str,
) -> Result<Option<LayerGeometry>, String> {
    let mut points = boundary_points(mask, width, height);
    if points.len() < 16 {
        return Ok(None);
    }
    let center = (
        points.iter().map(|point| point.x).sum::<f64>() / points.len() as f64,
        points.iter().map(|point| point.y).sum::<f64>() / points.len() as f64,
    );
    points.sort_by(|a, b| {
        (a.y - center.1)
            .atan2(a.x - center.0)
            .total_cmp(&(b.y - center.1).atan2(b.x - center.0))
    });
    let length = points
        .iter()
        .zip(points.iter().cycle().skip(1))
        .map(|(a, b)| (a.x - b.x).hypot(a.y - b.y))
        .sum();
    let sampled = SampledPath {
        points,
        closed: true,
        subpath_count: 1,
        length,
    };
    let mut candidates = detect_candidates(
        &sampled,
        Transform::IDENTITY,
        config.maximum_fit_rms_px,
        false,
    );
    candidates.extend(axis_aligned_candidates(
        &sampled.points,
        config.maximum_fit_rms_px,
    ));
    let priority = [
        CandidateKind::Circle,
        CandidateKind::Ellipse,
        CandidateKind::Line,
        CandidateKind::Rect,
        CandidateKind::RoundedRect,
        CandidateKind::Polygon,
    ];
    for kind in priority {
        if let Some(candidate) = candidates
            .iter()
            .filter(|candidate| candidate.kind == kind)
            .max_by(|a, b| a.confidence.total_cmp(&b.confidence))
        {
            if candidate.fit_error <= config.maximum_fit_rms_px && candidate.confidence >= 0.62 {
                let geometry = expand_stable_core_geometry(&candidate.geometry);
                let geometry_mask = render_geometry_mask(&geometry, width, height)?;
                return Ok(Some(LayerGeometry {
                    geometry,
                    diagnostic: layer_diagnostic(
                        id,
                        kind.label(),
                        paint,
                        observed_ratio,
                        fragments,
                        candidate.fit_error,
                        candidate.max_error,
                        candidate.confidence,
                        mask.iter().filter(|value| **value > 0).count(),
                    ),
                    mask: geometry_mask,
                    alternate_trace_time: Duration::ZERO,
                }));
            }
        }
    }
    if config.allow_mask_trace {
        let started = Instant::now();
        if let Some(geometry) = trace_normalized_mask(mask, width, height)? {
            let geometry_mask = render_geometry_mask(&geometry, width, height)?;
            let elapsed = started.elapsed();
            return Ok(Some(LayerGeometry {
                geometry,
                diagnostic: layer_diagnostic(
                    id,
                    "Path",
                    paint,
                    observed_ratio,
                    fragments,
                    0.0,
                    0.0,
                    0.72,
                    mask.iter().filter(|value| **value > 0).count(),
                ),
                mask: geometry_mask,
                alternate_trace_time: elapsed,
            }));
        }
    }
    Ok(None)
}

fn axis_aligned_candidates(
    points: &[crate::svg::scene::Point],
    tolerance: f64,
) -> Vec<GeometryCandidate> {
    if points.len() < 12 {
        return Vec::new();
    }
    let min_x = points
        .iter()
        .map(|point| point.x)
        .fold(f64::INFINITY, f64::min);
    let max_x = points
        .iter()
        .map(|point| point.x)
        .fold(f64::NEG_INFINITY, f64::max);
    let min_y = points
        .iter()
        .map(|point| point.y)
        .fold(f64::INFINITY, f64::min);
    let max_y = points
        .iter()
        .map(|point| point.y)
        .fold(f64::NEG_INFINITY, f64::max);
    let cx = (min_x + max_x) * 0.5;
    let cy = (min_y + max_y) * 0.5;
    let rx = (max_x - min_x) * 0.5;
    let ry = (max_y - min_y) * 0.5;
    if rx <= 2.0 || ry <= 2.0 {
        return Vec::new();
    }
    let mut result = Vec::new();
    let ellipse_errors: Vec<f64> = points
        .iter()
        .map(|point| {
            let normalized = (((point.x - cx) / rx).powi(2) + ((point.y - cy) / ry).powi(2)).sqrt();
            (normalized - 1.0).abs() * rx.min(ry)
        })
        .collect();
    let ellipse_rms = rms(&ellipse_errors);
    let ellipse_max = ellipse_errors.iter().copied().fold(0.0, f64::max);
    let aspect = rx.min(ry) / rx.max(ry);
    if aspect < 0.94 && ellipse_rms <= tolerance && ellipse_max <= tolerance * 2.0 {
        result.push(GeometryCandidate {
            geometry: Geometry::Ellipse { cx, cy, rx, ry },
            transform: Transform::IDENTITY,
            kind: CandidateKind::Ellipse,
            fit_error: ellipse_rms,
            max_error: ellipse_max,
            confidence: (1.0 - ellipse_rms / (tolerance * 2.0)).clamp(0.0, 1.0),
            structural_penalty: 0.0,
        });
    }
    let rect_errors: Vec<f64> = points
        .iter()
        .map(|point| {
            (point.x - min_x)
                .abs()
                .min((point.x - max_x).abs())
                .min((point.y - min_y).abs())
                .min((point.y - max_y).abs())
        })
        .collect();
    let rect_rms = rms(&rect_errors);
    let rect_max = rect_errors.iter().copied().fold(0.0, f64::max);
    if rect_rms <= tolerance * 0.55 && rect_max <= tolerance * 1.25 {
        result.push(GeometryCandidate {
            geometry: Geometry::Rect {
                x: min_x,
                y: min_y,
                width: max_x - min_x,
                height: max_y - min_y,
            },
            transform: Transform::IDENTITY,
            kind: CandidateKind::Rect,
            fit_error: rect_rms,
            max_error: rect_max,
            confidence: (1.0 - rect_rms / tolerance).clamp(0.0, 1.0),
            structural_penalty: 0.0,
        });
    }
    result
}

fn rms(errors: &[f64]) -> f64 {
    (errors.iter().map(|error| error * error).sum::<f64>() / errors.len().max(1) as f64).sqrt()
}

fn expand_stable_core_geometry(geometry: &Geometry) -> Geometry {
    // Stable-region clustering excludes coverage pixels. Restore the small,
    // deterministic inset it introduces before raster validation; the candidate
    // is still rejected if this compensation does not improve the full image.
    match geometry {
        Geometry::Circle { cx, cy, radius } => Geometry::Circle {
            cx: *cx,
            cy: *cy,
            radius: radius + 0.95,
        },
        Geometry::Ellipse { cx, cy, rx, ry } => Geometry::Ellipse {
            cx: *cx,
            cy: *cy,
            rx: rx + 0.95,
            ry: ry + 0.95,
        },
        Geometry::Rect {
            x,
            y,
            width,
            height,
        } => Geometry::Rect {
            x: x - 0.5,
            y: y - 0.5,
            width: width + 1.0,
            height: height + 1.0,
        },
        Geometry::RoundedRect {
            x,
            y,
            width,
            height,
            rx,
            ry,
        } => Geometry::RoundedRect {
            x: x - 0.5,
            y: y - 0.5,
            width: width + 1.0,
            height: height + 1.0,
            rx: rx + 0.5,
            ry: ry + 0.5,
        },
        _ => geometry.clone(),
    }
}

fn layer_diagnostic(
    id: &str,
    primitive: &str,
    paint: [u8; 4],
    observed_ratio: f64,
    fragments: usize,
    rms: f64,
    max_error: f64,
    confidence: f64,
    support: usize,
) -> PretraceLayerDiagnostic {
    PretraceLayerDiagnostic {
        id: id.into(),
        primitive: primitive.into(),
        estimated_color: hex([paint[0], paint[1], paint[2]]),
        estimated_opacity: f64::from(paint[3]) / 255.0,
        paint_confidence: 0.995,
        observed_boundary_ratio: observed_ratio,
        extrapolated_boundary_ratio: 1.0 - observed_ratio,
        independent_fragments: fragments,
        fit_rms_px: rms,
        fit_max_error_px: max_error,
        geometry_confidence: confidence,
        geometry_support_pixels: support,
    }
}

fn layer_document(
    width: u32,
    height: u32,
    a: &LayerGeometry,
    b: &LayerGeometry,
    signature: &Signature,
) -> VectorDocument {
    let shape = |id: &str, geometry: Geometry, rgba: [u8; 4], z_index| VectorShape {
        id: id.into(),
        geometry,
        fill: Fill {
            paint: Paint::Color(hex([rgba[0], rgba[1], rgba[2]])),
            opacity: f64::from(rgba[3]) / 255.0,
            rule: FillRule::NonZero,
        },
        stroke: None,
        opacity: 1.0,
        transform: Transform::IDENTITY,
        z_index,
        metadata: ShapeMetadata {
            source: "pretrace-layer".into(),
            confidence: Some(0.95),
        },
    };
    let (za, zb) = if signature.a_over_b { (1, 0) } else { (0, 1) };
    VectorDocument {
        width: width as f64,
        height: height as f64,
        view_box: ViewBox {
            x: 0.0,
            y: 0.0,
            width: width as f64,
            height: height as f64,
        },
        shapes: vec![
            shape("pretrace-layer-a", a.geometry.clone(), signature.a.rgba, za),
            shape("pretrace-layer-b", b.geometry.clone(), signature.b.rgba, zb),
        ],
    }
}

fn trace_normalized_mask(mask: &[u8], width: u32, height: u32) -> Result<Option<Geometry>, String> {
    let mut pixels = Vec::with_capacity(mask.len() * 4);
    for value in mask {
        let channel = if *value > 0 { 0 } else { 255 };
        pixels.extend_from_slice(&[channel, channel, channel, 255]);
    }
    let mut config = Config::from_preset(VTracerPreset::Bw);
    config.hierarchical = Hierarchical::Cutout;
    config.filter_speckle = 2;
    config.path_precision = Some(2);
    let traced = vtracer::convert(
        ColorImage {
            pixels,
            width: width as usize,
            height: height as usize,
        },
        config,
    )?;
    let document = VectorDocument::from_svg(&traced.to_string())?;
    Ok(document
        .shapes
        .into_iter()
        .filter(|shape| match &shape.fill.paint {
            Paint::Color(color) => !color.eq_ignore_ascii_case("#ffffff"),
            Paint::LinearGradient(_) | Paint::RadialGradient(_) => true,
            Paint::None => false,
        })
        .max_by_key(|shape| shape.geometry.node_count())
        .map(|shape| bake_transform(shape.geometry, shape.transform)))
}

fn bake_transform(geometry: Geometry, transform: Transform) -> Geometry {
    if transform.is_identity() {
        return geometry;
    }
    match geometry {
        Geometry::Path(mut path) => {
            for command in &mut path.commands {
                *command = match command.clone() {
                    PathCommand::MoveTo(point) => PathCommand::MoveTo(transform.apply(point)),
                    PathCommand::LineTo(point) => PathCommand::LineTo(transform.apply(point)),
                    PathCommand::CubicBezier {
                        control1,
                        control2,
                        to,
                    } => PathCommand::CubicBezier {
                        control1: transform.apply(control1),
                        control2: transform.apply(control2),
                        to: transform.apply(to),
                    },
                    PathCommand::QuadraticBezier { control, to } => PathCommand::QuadraticBezier {
                        control: transform.apply(control),
                        to: transform.apply(to),
                    },
                    PathCommand::Arc {
                        rx,
                        ry,
                        x_axis_rotation,
                        large_arc,
                        sweep,
                        to,
                    } => PathCommand::Arc {
                        rx: rx * transform.a.abs(),
                        ry: ry * transform.d.abs(),
                        x_axis_rotation,
                        large_arc,
                        sweep,
                        to: transform.apply(to),
                    },
                    PathCommand::ClosePath => PathCommand::ClosePath,
                };
            }
            Geometry::Path(path)
        }
        other => other,
    }
}

fn render_geometry_mask(geometry: &Geometry, width: u32, height: u32) -> Result<Vec<u8>, String> {
    let document = VectorDocument {
        width: width as f64,
        height: height as f64,
        view_box: ViewBox {
            x: 0.0,
            y: 0.0,
            width: width as f64,
            height: height as f64,
        },
        shapes: vec![VectorShape {
            id: "mask".into(),
            geometry: geometry.clone(),
            fill: Fill {
                paint: Paint::Color("#ffffff".into()),
                opacity: 1.0,
                rule: FillRule::NonZero,
            },
            stroke: None,
            opacity: 1.0,
            transform: Transform::IDENTITY,
            z_index: 0,
            metadata: ShapeMetadata {
                source: "mask".into(),
                confidence: None,
            },
        }],
    };
    Ok(render_svg(
        &document.to_svg(SvgSerializationOptions::default()),
        width,
        height,
    )?
    .pixels
    .chunks_exact(4)
    .map(|pixel| u8::from(pixel[3] >= 128))
    .collect())
}

fn boundary_points(mask: &[u8], width: u32, height: u32) -> Vec<crate::svg::scene::Point> {
    let mut points = Vec::new();
    for y in 1..height.saturating_sub(1) as usize {
        for x in 1..width.saturating_sub(1) as usize {
            let index = y * width as usize + x;
            if mask[index] > 0 && is_boundary(mask, width as usize, index) {
                points.push(crate::svg::scene::Point {
                    x: x as f64 + 0.5,
                    y: y as f64 + 0.5,
                });
            }
        }
    }
    points
}

fn is_boundary(mask: &[u8], width: usize, index: usize) -> bool {
    [index - width, index - 1, index + 1, index + width]
        .into_iter()
        .any(|neighbor| mask[neighbor] == 0)
}

fn binary_iou(a: &[u8], b: &[u8]) -> f64 {
    let intersection = a.iter().zip(b).filter(|(a, b)| **a > 0 && **b > 0).count();
    let union = a.iter().zip(b).filter(|(a, b)| **a > 0 || **b > 0).count();
    intersection as f64 / union.max(1) as f64
}

fn locally_stable(source: &[u8], width: u32, x: u32, y: u32, rgba: [u8; 4]) -> bool {
    let neighbors = [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)];
    neighbors.into_iter().all(|(nx, ny)| {
        let value = pixel(source, (ny * width + nx) as usize);
        rgba_error(rgba, value) <= 0.025
    })
}

fn transparent_border(source: &[u8], width: u32, height: u32) -> bool {
    let mut total = 0usize;
    let mut transparent = 0usize;
    for x in 0..width {
        for y in [0, height.saturating_sub(1)] {
            total += 1;
            transparent += usize::from(source[((y * width + x) * 4 + 3) as usize] <= 8);
        }
    }
    for y in 1..height.saturating_sub(1) {
        for x in [0, width.saturating_sub(1)] {
            total += 1;
            transparent += usize::from(source[((y * width + x) * 4 + 3) as usize] <= 8);
        }
    }
    transparent as f64 / total.max(1) as f64 >= 0.92
}

fn close_rgba(pixel: &[u8], expected: [u8; 4], tolerance: u8) -> bool {
    pixel
        .iter()
        .zip(expected)
        .all(|(a, b)| a.abs_diff(b) <= tolerance)
}

fn rgba_error(a: [u8; 4], b: [u8; 4]) -> f64 {
    let aa = f64::from(a[3]) / 255.0;
    let ab = f64::from(b[3]) / 255.0;
    let mut error = (aa - ab).abs();
    for channel in 0..3 {
        error += (f64::from(a[channel]) / 255.0 * aa - f64::from(b[channel]) / 255.0 * ab).abs();
    }
    error / 4.0
}

fn pixel(source: &[u8], index: usize) -> [u8; 4] {
    [
        source[index * 4],
        source[index * 4 + 1],
        source[index * 4 + 2],
        source[index * 4 + 3],
    ]
}

fn rejected(eligibility_time: Duration, reason: &str) -> PretraceAnalysis {
    PretraceAnalysis {
        candidate: None,
        summary: PretraceSummary {
            background_analysis_time_ms: 0.0,
            inversion_time_ms: 0.0,
            pseudo_alpha_time_ms: 0.0,
            background: None,
            inversion: Vec::new(),
            eligibility_time_ms: ms(eligibility_time),
            segmentation_time_ms: 0.0,
            edge_analysis_time_ms: 0.0,
            geometry_hypothesis_time_ms: 0.0,
            alternate_trace_time_ms: 0.0,
            validation_time_ms: 0.0,
            cache_hits: 0,
            eligible: false,
            accepted: false,
            layers: Vec::new(),
            observed_overlap_pixels: 0,
            predicted_overlap_pixels: 0,
            overlap_iou: 0.0,
            paint_agreement: 0.0,
            stacking: "undetermined".into(),
            vtracer_fidelity: 0.0,
            layer_fidelity: 0.0,
            layer_perceptual_error: 0.0,
            layer_alpha_error: 0.0,
            layer_edge_error: 0.0,
            reason: reason.into(),
        },
    }
}

fn cache_get(key: &str) -> Option<PretraceAnalysis> {
    let cache = CACHE.get_or_init(|| Mutex::new(VecDeque::new()));
    let mut entries = cache.lock().ok()?;
    let index = entries.iter().position(|(entry, _)| entry == key)?;
    let entry = entries.remove(index)?;
    let value = entry.1.clone();
    entries.push_front(entry);
    Some(value)
}

fn cache_put(key: String, value: PretraceAnalysis) {
    if let Ok(mut entries) = CACHE.get_or_init(|| Mutex::new(VecDeque::new())).lock() {
        entries.push_front((key, value));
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

fn hex(rgb: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

pub(super) fn source_over_rgba(
    foreground: [u8; 3],
    foreground_alpha: f64,
    background: [u8; 3],
    background_alpha: f64,
) -> [u8; 4] {
    source_over(
        [
            foreground[0],
            foreground[1],
            foreground[2],
            (foreground_alpha * 255.0).round() as u8,
        ],
        [
            background[0],
            background[1],
            background[2],
            (background_alpha * 255.0).round() as u8,
        ],
    )
}

pub(super) fn source_over_rgb(
    foreground: [u8; 3],
    foreground_alpha: f64,
    background: [u8; 3],
    background_alpha: f64,
) -> [u8; 3] {
    let value = source_over_rgba(foreground, foreground_alpha, background, background_alpha);
    [value[0], value[1], value[2]]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(svg: &str, width: u32, height: u32) -> Vec<u8> {
        render_svg(svg, width, height).unwrap().pixels
    }

    #[test]
    fn detects_two_circle_compositing_signature_and_builds_semantic_layers() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128"><circle cx="48" cy="64" r="34" fill="#ef3151" fill-opacity=".5"/><circle cx="80" cy="64" r="34" fill="#3277e6" fill-opacity=".5"/></svg>"##;
        let source = render(svg, 128, 128);
        let analysis = analyze(&source, 128, 128, &ProcessingMode::Balanced, "test").unwrap();
        assert!(analysis.summary.eligible, "{}", analysis.summary.reason);
        assert_eq!(analysis.summary.layers.len(), 2);
        assert!(analysis
            .summary
            .layers
            .iter()
            .all(|layer| layer.primitive == "Circle"));
        assert!(analysis.summary.overlap_iou >= 0.82);
        let candidate = analysis.candidate.as_ref().unwrap();
        assert_eq!(candidate.shapes.len(), 2);
        assert!(candidate
            .shapes
            .iter()
            .all(|shape| matches!(shape.geometry, Geometry::Circle { .. })));
    }

    #[test]
    fn flat_opaque_lookalike_and_fake_overlap_are_rejected() {
        let opaque = r##"<svg xmlns="http://www.w3.org/2000/svg" width="96" height="64"><rect x="4" y="8" width="30" height="48" fill="red"/><rect x="34" y="8" width="28" height="48" fill="purple"/><rect x="62" y="8" width="30" height="48" fill="blue"/></svg>"##;
        let source = render(opaque, 96, 64);
        assert!(
            !analyze(&source, 96, 64, &ProcessingMode::Balanced, "opaque")
                .unwrap()
                .summary
                .eligible
        );

        let fake = r##"<svg xmlns="http://www.w3.org/2000/svg" width="96" height="64"><rect x="4" y="8" width="30" height="48" fill="#ef3151" fill-opacity=".5"/><rect x="34" y="8" width="28" height="48" fill="#00ff00" fill-opacity=".75"/><rect x="62" y="8" width="30" height="48" fill="#3277e6" fill-opacity=".5"/></svg>"##;
        let source = render(fake, 96, 64);
        let result = analyze(&source, 96, 64, &ProcessingMode::Balanced, "fake").unwrap();
        assert!(result.candidate.is_none());
    }

    #[test]
    fn hidden_and_tiny_sliver_geometry_is_rejected_by_boundary_coverage() {
        let hidden = r##"<svg xmlns="http://www.w3.org/2000/svg" width="96" height="64"><circle cx="44" cy="32" r="25" fill="red" fill-opacity=".5"/><circle cx="47" cy="32" r="25" fill="blue" fill-opacity=".6"/></svg>"##;
        let source = render(hidden, 96, 64);
        let result = analyze(&source, 96, 64, &ProcessingMode::Balanced, "hidden").unwrap();
        assert!(result.candidate.is_none());
    }

    #[test]
    fn candidate_competes_with_and_beats_flattened_vtracer_scene() {
        let reference = r##"<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128"><circle cx="48" cy="64" r="34" fill="#ef3151" fill-opacity=".5"/><circle cx="80" cy="64" r="34" fill="#3277e6" fill-opacity=".5"/></svg>"##;
        let source = render(reference, 128, 128);
        let baseline = VectorDocument::from_svg(include_str!(
            "../../../fixtures/references/alpha-overlap-circles-vtracer.svg"
        ))
        .unwrap();
        let analysis =
            analyze(&source, 128, 128, &ProcessingMode::Balanced, "competition").unwrap();
        let (chosen, summary) = compete_with_vtracer(
            analysis,
            &baseline,
            &source,
            128,
            128,
            &ProcessingMode::Balanced,
        )
        .unwrap();
        assert!(summary.accepted, "{}", summary.reason);
        assert_eq!(chosen.shapes.len(), 2);
        assert!(summary.layer_fidelity > summary.vtracer_fidelity + 5.0);
    }

    #[test]
    fn analysis_is_deterministic_and_cached() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="96" height="64"><circle cx="34" cy="32" r="24" fill="red" fill-opacity=".5"/><circle cx="62" cy="32" r="24" fill="blue" fill-opacity=".5"/></svg>"##;
        let source = render(svg, 96, 64);
        let first = analyze(&source, 96, 64, &ProcessingMode::Balanced, "cache").unwrap();
        let second = analyze(&source, 96, 64, &ProcessingMode::Balanced, "cache").unwrap();
        assert!(second.summary.cache_hits > first.summary.cache_hits);
        assert_eq!(first.summary.overlap_iou, second.summary.overlap_iou);
        assert_eq!(first.candidate, second.candidate);
    }

    #[test]
    fn normalized_mask_trace_keeps_geometry_separate_from_paint() {
        let mut mask = vec![0; 64 * 64];
        for y in 12..52 {
            for x in 10..54 {
                let wave = ((x as f64 - 32.0) / 8.0).sin() * 3.0;
                if y as f64 >= 16.0 + wave && y as f64 <= 48.0 + wave {
                    mask[y * 64 + x] = 1;
                }
            }
        }
        let geometry = trace_normalized_mask(&mask, 64, 64).unwrap().unwrap();
        assert!(matches!(geometry, Geometry::Path(_)));
        let rendered = render_geometry_mask(&geometry, 64, 64).unwrap();
        assert!(
            binary_iou(&mask, &rendered) > 0.9,
            "{}",
            binary_iou(&mask, &rendered)
        );
    }

    #[test]
    fn region_relationship_masks_include_the_observed_overlap() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="96" height="64"><rect x="8" y="8" width="48" height="48" fill="#ef4444" fill-opacity=".5"/><rect x="40" y="8" width="48" height="48" fill="#2563eb" fill-opacity=".6"/></svg>"##;
        let source = render(svg, 96, 64);
        let config = PretraceConfig::for_mode(&ProcessingMode::Balanced);
        let clusters = stable_clusters(&source, 96, 64, config);
        let signature = detect_signature(&clusters, config).unwrap();
        let (a, b, overlap) = build_layer_masks(&source, &signature, 96, 64);
        let predicted: Vec<u8> = a
            .iter()
            .zip(&b)
            .map(|(a, b)| u8::from(*a > 0 && *b > 0))
            .collect();
        let observed: Vec<u8> = source
            .chunks_exact(4)
            .map(|pixel| u8::from(close_rgba(pixel, signature.overlap.rgba, 4)))
            .collect();
        assert!(overlap > config.minimum_region_pixels);
        assert!(binary_iou(&predicted, &observed) > 0.95);
    }

    #[test]
    fn partial_evidence_recovers_ellipses_and_rectangles_directly() {
        for (key, svg, primitive) in [
            (
                "ellipses",
                include_str!("../../../fixtures/references/pretrace-ellipses.svg"),
                "Ellipse",
            ),
            (
                "rectangles",
                include_str!("../../../fixtures/references/pretrace-rectangles.svg"),
                "Rect",
            ),
        ] {
            let source = render(svg, 128, 128);
            let analysis = analyze(&source, 128, 128, &ProcessingMode::Balanced, key).unwrap();
            assert!(analysis.candidate.is_some(), "{}", analysis.summary.reason);
            assert_eq!(analysis.summary.layers.len(), 2);
            assert!(analysis
                .summary
                .layers
                .iter()
                .all(|layer| layer.primitive == primitive));
            assert!(analysis.summary.layers.iter().all(|layer| {
                layer.observed_boundary_ratio >= 0.55
                    && layer.extrapolated_boundary_ratio <= 0.45
                    && layer.independent_fragments > 0
            }));
        }
    }

    #[test]
    fn three_layers_are_not_misrepresented_as_two() {
        let svg = include_str!("../../../fixtures/references/composite-three-layer.svg");
        let source = render(svg, 128, 128);
        let analysis =
            analyze(&source, 128, 128, &ProcessingMode::Balanced, "three-layers").unwrap();
        assert!(analysis.candidate.is_none());
        assert!(!analysis.summary.accepted);
    }

    #[test]
    fn known_background_hands_pseudo_alpha_to_existing_pretrace() {
        let svg = include_str!("../../../fixtures/references/known-bg-circles-white.svg");
        let source = render(svg, 128, 128);
        let analysis = analyze(
            &source,
            128,
            128,
            &ProcessingMode::Balanced,
            "known-background-handoff",
        )
        .unwrap();
        assert!(analysis.candidate.is_some(), "{}", analysis.summary.reason);
        assert_eq!(analysis.candidate.as_ref().unwrap().shapes.len(), 3);
        assert_eq!(
            analysis.summary.background.as_ref().unwrap().color,
            "#ffffff"
        );
        assert_eq!(analysis.summary.inversion.len(), 2);
        assert!(analysis
            .summary
            .layers
            .iter()
            .all(|layer| layer.primitive == "Circle"));
    }

    #[test]
    fn known_background_candidate_still_competes_with_vtracer() {
        let svg = include_str!("../../../fixtures/references/known-bg-circles-white.svg");
        let source = render(svg, 128, 128);
        let analysis = analyze(
            &source,
            128,
            128,
            &ProcessingMode::Balanced,
            "known-background-competition",
        )
        .unwrap();
        let baseline = VectorDocument::from_svg(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128"><rect width="128" height="128" fill="white"/></svg>"##,
        )
        .unwrap();
        let (chosen, summary) = compete_with_vtracer(
            analysis,
            &baseline,
            &source,
            128,
            128,
            &ProcessingMode::Balanced,
        )
        .unwrap();
        assert!(summary.accepted);
        assert_eq!(chosen.shapes.len(), 3);
    }
}
