//! Bounded, deterministic Max Precision error attribution and local refinement.
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{Mutex, OnceLock},
};

use crate::timing::Instant;

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::{
    appearance::compositing::CompositingSummary,
    lowres::LowResSummary,
    semantic::shape_bounds,
    simplify::{fit_local_points, topology},
    structure::StructureSummary,
    svg::scene::{
        Geometry, Paint, PathCommand, PathGeometry, Point, SvgSerializationOptions, VectorDocument,
        VectorShape,
    },
    validation::{compare_rgba, pixel_oklab_error, render_svg, sobel_at, FidelityWeights},
    vectorization::Preset,
};

const CACHE_LIMIT: usize = 128;
static FAILED_ATTEMPTS: OnceLock<Mutex<VecDeque<String>>> = OnceLock::new();

#[derive(Clone, Copy, Debug)]
pub struct AdaptiveConfig {
    pub max_rounds: usize,
    pub max_regions: usize,
    pub max_candidates: usize,
    pub max_raster_pixels: u64,
    pub error_threshold: f64,
    pub minimum_region_pixels: usize,
    pub minimum_region_total_error: f64,
    pub minimum_local_improvement: f64,
    pub minimum_global_fidelity_gain: f64,
    pub primitive_step_px: f64,
    pub max_path_candidates_per_region: usize,
    pub max_structural_candidates_per_group: usize,
    pub max_lowres_retries: usize,
    pub max_compositing_retries: usize,
    pub expensive_operation_min_contribution: f64,
}

