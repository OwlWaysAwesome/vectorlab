use crate::timing::Instant;
mod alpha;
pub mod compositing;
pub mod gradient;
mod stroke;

use std::{
    collections::VecDeque,
    sync::{Mutex, OnceLock},
    time::Duration,
};

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::{
    semantic::{shape_bounds, Bounds},
    svg::scene::{FillRule, Paint, SvgSerializationOptions, VectorDocument, VectorShape},
    validation::{compare_rgba, render_svg, FidelityWeights, RgbaRaster},
    vectorization::ProcessingMode,
};

use alpha::{
    analyze_region, estimate_background, AlphaClass, AlphaConfig, AlphaEvidence,
    BackgroundEvidence, PixelRegion,
};
use stroke::{
    complexity_gain, infer_candidate, CorrespondenceSample, StrokeCandidate, StrokeConfig,
    WidthStatistics,
};

const CACHE_LIMIT: usize = 64;
static CACHE: OnceLock<Mutex<VecDeque<(String, CachedEvidence)>>> = OnceLock::new();

#[derive(Clone, Copy, Debug)]
pub struct AppearanceConfig {
    alpha: AlphaConfig,
    stroke: StrokeConfig,
    maximum_local_fidelity_loss: f64,
    maximum_global_fidelity_loss: f64,
    safety_margin_px: f64,
}