impl AdaptiveConfig {
    pub fn for_preset(preset: &Preset) -> Self {
        let activity = match preset {
            Preset::Logo | Preset::Auto => 1.0,
            Preset::LineArt => 0.90,
            Preset::Illustration => 0.65,
            Preset::Detailed => 0.35,
        };
        Self {
            max_rounds: 2,
            max_regions: (4.0_f64 * activity).ceil() as usize,
            max_candidates: (28.0_f64 * activity).ceil() as usize,
            max_raster_pixels: (24_000_000.0 * activity) as u64,
            error_threshold: 0.075 / activity.max(0.35),
            minimum_region_pixels: 4,
            minimum_region_total_error: 0.55 / activity.max(0.35),
            minimum_local_improvement: 0.025 / activity.max(0.35),
            minimum_global_fidelity_gain: 0.002 / activity.max(0.35),
            primitive_step_px: 0.25 * activity,
            max_path_candidates_per_region: (6.0_f64 * activity).ceil() as usize,
            max_structural_candidates_per_group: (5.0_f64 * activity).ceil() as usize,
            max_lowres_retries: usize::from(activity >= 0.65),
            max_compositing_retries: (2.0_f64 * activity).ceil() as usize,
            expensive_operation_min_contribution: 0.12 / activity.max(0.35),
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ErrorCause {
    GeometryBoundary,
    PrimitiveMismatch,
    CurveFit,
    Position,
    Size,
    FillColor,
    Opacity,
    StrokeWidth,
    StrokeGeometry,
    LayerCompositing,
    StructuralRelationship,
    LowResolutionGeometry,
    TopologyRisk,
    Unknown,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShapeErrorAttribution {
    pub shape_id: String,
    pub covered_error: f64,
    pub edge_error: f64,
    pub interior_error: f64,
    pub overlap_error: f64,
    pub z_order: usize,
    pub contribution_confidence: f64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorRegion {
    pub id: usize,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub pixel_count: usize,
    pub total_error: f64,
    pub average_error: f64,
    pub peak_error: f64,
    pub perceptual_error: f64,
    pub alpha_error: f64,
    pub edge_error: f64,
    pub importance: f64,
    pub contribution: f64,
    pub involved_shapes: Vec<String>,
    pub shape_attributions: Vec<ShapeErrorAttribution>,
    pub group_id: Option<String>,
    pub attribution_confidence: f64,
    pub cause: ErrorCause,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RefinementAttempt {
    pub round: usize,
    pub region_id: usize,
    pub shape_id: String,
    pub cause: ErrorCause,
    pub operation: String,
    pub adapter: String,
    pub segment_ids: Vec<usize>,
    pub group_id: Option<String>,
    pub candidates: usize,
    pub local_error_before: f64,
    pub local_error_after: f64,
    pub fidelity_before: f64,
    pub fidelity_after: f64,
    pub accepted: bool,
    pub reason: String,
    pub cost_ms: f64,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdapterUsage {
    pub adapter: String,
    pub attempts: usize,
    pub accepts: usize,
    pub cost_ms: f64,
    pub fidelity_gain: f64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdaptiveSummary {
    pub initial_fidelity: f64,
    pub final_fidelity: f64,
    pub rounds: usize,
    pub error_regions: usize,
    pub regions_examined: usize,
    pub operations_tried: usize,
    pub candidates_rendered: usize,
    pub raster_pixels_rendered: u64,
    pub accepted_changes: usize,
    pub cache_hits: usize,
    pub additional_lowres_invocations: usize,
    pub additional_bezier_invocations: usize,
    pub structural_group_renders: usize,
    pub compositing_retries: usize,
    pub error_analysis_time_ms: f64,
    pub clustering_time_ms: f64,
    pub attribution_time_ms: f64,
    pub planning_time_ms: f64,
    pub candidate_generation_time_ms: f64,
    pub local_validation_time_ms: f64,
    pub global_validation_time_ms: f64,
    pub total_time_ms: f64,
    pub fidelity_gain_per_100ms: f64,
    pub early_exit_reason: Option<String>,
    pub regions: Vec<ErrorRegion>,
    pub attempts: Vec<RefinementAttempt>,
    pub adapter_usage: Vec<AdapterUsage>,
}

#[derive(Clone, Copy, Default)]
pub struct AdaptiveContext<'a> {
    pub structure: Option<&'a StructureSummary>,
    pub low_resolution: Option<&'a LowResSummary>,
    pub compositing: Option<&'a CompositingSummary>,
}

#[derive(Clone, Copy)]
struct ErrorSample {
    perceptual: f64,
    alpha: f64,
    edge: f64,
    combined: f64,
}

pub fn analyze_error_regions(
    document: &VectorDocument,
    source: &[u8],
    width: u32,
    height: u32,
    preset: &Preset,
    context: AdaptiveContext<'_>,
) -> Result<Vec<ErrorRegion>, String> {
    let cfg = AdaptiveConfig::for_preset(preset);
    let rendered = render_document(document, width, height)?;
    let field = error_field(source, &rendered, width, height);
    let mut regions = cluster_regions(&field, width, height, cfg);
    attribute_regions(&mut regions, &field, document, width, height, cfg, context)?;
    Ok(regions)
}

pub fn refine_max_precision(
    document: &mut VectorDocument,
    source: &[u8],
    width: u32,
    height: u32,
    preset: &Preset,
) -> Result<AdaptiveSummary, String> {
    refine_max_precision_with_context(
        document,
        source,
        width,
        height,
        preset,
        AdaptiveContext::default(),
    )
}

pub fn refine_max_precision_with_context(
    document: &mut VectorDocument,
    source: &[u8],
    width: u32,
    height: u32,
    preset: &Preset,
    context: AdaptiveContext<'_>,
) -> Result<AdaptiveSummary, String> {
    let total_started = Instant::now();
    let cfg = AdaptiveConfig::for_preset(preset);
    let mut candidates_rendered = 0;
    let mut raster_pixels_rendered = 0;
    let mut cache_hits = 0;
    let mut attempts = Vec::new();
    let mut regions_examined = 0;
    let mut accepted_changes = 0;
    let mut candidate_generation_time = 0.0;
    let mut local_validation_time = 0.0;
    let mut global_validation_time = 0.0;
    let mut planning_time = 0.0;
    let mut analysis_time = 0.0;
    let mut clustering_time = 0.0;
    let mut attribution_time = 0.0;
    let mut additional_bezier_invocations = 0;
    let mut additional_lowres_invocations = 0;
    let mut structural_group_renders = 0;
    let mut compositing_retries = 0;

    let initial_render = render_document(document, width, height)?;
    let initial_metrics = compare_rgba(
        source,
        &initial_render,
        width,
        height,
        FidelityWeights::default(),
    )?;
    let initial_fidelity = initial_metrics.raster_fidelity;
    let mut current_fidelity = initial_fidelity;
    let mut final_regions = Vec::new();
    let mut rounds = 0;

    for round in 1..=cfg.max_rounds {
        let analysis_started = Instant::now();
        let current_render = render_document(document, width, height)?;
        let field = error_field(source, &current_render, width, height);
        analysis_time += elapsed_ms(analysis_started);
        let cluster_started = Instant::now();
        let mut regions = cluster_regions(&field, width, height, cfg);
        clustering_time += elapsed_ms(cluster_started);
        let attribution_started = Instant::now();
        attribute_regions(&mut regions, &field, document, width, height, cfg, context)?;
        attribution_time += elapsed_ms(attribution_started);
        if regions.is_empty() {
            final_regions = regions;
            break;
        }
        if current_fidelity >= 99.995 && regions[0].peak_error < 0.18 {
            final_regions = regions;
            break;
        }
        rounds = round;
        let mut accepted_this_round = false;
        for region in regions.iter().take(cfg.max_regions) {
            if candidates_rendered >= cfg.max_candidates
                || raster_pixels_rendered >= cfg.max_raster_pixels
            {
                break;
            }
            regions_examined += 1;
            let planning_started = Instant::now();
            let plans = plan_region(region, document, cfg, context);
            planning_time += elapsed_ms(planning_started);
            for (shape_index, operation) in plans {
                if candidates_rendered >= cfg.max_candidates {
                    break;
                }
                if (operation == "RetryLowResLocal"
                    && additional_lowres_invocations >= cfg.max_lowres_retries)
                    || (operation == "RefineCompositing"
                        && compositing_retries >= cfg.max_compositing_retries)
                {
                    continue;
                }
                let attempt_started = Instant::now();
                let shape_id = document.shapes[shape_index].id.clone();
                let adapter = adapter_name(&operation).to_string();
                let segment_ids = if operation == "RefinePath" || operation == "RetryLowResLocal" {
                    match &document.shapes[shape_index].geometry {
                        Geometry::Path(path) => path_segments_in_region(path, document, region),
                        _ => vec![],
                    }
                } else {
                    vec![]
                };
                let group_id = region.group_id.clone();
                let key = attempt_key(source, document, region, &shape_id, &operation);
                if failed_before(&key) {
                    cache_hits += 1;
                    continue;
                }
                let generation_started = Instant::now();
                let variants = document_variants(
                    document,
                    shape_index,
                    &operation,
                    source,
                    width,
                    region,
                    cfg,
                    context,
                );
                if operation == "RefinePath" {
                    additional_bezier_invocations += 1;
                } else if operation == "RetryLowResLocal" {
                    additional_lowres_invocations += 1;
                } else if operation.starts_with("RefineStructure:") {
                    structural_group_renders += 1;
                } else if operation == "RefineCompositing" {
                    compositing_retries += 1;
                }
                candidate_generation_time += elapsed_ms(generation_started);
                let local_before = region_error(&field, width, region);
                let source_local = crop_rgba(source, width, region);
                let crop_pixels = u64::from(region.width) * u64::from(region.height);
                let mut best: Option<(VectorDocument, f64, f64)> = None;
                let mut evaluated = 0;
                for candidate in variants {
                    if candidates_rendered >= cfg.max_candidates
                        || raster_pixels_rendered + crop_pixels > cfg.max_raster_pixels
                    {
                        break;
                    }
                    let validation_started = Instant::now();
                    let local_render = render_region(&candidate, width, height, region)?;
                    let candidate_field =
                        error_field(&source_local, &local_render, region.width, region.height);
                    let local_after = candidate_field.iter().map(|s| s.combined).sum::<f64>();
                    local_validation_time += elapsed_ms(validation_started);
                    candidates_rendered += 1;
                    evaluated += 1;
                    raster_pixels_rendered += crop_pixels;
                    if local_before - local_after < cfg.minimum_local_improvement {
                        continue;
                    }
                    let global_started = Instant::now();
                    let rendered = render_document(&candidate, width, height)?;
                    let global =
                        compare_rgba(source, &rendered, width, height, FidelityWeights::default())?
                            .raster_fidelity;
                    global_validation_time += elapsed_ms(global_started);
                    raster_pixels_rendered += u64::from(width) * u64::from(height);
                    let improves = global - current_fidelity >= cfg.minimum_global_fidelity_gain
                        && topology_safe(document, &candidate);
                    if improves && best.as_ref().is_none_or(|(_, _, f)| global > *f) {
                        best = Some((candidate, local_after, global));
                    }
                }
                let fidelity_before = current_fidelity;
                if let Some((candidate, local_after, global)) = best {
                    *document = candidate;
                    current_fidelity = global;
                    accepted_changes += 1;
                    accepted_this_round = true;
                    attempts.push(RefinementAttempt{round,region_id:region.id,shape_id,cause:region.cause,operation,adapter,segment_ids,group_id,candidates:evaluated,local_error_before:local_before,local_error_after:local_after,fidelity_before,fidelity_after:global,accepted:true,reason:"Accepted: local error decreased and full-document Raster Fidelity improved".into(),cost_ms:elapsed_ms(attempt_started)});
                    break;
                } else {
                    remember_failure(key);
                    attempts.push(RefinementAttempt{round,region_id:region.id,shape_id,cause:region.cause,operation,adapter,segment_ids,group_id,candidates:evaluated,local_error_before:local_before,local_error_after:local_before,fidelity_before,fidelity_after:fidelity_before,accepted:false,reason:"Rejected: no candidate passed local, global, topology, and minimum-gain gates".into(),cost_ms:elapsed_ms(attempt_started)});
                }
            }
            if accepted_this_round {
                break;
            }
        }
        final_regions = regions;
        if !accepted_this_round {
            break;
        }
    }
    let total_time_ms = elapsed_ms(total_started);
    let gain = current_fidelity - initial_fidelity;
    let mut usage: BTreeMap<String, AdapterUsage> = BTreeMap::new();
    for attempt in &attempts {
        let entry = usage
            .entry(attempt.adapter.clone())
            .or_insert_with(|| AdapterUsage {
                adapter: attempt.adapter.clone(),
                ..Default::default()
            });
        entry.attempts += 1;
        entry.accepts += usize::from(attempt.accepted);
        entry.cost_ms += attempt.cost_ms;
        if attempt.accepted {
            entry.fidelity_gain += attempt.fidelity_after - attempt.fidelity_before;
        }
    }
    Ok(AdaptiveSummary {
        initial_fidelity,
        final_fidelity: current_fidelity,
        rounds,
        error_regions: final_regions.len(),
        regions_examined,
        operations_tried: attempts.len(),
        candidates_rendered,
        raster_pixels_rendered,
        accepted_changes,
        cache_hits,
        additional_lowres_invocations,
        additional_bezier_invocations,
        structural_group_renders,
        compositing_retries,
        error_analysis_time_ms: analysis_time,
        clustering_time_ms: clustering_time,
        attribution_time_ms: attribution_time,
        planning_time_ms: planning_time,
        candidate_generation_time_ms: candidate_generation_time,
        local_validation_time_ms: local_validation_time,
        global_validation_time_ms: global_validation_time,
        total_time_ms,
        fidelity_gain_per_100ms: if total_time_ms > 0.0 {
            gain * 100.0 / total_time_ms
        } else {
            0.0
        },
        early_exit_reason: if rounds == 0 {
            Some("No important error region required refinement".into())
        } else if accepted_changes == 0 {
            Some("No safe refinement found".into())
        } else {
            None
        },
        regions: final_regions,
        attempts,
        adapter_usage: usage.into_values().collect(),
    })
}

fn adapter_name(operation: &str) -> &'static str {
    match operation {
        "RefinePrimitive" => "Primitive",
        "RefinePath" => "Path",
        "RefineStructure" => "Structure",
        "RetryLowResLocal" => "LowRes",
        "RefinePaint" | "RefineOpacity" => "Paint",
        "RefineStroke" => "Stroke",
        "RefineCompositing" => "Compositing",
        _ => "Unknown",
    }
}

fn render_document(document: &VectorDocument, w: u32, h: u32) -> Result<Vec<u8>, String> {
    Ok(render_svg(&document.to_svg(SvgSerializationOptions::default()), w, h)?.pixels)
}

fn render_region(
    document: &VectorDocument,
    w: u32,
    h: u32,
    region: &ErrorRegion,
) -> Result<Vec<u8>, String> {
    let mut local = document.clone();
    local.width = region.width as f64;
    local.height = region.height as f64;
    local.view_box.x = document.view_box.x + region.x as f64 / w as f64 * document.view_box.width;
    local.view_box.y = document.view_box.y + region.y as f64 / h as f64 * document.view_box.height;
    local.view_box.width = region.width as f64 / w as f64 * document.view_box.width;
    local.view_box.height = region.height as f64 / h as f64 * document.view_box.height;
    render_document(&local, region.width, region.height)
}

fn crop_rgba(source: &[u8], w: u32, region: &ErrorRegion) -> Vec<u8> {
    let mut out = Vec::with_capacity((region.width * region.height * 4) as usize);
    for y in region.y..region.y + region.height {
        let start = ((y * w + region.x) * 4) as usize;
        let end = start + (region.width * 4) as usize;
        out.extend_from_slice(&source[start..end]);
    }
    out
}

fn error_field(source: &[u8], rendered: &[u8], w: u32, h: u32) -> Vec<ErrorSample> {
    let mut out = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) as usize;
            let a = &source[i * 4..i * 4 + 4];
            let b = &rendered[i * 4..i * 4 + 4];
            let aa = a[3] as f64 / 255.0;
            let ba = b[3] as f64 / 255.0;
            let perceptual = pixel_oklab_error(a, b);
            let alpha = (aa - ba).abs();
            let edge = (sobel_at(source, w as usize, h as usize, x as usize, y as usize)
                - sobel_at(rendered, w as usize, h as usize, x as usize, y as usize))
            .abs();
            let combined = 0.55 * perceptual + 0.25 * alpha + 0.20 * edge;
            out.push(ErrorSample {
                perceptual,
                alpha,
                edge,
                combined,
            });
        }
    }
    out
}

fn cluster_regions(field: &[ErrorSample], w: u32, h: u32, cfg: AdaptiveConfig) -> Vec<ErrorRegion> {
    let mut seen = vec![false; field.len()];
    let mut regions = Vec::new();
    for start in 0..field.len() {
        if seen[start] || field[start].combined < cfg.error_threshold {
            continue;
        }
        let mut q = VecDeque::from([start]);
        seen[start] = true;
        let mut ids = Vec::new();
        while let Some(i) = q.pop_front() {
            ids.push(i);
            let x = i as u32 % w;
            let y = i as u32 / w;
            for (nx, ny) in [
                (x.wrapping_sub(1), y),
                (x + 1, y),
                (x, y.wrapping_sub(1)),
                (x, y + 1),
            ] {
                if nx < w && ny < h {
                    let n = (ny * w + nx) as usize;
                    if !seen[n] && field[n].combined >= cfg.error_threshold {
                        seen[n] = true;
                        q.push_back(n)
                    }
                }
            }
        }
        let total = ids.iter().map(|i| field[*i].combined).sum::<f64>();
        if ids.len() < cfg.minimum_region_pixels && total < cfg.minimum_region_total_error {
            continue;
        }
        let minx = ids.iter().map(|i| *i as u32 % w).min().unwrap();
        let maxx = ids.iter().map(|i| *i as u32 % w).max().unwrap();
        let miny = ids.iter().map(|i| *i as u32 / w).min().unwrap();
        let maxy = ids.iter().map(|i| *i as u32 / w).max().unwrap();
        let peak = ids.iter().map(|i| field[*i].combined).fold(0.0, f64::max);
        let sum = |f: fn(ErrorSample) -> f64| ids.iter().map(|i| f(field[*i])).sum::<f64>();
        regions.push(ErrorRegion {
            id: 0,
            x: minx,
            y: miny,
            width: maxx - minx + 1,
            height: maxy - miny + 1,
            pixel_count: ids.len(),
            total_error: total,
            average_error: total / ids.len() as f64,
            peak_error: peak,
            perceptual_error: sum(|s| s.perceptual),
            alpha_error: sum(|s| s.alpha),
            edge_error: sum(|s| s.edge),
            importance: total * (1.0 + peak * 0.25),
            contribution: 0.0,
            involved_shapes: vec![],
            shape_attributions: vec![],
            group_id: None,
            attribution_confidence: 0.0,
            cause: ErrorCause::Unknown,
        });
    }
    regions.sort_by(|a, b| b.importance.total_cmp(&a.importance));
    let total = regions.iter().map(|r| r.total_error).sum::<f64>().max(1e-9);
    for (i, r) in regions.iter_mut().enumerate() {
        r.id = i + 1;
        r.contribution = r.total_error / total
    }
    regions
}

fn attribute_regions(
    regions: &mut [ErrorRegion],
    field: &[ErrorSample],
    document: &VectorDocument,
    raster_width: u32,
    raster_height: u32,
    cfg: AdaptiveConfig,
    context: AdaptiveContext<'_>,
) -> Result<(), String> {
    for region in regions {
        let rx = document.view_box.x
            + region.x as f64 / raster_width.max(1) as f64 * document.view_box.width;
        let ry = document.view_box.y
            + region.y as f64 / raster_height.max(1) as f64 * document.view_box.height;
        let rw = region.width as f64 / raster_width.max(1) as f64 * document.view_box.width;
        let rh = region.height as f64 / raster_height.max(1) as f64 * document.view_box.height;
        let mut masks = Vec::new();
        for (z_order, shape) in document.shapes.iter().enumerate().rev() {
            if let Some(b) = shape_bounds(shape) {
                if b.x + b.width + 2.0 >= rx
                    && b.x - 2.0 <= rx + rw
                    && b.y + b.height + 2.0 >= ry
                    && b.y - 2.0 <= ry + rh
                {
                    let mut isolated = document.clone();
                    isolated.shapes = vec![shape.clone()];
                    let mask = render_region(&isolated, raster_width, raster_height, region)?;
                    if mask.chunks_exact(4).any(|p| p[3] > 8) {
                        masks.push((z_order, shape.id.clone(), mask));
                    }
                }
            }
        }
        let mut overlap = vec![0u8; (region.width * region.height) as usize];
        for (_, _, mask) in &masks {
            for (i, p) in mask.chunks_exact(4).enumerate() {
                overlap[i] = overlap[i].saturating_add(u8::from(p[3] > 8));
            }
        }
        for (z_order, id, mask) in masks {
            let mut covered_error = 0.0;
            let mut edge_error = 0.0;
            let mut interior_error = 0.0;
            let mut overlap_error = 0.0;
            for ly in 0..region.height {
                for lx in 0..region.width {
                    let li = (ly * region.width + lx) as usize;
                    let alpha = mask[li * 4 + 3];
                    if alpha <= 8 {
                        continue;
                    }
                    let gi = ((region.y + ly) * raster_width + region.x + lx) as usize;
                    let e = field[gi].combined;
                    if e < cfg.error_threshold {
                        continue;
                    }
                    covered_error += e;
                    let boundary =
                        alpha < 247 || mask_boundary(&mask, region.width, region.height, lx, ly);
                    if boundary {
                        edge_error += e;
                    } else {
                        interior_error += e;
                    }
                    if overlap[li] > 1 {
                        overlap_error += e;
                    }
                }
            }
            if covered_error > 0.0 {
                region.shape_attributions.push(ShapeErrorAttribution {
                    shape_id: id,
                    covered_error,
                    edge_error,
                    interior_error,
                    overlap_error,
                    z_order,
                    contribution_confidence: (covered_error / region.total_error.max(1e-9))
                        .min(1.0),
                });
            }
        }
        region.shape_attributions.sort_by(|a, b| {
            b.covered_error
                .total_cmp(&a.covered_error)
                .then(b.z_order.cmp(&a.z_order))
        });
        region.involved_shapes = region
            .shape_attributions
            .iter()
            .map(|a| a.shape_id.clone())
            .collect();
        region.attribution_confidence = region
            .shape_attributions
            .first()
            .map_or(0.0, |a| a.contribution_confidence);
        region.group_id = structural_group(region, context.structure)
            .or_else(|| compositing_group(region, context.compositing));
        region.cause = classify_cause(region, document)
    }
    Ok(())
}

fn mask_boundary(mask: &[u8], w: u32, h: u32, x: u32, y: u32) -> bool {
    let here = mask[((y * w + x) * 4 + 3) as usize] > 8;
    [
        (x.wrapping_sub(1), y),
        (x + 1, y),
        (x, y.wrapping_sub(1)),
        (x, y + 1),
    ]
    .into_iter()
    .any(|(nx, ny)| nx >= w || ny >= h || (mask[((ny * w + nx) * 4 + 3) as usize] > 8) != here)
}

fn structural_group(region: &ErrorRegion, summary: Option<&StructureSummary>) -> Option<String> {
    summary?.relations.iter().find_map(|relation| {
        let members = relation
            .member_shapes
            .iter()
            .filter(|id| region.involved_shapes.contains(id))
            .count();
        (relation.accepted && members >= 2).then(|| format!("structure:{}", relation.kind))
    })
}

fn compositing_group(region: &ErrorRegion, summary: Option<&CompositingSummary>) -> Option<String> {
    summary?.diagnostics.iter().find_map(|group| {
        let members = group
            .shape_ids
            .iter()
            .filter(|id| region.involved_shapes.contains(id))
            .count();
        (members >= 2 && group.overlap_pixels > 0)
            .then(|| format!("compositing:{}", group.group_id))
    })
}
fn classify_cause(region: &ErrorRegion, document: &VectorDocument) -> ErrorCause {
    let shapes = region
        .involved_shapes
        .iter()
        .filter_map(|id| document.shapes.iter().find(|s| &s.id == id))
        .collect::<Vec<_>>();
    if shapes.is_empty() {
        return ErrorCause::Unknown;
    }
    if region.attribution_confidence < 0.08 {
        return ErrorCause::Unknown;
    }
    if region
        .group_id
        .as_deref()
        .is_some_and(|id| id.starts_with("structure:"))
        && region.edge_error > region.perceptual_error * 0.30
    {
        return ErrorCause::StructuralRelationship;
    }
    if region
        .group_id
        .as_deref()
        .is_some_and(|id| id.starts_with("compositing:"))
        && region.perceptual_error + region.alpha_error > 0.1
        && region
            .shape_attributions
            .iter()
            .any(|a| a.overlap_error > a.covered_error * 0.40)
    {
        return ErrorCause::LayerCompositing;
    }
    let boundary_dominant = region
        .shape_attributions
        .first()
        .is_some_and(|a| a.edge_error > a.interior_error * 0.35);
    if shapes.iter().any(|s| s.stroke.is_some()) && boundary_dominant {
        return ErrorCause::StrokeWidth;
    }
    if shapes.len() > 1 && region.alpha_error > 0.2 {
        if region.edge_error < region.alpha_error * 0.12 {
            return ErrorCause::LayerCompositing;
        }
    }
    let has_primitive = shapes.iter().any(|s| {
        matches!(
            s.geometry,
            Geometry::Circle { .. }
                | Geometry::Ellipse { .. }
                | Geometry::Rect { .. }
                | Geometry::RoundedRect { .. }
        )
    });
    let has_path = shapes
        .iter()
        .any(|s| matches!(s.geometry, Geometry::Path(_)));
    if shapes.iter().any(|shape| match &shape.geometry {
        Geometry::Path(path) => {
            let analysis = topology::analyze(path, shape.fill.rule, 0.08);
            analysis.subpaths.len() > 1
                || analysis
                    .contours
                    .iter()
                    .any(|contour| contour.self_intersecting)
        }
        _ => false,
    }) {
        return ErrorCause::TopologyRisk;
    }
    if has_primitive && boundary_dominant {
        return ErrorCause::PrimitiveMismatch;
    }
    if has_path && region.edge_error > region.perceptual_error * 0.55 {
        return if shapes.iter().any(|s| s.metadata.source.contains("lowres")) {
            ErrorCause::LowResolutionGeometry
        } else {
            ErrorCause::CurveFit
        };
    }
    if has_primitive
        && region.edge_error > region.alpha_error * 0.12
        && region.edge_error > region.perceptual_error * 0.35
    {
        return ErrorCause::PrimitiveMismatch;
    }
    if region.alpha_error > region.perceptual_error * 1.2 && region.alpha_error > region.edge_error
    {
        return ErrorCause::Opacity;
    }
    if region.edge_error > region.perceptual_error * 0.55 {
        if has_primitive {
            ErrorCause::PrimitiveMismatch
        } else {
            ErrorCause::GeometryBoundary
        }
    } else if region.perceptual_error > region.alpha_error * 1.25 {
        ErrorCause::FillColor
    } else {
        ErrorCause::Unknown
    }
}

fn plan_region(
    region: &ErrorRegion,
    document: &VectorDocument,
    cfg: AdaptiveConfig,
    context: AdaptiveContext<'_>,
) -> Vec<(usize, String)> {
    let mut out: Vec<(usize, String)> = Vec::new();
    for id in &region.involved_shapes {
        if let Some(i) = document.shapes.iter().position(|s| &s.id == id) {
            let op = match region.cause {
                ErrorCause::PrimitiveMismatch | ErrorCause::GeometryBoundary
                    if !matches!(document.shapes[i].geometry, Geometry::Path(_)) =>
                {
                    "RefinePrimitive"
                }
                ErrorCause::CurveFit
                    if matches!(document.shapes[i].geometry, Geometry::Path(_)) =>
                {
                    "RefinePath"
                }
                ErrorCause::StructuralRelationship if region.group_id.is_some() => {
                    "RefineStructure"
                }
                ErrorCause::FillColor if !matches!(document.shapes[i].fill.paint, Paint::None) => {
                    "RefinePaint"
                }
                ErrorCause::Opacity if document.shapes[i].fill.opacity < 0.995 => "RefineOpacity",
                ErrorCause::StrokeWidth if document.shapes[i].stroke.is_some() => "RefineStroke",
                ErrorCause::LayerCompositing
                    if context.compositing.is_some()
                        && region
                            .group_id
                            .as_deref()
                            .is_some_and(|g| g.starts_with("compositing:")) =>
                {
                    "RefineCompositing"
                }
                ErrorCause::LowResolutionGeometry
                    if context.low_resolution.is_some_and(|s| s.eligible)
                        && region.contribution >= cfg.expensive_operation_min_contribution =>
                {
                    "RetryLowResLocal"
                }
                _ => continue,
            };
            out.push((i, op.into()))
        }
    }
    out.sort_by_key(|(_, operation)| match operation.as_str() {
        "RefinePrimitive" => 0,
        "RefinePath" => 1,
        "RefineStructure" => 2,
        "RefineStroke" => 3,
        "RefinePaint" | "RefineOpacity" => 4,
        "RefineCompositing" => 5,
        "RetryLowResLocal" => 6,
        _ => 7,
    });
    out.dedup();
    out
}

fn document_variants(
    document: &VectorDocument,
    shape_index: usize,
    op: &str,
    source: &[u8],
    width: u32,
    region: &ErrorRegion,
    cfg: AdaptiveConfig,
    context: AdaptiveContext<'_>,
) -> Vec<VectorDocument> {
    if op == "RefineStructure" {
        return structural_variants(document, region, cfg, context.structure)
            .into_iter()
            .filter(|candidate| topology_safe(document, candidate))
            .collect();
    }
    if op == "RefineCompositing" {
        return compositing_variants(document, region, cfg, context.compositing)
            .into_iter()
            .filter(|candidate| topology_safe(document, candidate))
            .collect();
    }
    let shape_variants = if op == "RefinePath" || op == "RetryLowResLocal" {
        path_variants(
            &document.shapes[shape_index],
            document,
            source,
            width,
            region,
            cfg,
        )
    } else {
        variants(
            &document.shapes[shape_index],
            op,
            source,
            width,
            region,
            cfg,
        )
    };
    shape_variants
        .into_iter()
        .map(|shape| {
            let mut candidate = document.clone();
            candidate.shapes[shape_index] = shape;
            candidate
        })
        .filter(|candidate| topology_safe(document, candidate))
        .collect()
}

fn path_variants(
    shape: &VectorShape,
    document: &VectorDocument,
    source: &[u8],
    raster_width: u32,
    region: &ErrorRegion,
    cfg: AdaptiveConfig,
) -> Vec<VectorShape> {
    let Geometry::Path(path) = &shape.geometry else {
        return vec![];
    };
    if path
        .commands
        .iter()
        .any(|c| matches!(c, PathCommand::Arc { .. }))
    {
        return vec![];
    }
    let indices = path_segments_in_region(path, document, region);
    let Some(&index) = indices.first() else {
        return vec![];
    };
    let d = cfg.primitive_step_px;
    let mut output = Vec::new();
    if let (Some(start), Some(end)) = (
        command_start(path, index),
        command_end(&path.commands[index]),
    ) {
        let points = local_source_edge_points(start, end, source, raster_width, document, region);
        if let Some((commands, _metrics)) = fit_local_points(&points) {
            let mut candidate = shape.clone();
            if let Geometry::Path(candidate_path) = &mut candidate.geometry {
                candidate_path
                    .commands
                    .splice(index..=index, commands.into_iter().skip(1));
            }
            output.push(candidate);
        }
    }
    if let PathCommand::CubicBezier {
        control1,
        control2,
        to,
    } = path.commands[index]
    {
        if let Some(start) = command_start(path, index) {
            let p01 = midpoint(start, control1);
            let p12 = midpoint(control1, control2);
            let p23 = midpoint(control2, to);
            let p012 = midpoint(p01, p12);
            let p123 = midpoint(p12, p23);
            let split = midpoint(p012, p123);
            let mut candidate = shape.clone();
            if let Geometry::Path(candidate_path) = &mut candidate.geometry {
                candidate_path.commands.splice(
                    index..=index,
                    [
                        PathCommand::CubicBezier {
                            control1: p01,
                            control2: p012,
                            to: split,
                        },
                        PathCommand::CubicBezier {
                            control1: p123,
                            control2: p23,
                            to,
                        },
                    ],
                );
            }
            output.push(candidate);

            if let Some(PathCommand::CubicBezier {
                control2: next_control2,
                to: next_to,
                ..
            }) = path.commands.get(index + 1)
            {
                let mut candidate = shape.clone();
                if let Geometry::Path(candidate_path) = &mut candidate.geometry {
                    candidate_path.commands.splice(
                        index..=index + 1,
                        [PathCommand::CubicBezier {
                            control1,
                            control2: *next_control2,
                            to: *next_to,
                        }],
                    );
                }
                output.push(candidate);
            }

            let mut line_candidate = shape.clone();
            if let Geometry::Path(candidate_path) = &mut line_candidate.geometry {
                candidate_path.commands[index] = PathCommand::LineTo(to);
            }
            output.push(line_candidate);
        }
        for (dx, dy) in [(d, 0.0), (-d, 0.0)] {
            let mut candidate = shape.clone();
            if let Geometry::Path(candidate_path) = &mut candidate.geometry {
                candidate_path.commands[index] = PathCommand::CubicBezier {
                    control1: Point {
                        x: control1.x + dx,
                        y: control1.y + dy,
                    },
                    control2: Point {
                        x: control2.x + dx,
                        y: control2.y + dy,
                    },
                    to,
                };
            }
            output.push(candidate);
        }
    } else if let PathCommand::LineTo(to) = path.commands[index] {
        if let Some(start) = command_start(path, index) {
            let delta = Point {
                x: to.x - start.x,
                y: to.y - start.y,
            };
            let normal_length = (delta.x * delta.x + delta.y * delta.y).sqrt().max(1e-9);
            let normal = Point {
                x: -delta.y / normal_length * d,
                y: delta.x / normal_length * d,
            };
            for sign in [-1.0, 1.0] {
                let mut candidate = shape.clone();
                if let Geometry::Path(candidate_path) = &mut candidate.geometry {
                    candidate_path.commands[index] = PathCommand::CubicBezier {
                        control1: Point {
                            x: start.x + delta.x / 3.0 + normal.x * sign,
                            y: start.y + delta.y / 3.0 + normal.y * sign,
                        },
                        control2: Point {
                            x: start.x + delta.x * 2.0 / 3.0 + normal.x * sign,
                            y: start.y + delta.y * 2.0 / 3.0 + normal.y * sign,
                        },
                        to,
                    };
                }
                output.push(candidate);
            }
        }
    }
    output.truncate(cfg.max_path_candidates_per_region);
    output
}

fn path_segments_in_region(
    path: &PathGeometry,
    document: &VectorDocument,
    region: &ErrorRegion,
) -> Vec<usize> {
    let rx =
        document.view_box.x + region.x as f64 / document.width.max(1.0) * document.view_box.width;
    let ry =
        document.view_box.y + region.y as f64 / document.height.max(1.0) * document.view_box.height;
    let rw = region.width as f64 / document.width.max(1.0) * document.view_box.width;
    let rh = region.height as f64 / document.height.max(1.0) * document.view_box.height;
    let mut out = Vec::new();
    for (index, command) in path.commands.iter().enumerate() {
        let Some(start) = command_start(path, index) else {
            continue;
        };
        let mut points = vec![start];
        match command {
            PathCommand::LineTo(to) => points.push(*to),
            PathCommand::CubicBezier {
                control1,
                control2,
                to,
            } => points.extend([*control1, *control2, *to]),
            PathCommand::QuadraticBezier { control, to } => points.extend([*control, *to]),
            _ => continue,
        }
        let minx = points.iter().map(|p| p.x).fold(f64::INFINITY, f64::min);
        let maxx = points.iter().map(|p| p.x).fold(f64::NEG_INFINITY, f64::max);
        let miny = points.iter().map(|p| p.y).fold(f64::INFINITY, f64::min);
        let maxy = points.iter().map(|p| p.y).fold(f64::NEG_INFINITY, f64::max);
        if maxx + 1.0 >= rx && minx - 1.0 <= rx + rw && maxy + 1.0 >= ry && miny - 1.0 <= ry + rh {
            out.push(index);
        }
    }
    out
}

fn command_start(path: &PathGeometry, index: usize) -> Option<Point> {
    let mut current = None;
    for command in path.commands.iter().take(index) {
        match command {
            PathCommand::MoveTo(p) | PathCommand::LineTo(p) => current = Some(*p),
            PathCommand::CubicBezier { to, .. }
            | PathCommand::QuadraticBezier { to, .. }
            | PathCommand::Arc { to, .. } => current = Some(*to),
            PathCommand::ClosePath => {}
        }
    }
    current
}

fn command_end(command: &PathCommand) -> Option<Point> {
    match command {
        PathCommand::MoveTo(p) | PathCommand::LineTo(p) => Some(*p),
        PathCommand::CubicBezier { to, .. }
        | PathCommand::QuadraticBezier { to, .. }
        | PathCommand::Arc { to, .. } => Some(*to),
        PathCommand::ClosePath => None,
    }
}

fn local_source_edge_points(
    start: Point,
    end: Point,
    source: &[u8],
    raster_width: u32,
    document: &VectorDocument,
    region: &ErrorRegion,
) -> Vec<Point> {
    let raster_height = (source.len() / 4 / raster_width.max(1) as usize) as u32;
    let dx = end.x - start.x;
    let dy = end.y - start.y;
    let denom = (dx * dx + dy * dy).max(1e-9);
    let mut candidates = Vec::new();
    for y in region.y..region.y + region.height {
        for x in region.x..region.x + region.width {
            if sobel_at(
                source,
                raster_width as usize,
                raster_height as usize,
                x as usize,
                y as usize,
            ) < 0.08
            {
                continue;
            }
            let p = Point {
                x: document.view_box.x
                    + (x as f64 + 0.5) / raster_width as f64 * document.view_box.width,
                y: document.view_box.y
                    + (y as f64 + 0.5) / raster_height as f64 * document.view_box.height,
            };
            let t = ((p.x - start.x) * dx + (p.y - start.y) * dy) / denom;
            if (0.03..0.97).contains(&t) {
                candidates.push((t, p));
            }
        }
    }
    candidates.sort_by(|a, b| a.0.total_cmp(&b.0));
    let stride = (candidates.len() / 20).max(1);
    let mut points = vec![start];
    points.extend(
        candidates
            .into_iter()
            .step_by(stride)
            .take(20)
            .map(|(_, p)| p),
    );
    points.push(end);
    points
}

fn midpoint(a: Point, b: Point) -> Point {
    Point {
        x: (a.x + b.x) * 0.5,
        y: (a.y + b.y) * 0.5,
    }
}

fn structural_variants(
    document: &VectorDocument,
    region: &ErrorRegion,
    cfg: AdaptiveConfig,
    summary: Option<&StructureSummary>,
) -> Vec<VectorDocument> {
    let Some(relation) = summary.and_then(|s| {
        s.relations.iter().find(|r| {
            r.accepted
                && r.member_shapes
                    .iter()
                    .filter(|id| region.involved_shapes.contains(id))
                    .count()
                    >= 2
        })
    }) else {
        return vec![];
    };
    let members = relation
        .member_shapes
        .iter()
        .filter_map(|id| document.shapes.iter().position(|s| &s.id == id))
        .collect::<Vec<_>>();
    let mut out = Vec::new();
    if relation.kind.to_ascii_lowercase().contains("radius") {
        let current = relation.canonical_value.unwrap_or_else(|| {
            members
                .iter()
                .filter_map(|&i| match document.shapes[i].geometry {
                    Geometry::Circle { radius, .. } => Some(radius),
                    _ => None,
                })
                .sum::<f64>()
                / members.len().max(1) as f64
        });
        for delta in [-cfg.primitive_step_px, cfg.primitive_step_px] {
            let mut candidate = document.clone();
            for &i in &members {
                if let Geometry::Circle { radius, .. } = &mut candidate.shapes[i].geometry {
                    *radius = (current + delta).max(0.1);
                }
            }
            out.push(candidate);
        }
    }
    out.truncate(cfg.max_structural_candidates_per_group);
    out
}

fn compositing_variants(
    document: &VectorDocument,
    region: &ErrorRegion,
    cfg: AdaptiveConfig,
    summary: Option<&CompositingSummary>,
) -> Vec<VectorDocument> {
    let Some(group) = summary.and_then(|s| {
        s.diagnostics.iter().find(|g| {
            g.shape_ids
                .iter()
                .filter(|id| region.involved_shapes.contains(id))
                .count()
                >= 2
        })
    }) else {
        return vec![];
    };
    let mut out = Vec::new();
    for id in &group.shape_ids {
        let Some(index) = document.shapes.iter().position(|s| &s.id == id) else {
            continue;
        };
        for delta in [-0.01, 0.01] {
            let mut candidate = document.clone();
            candidate.shapes[index].fill.opacity =
                (candidate.shapes[index].fill.opacity + delta).clamp(0.01, 1.0);
            out.push(candidate);
        }
    }
    if group.shape_ids.len() == 2 {
        let a = document
            .shapes
            .iter()
            .position(|s| s.id == group.shape_ids[0]);
        let b = document
            .shapes
            .iter()
            .position(|s| s.id == group.shape_ids[1]);
        if let (Some(a), Some(b)) = (a, b) {
            let mut candidate = document.clone();
            let za = candidate.shapes[a].z_index;
            candidate.shapes[a].z_index = candidate.shapes[b].z_index;
            candidate.shapes[b].z_index = za;
            out.push(candidate);
        }
    }
    out.truncate(cfg.max_compositing_retries * 2 + 1);
    out
}

fn variants(
    shape: &VectorShape,
    op: &str,
    source: &[u8],
    w: u32,
    region: &ErrorRegion,
    cfg: AdaptiveConfig,
) -> Vec<VectorShape> {
    let mut out = Vec::new();
    let mut push = |geometry: Geometry| {
        let mut s = shape.clone();
        s.geometry = geometry;
        out.push(s)
    };
    let d = cfg.primitive_step_px;
    if op == "RefinePrimitive" {
        match shape.geometry {
            Geometry::Circle { cx, cy, radius } => {
                for v in [-d, d] {
                    push(Geometry::Circle {
                        cx: cx + v,
                        cy,
                        radius,
                    });
                    push(Geometry::Circle {
                        cx,
                        cy: cy + v,
                        radius,
                    });
                    push(Geometry::Circle {
                        cx,
                        cy,
                        radius: (radius + v).max(0.1),
                    })
                }
            }
            Geometry::Ellipse { cx, cy, rx, ry } => {
                for v in [-d, d] {
                    push(Geometry::Ellipse {
                        cx: cx + v,
                        cy,
                        rx,
                        ry,
                    });
                    push(Geometry::Ellipse {
                        cx,
                        cy: cy + v,
                        rx,
                        ry,
                    });
                    push(Geometry::Ellipse {
                        cx,
                        cy,
                        rx: (rx + v).max(0.1),
                        ry,
                    });
                    push(Geometry::Ellipse {
                        cx,
                        cy,
                        rx,
                        ry: (ry + v).max(0.1),
                    })
                }
            }
            Geometry::Rect {
                x,
                y,
                width,
                height,
            } => {
                for v in [-d, d] {
                    push(Geometry::Rect {
                        x: x + v,
                        y,
                        width,
                        height,
                    });
                    push(Geometry::Rect {
                        x,
                        y: y + v,
                        width,
                        height,
                    });
                    push(Geometry::Rect {
                        x,
                        y,
                        width: (width + v).max(0.1),
                        height,
                    });
                    push(Geometry::Rect {
                        x,
                        y,
                        width,
                        height: (height + v).max(0.1),
                    })
                }
            }
            Geometry::RoundedRect {
                x,
                y,
                width,
                height,
                rx,
                ry,
            } => {
                for v in [-d, d] {
                    push(Geometry::RoundedRect {
                        x,
                        y,
                        width,
                        height,
                        rx: (rx + v).max(0.0),
                        ry: (ry + v).max(0.0),
                    });
                    push(Geometry::RoundedRect {
                        x: x + v,
                        y,
                        width,
                        height,
                        rx,
                        ry,
                    });
                    push(Geometry::RoundedRect {
                        x,
                        y: y + v,
                        width,
                        height,
                        rx,
                        ry,
                    })
                }
            }
            _ => {}
        }
    } else if op == "RefineOpacity" {
        for v in [-0.03, 0.03] {
            let mut s = shape.clone();
            s.fill.opacity = (s.fill.opacity + v).clamp(0.0, 1.0);
            out.push(s)
        }
    } else if op == "RefineStroke" {
        for v in [-d, d] {
            let mut s = shape.clone();
            if let Some(stroke) = &mut s.stroke {
                stroke.width = (stroke.width + v).max(0.1);
                out.push(s)
            }
        }
    } else if op == "RefinePaint" {
        let mut sums = [0u64; 3];
        let mut n = 0u64;
        for y in region.y..(region.y + region.height) {
            for x in region.x..(region.x + region.width) {
                let i = ((y * w + x) * 4) as usize;
                if source[i + 3] > 32 {
                    for c in 0..3 {
                        sums[c] += source[i + c] as u64
                    }
                    n += 1
                }
            }
        }
        if n > 0 {
            let mut s = shape.clone();
            s.fill.paint = Paint::Color(format!(
                "#{:02x}{:02x}{:02x}",
                sums[0] / n,
                sums[1] / n,
                sums[2] / n
            ));
            out.push(s)
        }
    }
    out
}
fn region_error(field: &[ErrorSample], w: u32, r: &ErrorRegion) -> f64 {
    let mut sum = 0.0;
    for y in r.y..r.y + r.height {
        for x in r.x..r.x + r.width {
            sum += field[(y * w + x) as usize].combined
        }
    }
    sum
}
fn topology_safe(original: &VectorDocument, candidate: &VectorDocument) -> bool {
    if original.shapes.len() != candidate.shapes.len() {
        return false;
    }
    original
        .shapes
        .iter()
        .zip(&candidate.shapes)
        .all(|(a, b)| match (&a.geometry, &b.geometry) {
            (Geometry::Path(pa), Geometry::Path(pb)) => {
                let ta = topology::analyze(pa, a.fill.rule, 0.08);
                let tb = topology::analyze(pb, b.fill.rule, 0.08);
                topology::equivalent(&ta, &tb)
                    && ta
                        .minimum_contour_gap
                        .zip(tb.minimum_contour_gap)
                        .is_none_or(|(ga, gb)| gb + 1e-6 >= ga.min(0.5))
            }
            (ga, gb) => std::mem::discriminant(ga) == std::mem::discriminant(gb),
        })
}
fn attempt_key(
    source: &[u8],
    document: &VectorDocument,
    region: &ErrorRegion,
    shape: &str,
    op: &str,
) -> String {
    let mut h = Sha256::new();
    h.update(source);
    h.update(document.to_svg(SvgSerializationOptions::default()));
    h.update(format!(
        "{}:{}:{}:{}:{}",
        region.x, region.y, region.width, shape, op
    ));
    h.finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
fn failed_before(key: &str) -> bool {
    FAILED_ATTEMPTS
        .get_or_init(|| Mutex::new(VecDeque::new()))
        .lock()
        .is_ok_and(|v| v.iter().any(|x| x == key))
}
fn remember_failure(key: String) {
    if let Ok(mut v) = FAILED_ATTEMPTS
        .get_or_init(|| Mutex::new(VecDeque::new()))
        .lock()
    {
        v.push_front(key);
        while v.len() > CACHE_LIMIT {
            v.pop_back();
        }
    }
}
fn elapsed_ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::svg::scene::VectorDocument;
    const SOURCE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><circle cx="32" cy="32" r="18" fill="#3366cc"/></svg>"##;
    #[test]
    fn error_regions_cluster_and_rank() {
        let source = render_svg(SOURCE, 64, 64).unwrap().pixels;
        let rendered = vec![0; source.len()];
        let field = error_field(&source, &rendered, 64, 64);
        let regions = cluster_regions(&field, 64, 64, AdaptiveConfig::for_preset(&Preset::Logo));
        assert!(!regions.is_empty());
        assert_eq!(regions[0].id, 1)
    }
    #[test]
    fn unknown_is_safe_without_shape_ownership() {
        let mut r = ErrorRegion {
            id: 1,
            x: 0,
            y: 0,
            width: 2,
            height: 2,
            pixel_count: 4,
            total_error: 1.0,
            average_error: 0.25,
            peak_error: 0.5,
            perceptual_error: 1.0,
            alpha_error: 0.0,
            edge_error: 0.0,
            importance: 1.0,
            contribution: 1.0,
            involved_shapes: vec![],
            shape_attributions: vec![],
            group_id: None,
            attribution_confidence: 0.0,
            cause: ErrorCause::Unknown,
        };
        let d = VectorDocument::from_svg(SOURCE).unwrap();
        let field = vec![
            ErrorSample {
                perceptual: 0.0,
                alpha: 0.0,
                edge: 0.0,
                combined: 0.0
            };
            64 * 64
        ];
        attribute_regions(
            std::slice::from_mut(&mut r),
            &field,
            &d,
            64,
            64,
            AdaptiveConfig::for_preset(&Preset::Logo),
            AdaptiveContext::default(),
        )
        .unwrap();
        assert_eq!(r.cause, ErrorCause::Unknown)
    }
    #[test]
    fn budget_is_strict_and_refinement_is_transactional() {
        let source = render_svg(SOURCE, 64, 64).unwrap().pixels;
        let mut d = VectorDocument::from_svg(SOURCE).unwrap();
        if let Geometry::Circle { cx, .. } = &mut d.shapes[0].geometry {
            *cx += 0.25
        }
        let summary = refine_max_precision(&mut d, &source, 64, 64, &Preset::Logo).unwrap();
        assert!(summary.candidates_rendered <= 24);
        assert!(summary.raster_pixels_rendered <= 24_000_000);
        assert!(summary.final_fidelity >= summary.initial_fidelity)
    }
    #[test]
    fn deterministic_high_fidelity_early_exit() {
        let source = render_svg(SOURCE, 64, 64).unwrap().pixels;
        let mut a = VectorDocument::from_svg(SOURCE).unwrap();
        let mut b = a.clone();
        let x = refine_max_precision(&mut a, &source, 64, 64, &Preset::Logo).unwrap();
        let y = refine_max_precision(&mut b, &source, 64, 64, &Preset::Logo).unwrap();
        assert_eq!(
            a.to_svg(SvgSerializationOptions::default()),
            b.to_svg(SvgSerializationOptions::default())
        );
        assert_eq!(x.accepted_changes, y.accepted_changes)
    }

    fn region(perceptual: f64, alpha: f64, edge: f64, ids: Vec<String>) -> ErrorRegion {
        ErrorRegion {
            id: 1,
            x: 10,
            y: 10,
            width: 20,
            height: 20,
            pixel_count: 80,
            total_error: perceptual + alpha + edge,
            average_error: 0.1,
            peak_error: 0.5,
            perceptual_error: perceptual,
            alpha_error: alpha,
            edge_error: edge,
            importance: 2.0,
            contribution: 1.0,
            involved_shapes: ids,
            shape_attributions: vec![],
            group_id: None,
            attribution_confidence: 1.0,
            cause: ErrorCause::Unknown,
        }
    }

    #[test]
    fn classifies_primitive_geometry_without_guessing_paint() {
        let d = VectorDocument::from_svg(SOURCE).unwrap();
        assert_eq!(
            classify_cause(&region(0.2, 0.2, 1.0, vec![d.shapes[0].id.clone()]), &d),
            ErrorCause::PrimitiveMismatch
        );
    }

    #[test]
    fn classifies_uniform_paint_and_opacity_signatures() {
        let mut d = VectorDocument::from_svg(SOURCE).unwrap();
        let id = d.shapes[0].id.clone();
        assert_eq!(
            classify_cause(&region(2.0, 0.1, 0.1, vec![id.clone()]), &d),
            ErrorCause::FillColor
        );
        d.shapes[0].fill.opacity = 0.7;
        assert_eq!(
            classify_cause(&region(0.2, 2.0, 0.05, vec![id]), &d),
            ErrorCause::Opacity
        );
    }

    #[test]
    fn planner_only_emits_eligible_explainable_operations() {
        let d = VectorDocument::from_svg(SOURCE).unwrap();
        let id = d.shapes[0].id.clone();
        let mut r = region(0.2, 0.2, 1.0, vec![id]);
        r.cause = ErrorCause::PrimitiveMismatch;
        let cfg = AdaptiveConfig::for_preset(&Preset::Logo);
        assert_eq!(
            plan_region(&r, &d, cfg, AdaptiveContext::default())[0].1,
            "RefinePrimitive"
        );
        r.cause = ErrorCause::Unknown;
        assert!(plan_region(&r, &d, cfg, AdaptiveContext::default()).is_empty());
    }

    #[test]
    fn failed_attempt_cache_avoids_identical_retry() {
        let key = "adaptive-cache-test-key".to_string();
        remember_failure(key.clone());
        assert!(failed_before(&key));
    }

    #[test]
    fn topology_gate_rejects_shape_changes() {
        let d = VectorDocument::from_svg(SOURCE).unwrap();
        let mut changed = d.clone();
        changed.shapes.clear();
        assert!(!topology_safe(&d, &changed));
    }

    #[test]
    fn primitive_candidate_search_is_bounded() {
        let d = VectorDocument::from_svg(SOURCE).unwrap();
        let r = region(1.0, 0.2, 1.0, vec![d.shapes[0].id.clone()]);
        let variants = variants(
            &d.shapes[0],
            "RefinePrimitive",
            &render_svg(SOURCE, 64, 64).unwrap().pixels,
            64,
            &r,
            AdaptiveConfig::for_preset(&Preset::Logo),
        );
        assert_eq!(variants.len(), 6);
    }

    #[test]
    fn paint_and_opacity_candidates_do_not_change_geometry() {
        let d = VectorDocument::from_svg(SOURCE).unwrap();
        let r = region(1.0, 0.2, 0.0, vec![d.shapes[0].id.clone()]);
        let src = render_svg(SOURCE, 64, 64).unwrap().pixels;
        for op in ["RefinePaint", "RefineOpacity"] {
            for v in variants(
                &d.shapes[0],
                op,
                &src,
                64,
                &r,
                AdaptiveConfig::for_preset(&Preset::Logo),
            ) {
                assert_eq!(v.geometry, d.shapes[0].geometry)
            }
        }
    }

    #[test]
    fn max_precision_stops_at_round_and_candidate_caps() {
        let source = render_svg(SOURCE, 64, 64).unwrap().pixels;
        let mut d = VectorDocument::from_svg(SOURCE).unwrap();
        if let Geometry::Circle { radius, .. } = &mut d.shapes[0].geometry {
            *radius += 2.0
        }
        let s = refine_max_precision(&mut d, &source, 64, 64, &Preset::Logo).unwrap();
        assert!(s.rounds <= 2);
        assert!(s.candidates_rendered <= 28);
    }

    #[test]
    fn local_coverage_ownership_identifies_rendered_shape() {
        let source = render_svg(SOURCE, 64, 64).unwrap().pixels;
        let mut d = VectorDocument::from_svg(SOURCE).unwrap();
        if let Geometry::Circle { cx, .. } = &mut d.shapes[0].geometry {
            *cx += 1.0;
        }
        let regions = analyze_error_regions(
            &d,
            &source,
            64,
            64,
            &Preset::Logo,
            AdaptiveContext::default(),
        )
        .unwrap();
        assert!(regions.iter().any(|r| r
            .shape_attributions
            .iter()
            .any(|a| a.shape_id == d.shapes[0].id && a.covered_error > 0.0)));
    }

    #[test]
    fn path_region_maps_to_specific_segment() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><path d="M4 32 C14 4 26 4 32 32 C40 60 52 60 60 32" fill="none" stroke="#000"/></svg>"##;
        let d = VectorDocument::from_svg(svg).unwrap();
        let Geometry::Path(path) = &d.shapes[0].geometry else {
            panic!()
        };
        let mut r = region(1.0, 0.0, 1.0, vec![d.shapes[0].id.clone()]);
        r.x = 2;
        r.y = 2;
        r.width = 27;
        r.height = 60;
        let ids = path_segments_in_region(path, &d, &r);
        assert!(ids.contains(&1));
        assert!(!ids.contains(&2));
    }

    #[test]
    fn localized_cubic_candidates_keep_fixed_endpoints() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><path d="M8 48 C18 8 46 8 56 48" fill="none" stroke="#000"/></svg>"##;
        let d = VectorDocument::from_svg(svg).unwrap();
        let source = render_svg(svg, 64, 64).unwrap().pixels;
        let r = region(1.0, 0.0, 2.0, vec![d.shapes[0].id.clone()]);
        let candidates = path_variants(
            &d.shapes[0],
            &d,
            &source,
            64,
            &r,
            AdaptiveConfig::for_preset(&Preset::Logo),
        );
        assert!(!candidates.is_empty());
        for candidate in candidates {
            let Geometry::Path(path) = candidate.geometry else {
                panic!()
            };
            assert_eq!(
                command_end(path.commands.last().unwrap()),
                Some(Point { x: 56.0, y: 48.0 })
            );
        }
    }

    #[test]
    fn split_candidate_preserves_path_topology() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><path d="M8 48 C18 8 46 8 56 48 Z" fill="#369"/></svg>"##;
        let d = VectorDocument::from_svg(svg).unwrap();
        let source = render_svg(svg, 64, 64).unwrap().pixels;
        let r = region(1.0, 0.0, 2.0, vec![d.shapes[0].id.clone()]);
        let candidates = path_variants(
            &d.shapes[0],
            &d,
            &source,
            64,
            &r,
            AdaptiveConfig::for_preset(&Preset::Logo),
        );
        assert!(candidates.into_iter().any(|shape| {
            let mut candidate = d.clone();
            candidate.shapes[0] = shape;
            candidate.shapes[0].geometry.node_count() > d.shapes[0].geometry.node_count()
                && topology_safe(&d, &candidate)
        }));
    }

    #[test]
    fn adjacent_cubics_offer_a_bounded_merge_candidate() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><path d="M4 32 C12 8 24 8 32 32 C40 56 52 56 60 32" fill="none" stroke="#000"/></svg>"##;
        let d = VectorDocument::from_svg(svg).unwrap();
        let source = render_svg(svg, 64, 64).unwrap().pixels;
        let mut r = region(1.0, 0.0, 2.0, vec![d.shapes[0].id.clone()]);
        r.x = 0;
        r.y = 0;
        r.width = 31;
        r.height = 64;
        let before = d.shapes[0].geometry.node_count();
        let candidates = path_variants(
            &d.shapes[0],
            &d,
            &source,
            64,
            &r,
            AdaptiveConfig::for_preset(&Preset::Logo),
        );
        assert!(candidates
            .iter()
            .any(|candidate| candidate.geometry.node_count() < before));
        assert!(candidates.len() <= 6);
    }

    #[test]
    fn topology_gate_rejects_new_self_intersection() {
        let a = VectorDocument::from_svg(r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><path d="M8 8 L56 8 L56 56 L8 56 Z" fill="#369"/></svg>"##).unwrap();
        let b = VectorDocument::from_svg(r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><path d="M8 8 L56 56 L56 8 L8 56 Z" fill="#369"/></svg>"##).unwrap();
        assert!(!topology_safe(&a, &b));
    }

    #[test]
    fn established_shared_radius_generates_joint_candidates() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><circle cx="24" cy="32" r="12"/><circle cx="40" cy="32" r="12"/></svg>"##;
        let d = VectorDocument::from_svg(svg).unwrap();
        let ids = d.shapes.iter().map(|s| s.id.clone()).collect::<Vec<_>>();
        let summary = StructureSummary {
            relations: vec![crate::structure::StructuralRelation {
                kind: "shared-radius".into(),
                member_shapes: ids.clone(),
                confidence: 0.99,
                geometric_error: 0.1,
                raster_delta: 0.0,
                complexity_delta: 0.0,
                accepted: true,
                axis: None,
                canonical_value: Some(12.0),
                before_values: vec![12.0, 12.0],
                reason: "test".into(),
            }],
            ..Default::default()
        };
        let mut r = region(1.0, 0.0, 2.0, ids);
        r.group_id = Some("structure:shared-radius".into());
        let candidates = structural_variants(
            &d,
            &r,
            AdaptiveConfig::for_preset(&Preset::Logo),
            Some(&summary),
        );
        assert_eq!(candidates.len(), 2);
        assert!(candidates.iter().all(|candidate| {
            match (&candidate.shapes[0].geometry, &candidate.shapes[1].geometry) {
                (Geometry::Circle { radius: a, .. }, Geometry::Circle { radius: b, .. }) => a == b,
                _ => false,
            }
        }));
    }

    #[test]
    fn planner_routes_path_before_expensive_adapters() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><path d="M8 48 C18 8 46 8 56 48" fill="#369"/></svg>"##;
        let d = VectorDocument::from_svg(svg).unwrap();
        let mut r = region(1.0, 0.0, 2.0, vec![d.shapes[0].id.clone()]);
        r.cause = ErrorCause::CurveFit;
        assert_eq!(
            plan_region(
                &r,
                &d,
                AdaptiveConfig::for_preset(&Preset::Logo),
                AdaptiveContext::default(),
            )[0]
            .1,
            "RefinePath"
        );
    }

    #[test]
    fn path_candidate_order_is_deterministic() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><path d="M8 48 C18 8 46 8 56 48" fill="none" stroke="#000"/></svg>"##;
        let d = VectorDocument::from_svg(svg).unwrap();
        let source = render_svg(svg, 64, 64).unwrap().pixels;
        let r = region(1.0, 0.0, 2.0, vec![d.shapes[0].id.clone()]);
        let config = AdaptiveConfig::for_preset(&Preset::Logo);
        let a = path_variants(&d.shapes[0], &d, &source, 64, &r, config);
        let b = path_variants(&d.shapes[0], &d, &source, 64, &r, config);
        assert_eq!(a, b);
    }
}