impl AppearanceConfig {
    pub fn for_mode(mode: &ProcessingMode) -> Self {
        match mode {
            ProcessingMode::Fast => Self {
                alpha: AlphaConfig {
                    minimum_opacity: 0.10,
                    maximum_uniform_opacity: 0.94,
                    maximum_uniform_mad: 0.015,
                    minimum_interior_samples: 16,
                    minimum_confidence: 0.94,
                },
                stroke: StrokeConfig {
                    fit_tolerance_px: 0.30,
                    maximum_width_variation: 0.035,
                    maximum_center_offset_px: 0.18,
                    minimum_confidence: 0.94,
                    minimum_complexity_gain: 0.45,
                    maximum_thin_bar_width_px: 6.0,
                    minimum_thin_bar_aspect: 8.0,
                    samples: 32,
                    obvious_primitives_only: true,
                },
                maximum_local_fidelity_loss: 0.04,
                maximum_global_fidelity_loss: 0.02,
                safety_margin_px: 2.0,
            },
            ProcessingMode::Balanced => Self {
                alpha: AlphaConfig {
                    minimum_opacity: 0.06,
                    maximum_uniform_opacity: 0.97,
                    maximum_uniform_mad: 0.025,
                    minimum_interior_samples: 12,
                    minimum_confidence: 0.88,
                },
                stroke: StrokeConfig {
                    fit_tolerance_px: 0.80,
                    maximum_width_variation: 0.07,
                    maximum_center_offset_px: 0.35,
                    minimum_confidence: 0.82,
                    minimum_complexity_gain: 0.30,
                    maximum_thin_bar_width_px: 8.0,
                    minimum_thin_bar_aspect: 6.0,
                    samples: 64,
                    obvious_primitives_only: false,
                },
                maximum_local_fidelity_loss: 0.14,
                maximum_global_fidelity_loss: 0.06,
                safety_margin_px: 2.5,
            },
            ProcessingMode::MaxPrecision => Self {
                alpha: AlphaConfig {
                    minimum_opacity: 0.08,
                    maximum_uniform_opacity: 0.965,
                    maximum_uniform_mad: 0.015,
                    minimum_interior_samples: 20,
                    minimum_confidence: 0.93,
                },
                stroke: StrokeConfig {
                    fit_tolerance_px: 0.38,
                    maximum_width_variation: 0.045,
                    maximum_center_offset_px: 0.22,
                    minimum_confidence: 0.93,
                    minimum_complexity_gain: 0.30,
                    maximum_thin_bar_width_px: 7.0,
                    minimum_thin_bar_aspect: 6.5,
                    samples: 96,
                    obvious_primitives_only: false,
                },
                maximum_local_fidelity_loss: 0.06,
                maximum_global_fidelity_loss: 0.025,
                safety_margin_px: 3.0,
            },
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaintDiagnostic {
    pub shape_id: String,
    pub original_geometry: String,
    pub final_geometry: String,
    pub alpha_class: String,
    pub interior_alpha: f64,
    pub interior_alpha_mad: f64,
    pub boundary_alpha: f64,
    pub alpha_confidence: f64,
    pub interior_samples: usize,
    pub boundary_samples: usize,
    pub inferred_color: String,
    pub inferred_opacity: Option<f64>,
    pub matte_color: Option<String>,
    pub matte_confidence: f64,
    pub stroke_kind: Option<String>,
    pub stroke_width_px: Option<f64>,
    pub width_statistics: Option<WidthStatistics>,
    pub stroke_confidence: Option<f64>,
    pub stroke_fit_error_px: Option<f64>,
    pub line_cap: Option<String>,
    pub line_join: Option<String>,
    pub complexity_reduction: Option<f64>,
    pub local_fidelity_delta: Option<f64>,
    pub global_fidelity_delta: Option<f64>,
    pub alpha_decision: String,
    pub stroke_decision: String,
    pub correspondences: Vec<CorrespondenceSample>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppearanceSummary {
    pub alpha_analysis_time_ms: f64,
    pub stroke_geometry_analysis_time_ms: f64,
    pub centerline_fitting_time_ms: f64,
    pub raster_validation_time_ms: f64,
    pub cache_hits: usize,
    pub shapes_evaluated: usize,
    pub opacity_fills_reconstructed: usize,
    pub strokes_reconstructed: usize,
    pub before_fill_count: usize,
    pub after_fill_count: usize,
    pub before_stroke_count: usize,
    pub after_stroke_count: usize,
    pub before_color_count: usize,
    pub after_color_count: usize,
    pub has_opacity: bool,
    pub background: BackgroundEvidence,
    pub diagnostics: Vec<PaintDiagnostic>,
}

#[derive(Clone, Debug)]
struct CachedEvidence {
    alpha: AlphaEvidence,
    stroke: Option<StrokeCandidate>,
    alpha_time: Duration,
    stroke_time: Duration,
}

pub fn reconstruct_appearance(
    document: &mut VectorDocument,
    source: &[u8],
    width: u32,
    height: u32,
    config: AppearanceConfig,
) -> Result<AppearanceSummary, String> {
    let before = document.statistics();
    let weights = FidelityWeights::default();
    let source_id = digest(source);
    let scene_units_per_px = ((document.view_box.width / width as f64)
        + (document.view_box.height / height as f64))
        * 0.5;
    let background = estimate_background(source, width, height);
    let mut alpha_time = Duration::ZERO;
    let mut stroke_time = Duration::ZERO;
    let centerline_time = Duration::ZERO;
    let mut raster_time = Duration::ZERO;
    let mut current_render: Option<RgbaRaster> = None;
    let mut current_global = None;
    let mut cache_hits = 0;
    let mut opacity_reconstructed = 0;
    let mut strokes_reconstructed = 0;
    let mut diagnostics = Vec::new();

    for shape_index in 0..document.shapes.len() {
        let original = document.shapes[shape_index].clone();
        let Some(bounds) = shape_bounds(&original) else {
            continue;
        };
        let Some(region) = pixel_region(document, bounds, width, height) else {
            continue;
        };
        let overlapping = document.shapes.iter().enumerate().any(|(index, other)| {
            index != shape_index
                && shape_bounds(other)
                    .is_some_and(|other_bounds| significant_overlap(bounds, other_bounds))
        });
        let cache_key = digest(
            format!(
                "{source_id}|{:?}|{:?}|{:?}|{:?}|{overlapping}",
                original.geometry, original.fill, original.stroke, config
            )
            .as_bytes(),
        );
        let (mut evidence, hit) = cached_evidence(&cache_key, || {
            let alpha_started = Instant::now();
            let alpha = analyze_region(source, width, height, region, overlapping, config.alpha);
            let alpha_time = alpha_started.elapsed();
            let stroke_started = Instant::now();
            let stroke = infer_candidate(&original, scene_units_per_px, config.stroke);
            let stroke_time = stroke_started.elapsed();
            CachedEvidence {
                alpha,
                stroke,
                alpha_time,
                stroke_time,
            }
        });
        if !hit {
            alpha_time += evidence.alpha_time;
            stroke_time += evidence.stroke_time;
        }
        cache_hits += usize::from(hit);

        let mut alpha_decision = match evidence.alpha.class {
            AlphaClass::UniformOpacity => "Uniform interior alpha candidate".to_owned(),
            AlphaClass::EdgeCoverage => {
                "Boundary partial alpha classified as anti-alias coverage".to_owned()
            }
            AlphaClass::CompositeAmbiguous => {
                "Retained: overlapping or multi-level alpha is composition-ambiguous".to_owned()
            }
            AlphaClass::Opaque => "Opaque interior; no opacity reconstruction needed".to_owned(),
            AlphaClass::Uncertain => {
                "Retained: insufficient stable interior alpha evidence".to_owned()
            }
        };
        let mut local_delta = None;
        let mut global_delta = None;
        if matches!(
            evidence.alpha.class,
            AlphaClass::UniformOpacity | AlphaClass::EdgeCoverage
        ) && evidence.alpha.confidence >= config.alpha.minimum_confidence
            && original.fill.paint != Paint::None
            && !overlapping
        {
            let mut candidate = original.clone();
            candidate.fill.paint = Paint::Color(hex(evidence.alpha.base_rgb));
            if evidence.alpha.class == AlphaClass::UniformOpacity {
                candidate.fill.opacity = evidence.alpha.interior_alpha;
            }
            if candidate.fill != original.fill {
                let result = validate_candidate(
                    document,
                    shape_index,
                    &original,
                    &candidate,
                    source,
                    width,
                    height,
                    config,
                    weights,
                    &mut current_render,
                    &mut current_global,
                    &mut raster_time,
                )?;
                local_delta = Some(result.local_delta);
                global_delta = Some(result.global_delta);
                if result.accepted {
                    candidate.metadata.source = "paint-reconstruction".into();
                    document.shapes[shape_index] = candidate;
                    if evidence.alpha.class == AlphaClass::UniformOpacity {
                        opacity_reconstructed += 1;
                    }
                    alpha_decision = format!(
                        "Accepted {} at {:.1}% opacity; local Δ {:+.4} pp",
                        hex(evidence.alpha.base_rgb),
                        evidence.alpha.interior_alpha * 100.0,
                        result.local_delta
                    );
                } else {
                    alpha_decision = format!(
                        "Rejected paint candidate by raster gate; local Δ {:+.4} pp",
                        result.local_delta
                    );
                }
            }
        }

        let stroke_shape = document.shapes[shape_index].clone();
        let stroke_started = Instant::now();
        if stroke_shape != original {
            evidence.stroke = infer_candidate(&stroke_shape, scene_units_per_px, config.stroke);
        }
        stroke_time += stroke_started.elapsed();
        let mut stroke_decision = "No obvious matched constant-width contour pair".to_owned();
        let mut accepted_stroke = None;
        if let Some(stroke_candidate) = evidence.stroke.clone() {
            let gain = complexity_gain(&stroke_shape, &stroke_candidate);
            if gain >= config.stroke.minimum_complexity_gain
                && stroke_candidate.confidence >= config.stroke.minimum_confidence
            {
                let mut candidate = stroke_shape.clone();
                candidate.geometry = stroke_candidate.geometry.clone();
                candidate.fill.paint = Paint::None;
                candidate.fill.opacity = 1.0;
                candidate.fill.rule = FillRule::NonZero;
                candidate.stroke = Some(stroke_candidate.stroke.clone());
                let result = validate_candidate(
                    document,
                    shape_index,
                    &stroke_shape,
                    &candidate,
                    source,
                    width,
                    height,
                    config,
                    weights,
                    &mut current_render,
                    &mut current_global,
                    &mut raster_time,
                )?;
                local_delta = Some(result.local_delta);
                global_delta = Some(result.global_delta);
                if result.accepted {
                    candidate.metadata.source = "stroke-reconstruction".into();
                    document.shapes[shape_index] = candidate;
                    strokes_reconstructed += 1;
                    stroke_decision = format!(
                        "Accepted {}: {:.3}px width, {:.2}% variation, {:.1}% complexity reduction",
                        stroke_candidate.kind,
                        stroke_candidate.stroke.width / scene_units_per_px,
                        stroke_candidate.width.relative_variation * 100.0,
                        gain * 100.0
                    );
                    accepted_stroke = Some(stroke_candidate);
                } else {
                    stroke_decision = format!(
                        "Rejected {} by raster gate; local Δ {:+.4} pp",
                        stroke_candidate.kind, result.local_delta
                    );
                    accepted_stroke = Some(stroke_candidate);
                }
            } else {
                stroke_decision = format!(
                    "Retained: stroke confidence {:.1}% or complexity gain {:.1}% below threshold",
                    stroke_candidate.confidence * 100.0,
                    gain * 100.0
                );
                accepted_stroke = Some(stroke_candidate);
            }
        }
        let final_shape = &document.shapes[shape_index];
        diagnostics.push(PaintDiagnostic {
            shape_id: original.id.clone(),
            original_geometry: original.geometry.kind().into(),
            final_geometry: final_shape.geometry.kind().into(),
            alpha_class: evidence.alpha.class.label().into(),
            interior_alpha: evidence.alpha.interior_alpha,
            interior_alpha_mad: evidence.alpha.interior_mad,
            boundary_alpha: evidence.alpha.boundary_alpha,
            alpha_confidence: evidence.alpha.confidence,
            interior_samples: evidence.alpha.interior_samples,
            boundary_samples: evidence.alpha.boundary_samples,
            inferred_color: hex(evidence.alpha.base_rgb),
            inferred_opacity: (evidence.alpha.class == AlphaClass::UniformOpacity)
                .then_some(evidence.alpha.interior_alpha),
            matte_color: evidence.alpha.matte_rgb.map(hex),
            matte_confidence: evidence.alpha.matte_confidence,
            stroke_kind: accepted_stroke.as_ref().map(|value| value.kind.into()),
            stroke_width_px: accepted_stroke
                .as_ref()
                .map(|value| value.stroke.width / scene_units_per_px),
            width_statistics: accepted_stroke.as_ref().map(|value| value.width),
            stroke_confidence: accepted_stroke.as_ref().map(|value| value.confidence),
            stroke_fit_error_px: accepted_stroke.as_ref().map(|value| value.fit_error_px),
            line_cap: accepted_stroke
                .as_ref()
                .map(|value| format!("{:?}", value.cap)),
            line_join: accepted_stroke
                .as_ref()
                .map(|value| format!("{:?}", value.join)),
            complexity_reduction: accepted_stroke
                .as_ref()
                .map(|value| complexity_gain(&stroke_shape, value)),
            local_fidelity_delta: local_delta,
            global_fidelity_delta: global_delta,
            alpha_decision,
            stroke_decision,
            correspondences: accepted_stroke.map_or_else(Vec::new, |value| value.correspondences),
        });
    }
    let after = document.statistics();
    Ok(AppearanceSummary {
        alpha_analysis_time_ms: alpha_time.as_secs_f64() * 1000.0,
        stroke_geometry_analysis_time_ms: stroke_time.as_secs_f64() * 1000.0,
        centerline_fitting_time_ms: centerline_time.as_secs_f64() * 1000.0,
        raster_validation_time_ms: raster_time.as_secs_f64() * 1000.0,
        cache_hits,
        shapes_evaluated: diagnostics.len(),
        opacity_fills_reconstructed: opacity_reconstructed,
        strokes_reconstructed,
        before_fill_count: before.fill_count,
        after_fill_count: after.fill_count,
        before_stroke_count: before.stroke_count,
        after_stroke_count: after.stroke_count,
        before_color_count: before.color_count,
        after_color_count: after.color_count,
        has_opacity: after.has_opacity,
        background,
        diagnostics,
    })
}

struct CandidateResult {
    accepted: bool,
    local_delta: f64,
    global_delta: f64,
}

#[allow(clippy::too_many_arguments)]
fn validate_candidate(
    document: &VectorDocument,
    index: usize,
    original: &VectorShape,
    candidate: &VectorShape,
    source: &[u8],
    width: u32,
    height: u32,
    config: AppearanceConfig,
    weights: FidelityWeights,
    current_render: &mut Option<RgbaRaster>,
    current_global: &mut Option<f64>,
    raster_time: &mut Duration,
) -> Result<CandidateResult, String> {
    let started = Instant::now();
    if current_render.is_none() {
        let rendered = render_svg(
            &document.to_svg(SvgSerializationOptions::default()),
            width,
            height,
        )?;
        let fidelity =
            compare_rgba(source, &rendered.pixels, width, height, weights)?.raster_fidelity;
        *current_render = Some(rendered);
        *current_global = Some(fidelity);
    }
    let baseline = current_render.as_ref().unwrap();
    let baseline_global = current_global.unwrap();
    let mut candidate_document = document.clone();
    candidate_document.shapes[index] = candidate.clone();
    let rendered = render_svg(
        &candidate_document.to_svg(SvgSerializationOptions::default()),
        width,
        height,
    )?;
    let bounds = union_bounds(shape_bounds(original), shape_bounds(candidate)).map(|value| {
        value.expanded(
            config.safety_margin_px
                * ((document.view_box.width / width as f64
                    + document.view_box.height / height as f64)
                    * 0.5),
        )
    });
    let local_delta =
        if let Some(crop) = bounds.and_then(|value| pixel_region(document, value, width, height)) {
            let a = extract_crop(source, width, crop);
            let b = extract_crop(&baseline.pixels, width, crop);
            let c = extract_crop(&rendered.pixels, width, crop);
            compare_rgba(&a, &c, crop.width, crop.height, weights)?.raster_fidelity
                - compare_rgba(&a, &b, crop.width, crop.height, weights)?.raster_fidelity
        } else {
            f64::NEG_INFINITY
        };
    let global = compare_rgba(source, &rendered.pixels, width, height, weights)?.raster_fidelity;
    let global_delta = global - baseline_global;
    let accepted = local_delta >= -config.maximum_local_fidelity_loss
        && global_delta >= -config.maximum_global_fidelity_loss;
    if accepted {
        *current_render = Some(rendered);
        *current_global = Some(global);
    }
    *raster_time += started.elapsed();
    Ok(CandidateResult {
        accepted,
        local_delta,
        global_delta,
    })
}

fn cached_evidence(key: &str, compute: impl FnOnce() -> CachedEvidence) -> (CachedEvidence, bool) {
    let cache = CACHE.get_or_init(|| Mutex::new(VecDeque::new()));
    if let Ok(mut entries) = cache.lock() {
        if let Some(index) = entries.iter().position(|(entry, _)| entry == key) {
            let entry = entries.remove(index).unwrap();
            let value = entry.1.clone();
            entries.push_front(entry);
            return (value, true);
        }
    }
    let value = compute();
    if let Ok(mut entries) = cache.lock() {
        entries.push_front((key.into(), value.clone()));
        while entries.len() > CACHE_LIMIT {
            entries.pop_back();
        }
    }
    (value, false)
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
fn significant_overlap(a: Bounds, b: Bounds) -> bool {
    let x = (a.x + a.width).min(b.x + b.width) - a.x.max(b.x);
    let y = (a.y + a.height).min(b.y + b.height) - a.y.max(b.y);
    if x <= 0.0 || y <= 0.0 {
        return false;
    }
    let overlap = x * y;
    overlap / (a.width * a.height).min(b.width * b.height).max(1e-9) > 0.08
}
fn union_bounds(a: Option<Bounds>, b: Option<Bounds>) -> Option<Bounds> {
    match (a, b) {
        (Some(a), Some(b)) => {
            let x = a.x.min(b.x);
            let y = a.y.min(b.y);
            let r = (a.x + a.width).max(b.x + b.width);
            let d = (a.y + a.height).max(b.y + b.height);
            Some(Bounds {
                x,
                y,
                width: r - x,
                height: d - y,
            })
        }
        (Some(v), None) | (None, Some(v)) => Some(v),
        (None, None) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::svg::scene::VectorDocument;
    #[test]
    fn reconstructs_uniform_opacity_deterministically() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><circle cx="32" cy="32" r="20" fill="#e02040" fill-opacity="0.5"/></svg>"##;
        let source = render_svg(svg, 64, 64).unwrap();
        let baseline = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><circle cx="32" cy="32" r="20" fill="#701020"/></svg>"##;
        let original = VectorDocument::from_svg(baseline).unwrap();
        let mut first = original.clone();
        let summary = reconstruct_appearance(
            &mut first,
            &source.pixels,
            64,
            64,
            AppearanceConfig::for_mode(&ProcessingMode::Balanced),
        )
        .unwrap();
        assert_eq!(summary.opacity_fills_reconstructed, 1);
        assert!((first.shapes[0].fill.opacity - 0.5).abs() < 0.02);
        let mut second = original;
        let cached = reconstruct_appearance(
            &mut second,
            &source.pixels,
            64,
            64,
            AppearanceConfig::for_mode(&ProcessingMode::Balanced),
        )
        .unwrap();
        assert!(cached.cache_hits > 0);
        assert_eq!(
            first.to_svg(SvgSerializationOptions::default()),
            second.to_svg(SvgSerializationOptions::default())
        );
    }
}
