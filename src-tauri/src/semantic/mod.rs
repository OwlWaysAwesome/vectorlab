use crate::timing::Instant;
pub(crate) mod fit;
pub(crate) mod sampling;

use std::{
    collections::VecDeque,
    sync::{Mutex, OnceLock},
};

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::{
    svg::scene::{Geometry, SceneStatistics, SvgSerializationOptions, VectorDocument, VectorShape},
    validation::{compare_rgba, render_svg, FidelityWeights},
    vectorization::{Preset, ProcessingMode},
};

pub(crate) use fit::detect_corners;
use fit::{detect_candidates, CandidateKind, GeometryCandidate};
use sampling::sample_path;
pub use sampling::{geometry_bounds, shape_bounds, Bounds};

const ANALYSIS_CACHE_LIMIT: usize = 64;
static ANALYSIS_CACHE: OnceLock<Mutex<VecDeque<(String, Vec<GeometryCandidate>)>>> =
    OnceLock::new();

#[derive(Clone, Copy, Debug)]
pub struct SemanticGeometryConfig {
    pub max_global_fidelity_loss: f64,
    pub max_local_fidelity_loss: f64,
    pub minimum_complexity_reduction: f64,
    pub minimum_confidence: f64,
    pub fit_tolerance_px: f64,
    pub safety_margin_px: f64,
    pub fast_only: bool,
}

impl SemanticGeometryConfig {
    pub fn for_options(preset: &Preset, mode: &ProcessingMode) -> Self {
        let mut config = match preset {
            Preset::Logo | Preset::Auto => Self {
                max_global_fidelity_loss: 0.12,
                max_local_fidelity_loss: 0.35,
                minimum_complexity_reduction: 0.35,
                minimum_confidence: 0.82,
                fit_tolerance_px: 0.90,
                safety_margin_px: 2.0,
                fast_only: false,
            },
            Preset::LineArt => Self {
                max_global_fidelity_loss: 0.10,
                max_local_fidelity_loss: 0.28,
                minimum_complexity_reduction: 0.35,
                minimum_confidence: 0.86,
                fit_tolerance_px: 0.75,
                safety_margin_px: 2.5,
                fast_only: false,
            },
            Preset::Illustration => Self {
                max_global_fidelity_loss: 0.08,
                max_local_fidelity_loss: 0.24,
                minimum_complexity_reduction: 0.40,
                minimum_confidence: 0.88,
                fit_tolerance_px: 0.70,
                safety_margin_px: 2.5,
                fast_only: false,
            },
            Preset::Detailed => Self {
                max_global_fidelity_loss: 0.04,
                max_local_fidelity_loss: 0.12,
                minimum_complexity_reduction: 0.45,
                minimum_confidence: 0.92,
                fit_tolerance_px: 0.55,
                safety_margin_px: 3.0,
                fast_only: false,
            },
        };
        match mode {
            ProcessingMode::Fast => {
                config.fast_only = true;
                config.minimum_confidence = config.minimum_confidence.max(0.90);
                config.minimum_complexity_reduction = config.minimum_complexity_reduction.max(0.50);
                config.max_local_fidelity_loss *= 0.75;
            }
            ProcessingMode::Balanced => {}
            ProcessingMode::MaxPrecision => {
                config.max_global_fidelity_loss *= 0.75;
                config.max_local_fidelity_loss *= 0.72;
                config.minimum_confidence = (config.minimum_confidence + 0.03).min(0.97);
                config.fit_tolerance_px *= 0.82;
                config.safety_margin_px += 0.5;
            }
        }
        config
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CandidateDiagnostic {
    pub kind: String,
    pub fit_rms_px: f64,
    pub max_error_px: f64,
    pub confidence: f64,
    pub local_fidelity: Option<f64>,
    pub global_fidelity: Option<f64>,
    pub complexity_nodes: usize,
    pub complexity_reduction: f64,
    pub quality_score: Option<f64>,
    pub accepted: bool,
    pub reason: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShapeSemanticDiagnostic {
    pub shape_id: String,
    pub original_geometry: String,
    pub chosen_geometry: String,
    pub original_nodes: usize,
    pub final_nodes: usize,
    pub reconstructed: bool,
    pub confidence: Option<f64>,
    pub fit_error_px: Option<f64>,
    pub local_fidelity_delta: Option<f64>,
    pub global_fidelity_delta: Option<f64>,
    pub bounds: Option<Bounds>,
    pub candidates: Vec<CandidateDiagnostic>,
    pub decision: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SemanticPassSummary {
    pub analysis_time_ms: f64,
    pub candidate_validation_time_ms: f64,
    pub cache_hits: usize,
    pub evaluated_shapes: usize,
    pub replaced_shapes: usize,
    pub before_node_count: usize,
    pub after_node_count: usize,
    pub before_primitive_types: std::collections::BTreeMap<String, usize>,
    pub after_primitive_types: std::collections::BTreeMap<String, usize>,
    pub diagnostics: Vec<ShapeSemanticDiagnostic>,
}

pub fn reconstruct_semantic_geometry(
    document: &mut VectorDocument,
    source: &[u8],
    width: u32,
    height: u32,
    config: SemanticGeometryConfig,
) -> Result<SemanticPassSummary, String> {
    let before = document.statistics();
    let source_identity = hex_digest(source);
    let mut analysis_time = std::time::Duration::ZERO;
    let mut validation_time = std::time::Duration::ZERO;
    let mut cache_hits = 0;
    let mut diagnostics = Vec::with_capacity(document.shapes.len());
    let weights = FidelityWeights::default();
    let source_pixels = u64::from(width) * u64::from(height);
    let max_path_analyses = if source_pixels > 262_144 {
        8
    } else if document.shapes.len() > 128 {
        32
    } else if document.shapes.len() > 64 {
        48
    } else {
        usize::MAX
    };
    let mut path_analyses = 0usize;
    let initial_validation_started = Instant::now();
    let mut current_full = render_svg(
        &document.to_svg(SvgSerializationOptions::default()),
        width,
        height,
    )?;
    let mut current_global =
        compare_rgba(source, &current_full.pixels, width, height, weights)?.raster_fidelity;
    validation_time += initial_validation_started.elapsed();

    for index in 0..document.shapes.len() {
        let original_shape = document.shapes[index].clone();
        let original_nodes = original_shape.geometry.node_count();
        let original_complexity = original_nodes + original_shape.geometry.path_command_count();
        let original_kind = original_shape.geometry.kind().to_owned();
        let bounds = shape_bounds(&original_shape);
        let Geometry::Path(path) = &original_shape.geometry else {
            diagnostics.push(unchanged_diagnostic(
                &original_shape,
                bounds,
                "Already semantic geometry",
            ));
            continue;
        };
        if path_analyses >= max_path_analyses {
            diagnostics.push(unchanged_diagnostic(
                &original_shape,
                bounds,
                "Retained: deterministic semantic work budget exhausted",
            ));
            continue;
        }
        path_analyses += 1;
        let analysis_started = Instant::now();
        let sampled = sample_path(path, config.fit_tolerance_px * 0.35);
        if sampled.subpath_count != 1 {
            analysis_time += analysis_started.elapsed();
            diagnostics.push(unchanged_diagnostic(
                &original_shape,
                bounds,
                "Skipped: multiple subpaths may encode holes or compound topology",
            ));
            continue;
        }
        let (candidates, cache_hit) =
            cached_candidates(&source_identity, &original_shape, &sampled, config);
        analysis_time += analysis_started.elapsed();
        cache_hits += usize::from(cache_hit);
        if candidates.is_empty() {
            diagnostics.push(unchanged_diagnostic(
                &original_shape,
                bounds,
                "No primitive met the geometric detector requirements",
            ));
            continue;
        }

        let overlap = bounds.is_some_and(|current_bounds| {
            document
                .shapes
                .iter()
                .enumerate()
                .any(|(other_index, other)| {
                    other_index != index
                        && current_bounds.intersects(shape_bounds(other).unwrap_or(Bounds {
                            x: 0.0,
                            y: 0.0,
                            width: 0.0,
                            height: 0.0,
                        }))
                })
        });
        let compositing_sensitive = overlap
            || original_shape.opacity < 0.999_999
            || original_shape.fill.opacity < 0.999_999
            || original_shape.stroke.is_some();
        let crop = bounds.and_then(|value| {
            crop_region(
                document,
                value.expanded(config.safety_margin_px),
                width,
                height,
            )
        });
        let validation_started = Instant::now();
        let original_local = match crop {
            Some(crop) if compositing_sensitive => {
                compare_crop(source, &current_full.pixels, width, height, crop, weights)?
            }
            Some(crop) => {
                render_isolated_fidelity(document, &original_shape, source, crop, weights)?
            }
            None => current_global,
        };
        let mut evaluated = Vec::new();
        for candidate in candidates {
            let candidate_complexity =
                candidate.geometry.node_count() + candidate.geometry.path_command_count();
            let reduction = if original_complexity == 0 {
                0.0
            } else {
                (original_complexity.saturating_sub(candidate_complexity)) as f64
                    / original_complexity as f64
            };
            let mut candidate_shape = original_shape.clone();
            candidate_shape.geometry = candidate.geometry.clone();
            candidate_shape.transform = candidate.transform;
            let candidate_local = match crop {
                Some(crop) if compositing_sensitive => {
                    let mut candidate_doc = document.clone();
                    candidate_doc.shapes[index] = candidate_shape.clone();
                    let rendered = render_svg(
                        &candidate_doc.to_svg(SvgSerializationOptions::default()),
                        width,
                        height,
                    )?;
                    compare_crop(source, &rendered.pixels, width, height, crop, weights)?
                }
                Some(crop) => {
                    render_isolated_fidelity(document, &candidate_shape, source, crop, weights)?
                }
                None => 0.0,
            };
            let loss = original_local - candidate_local;
            let quality = candidate_quality(
                candidate_local,
                candidate.confidence,
                reduction,
                candidate.fit_error,
                config.fit_tolerance_px,
                candidate.structural_penalty,
            );
            let (eligible, reason) =
                local_acceptance(&candidate, reduction, loss, quality, original_local, config);
            evaluated.push((
                candidate,
                candidate_shape,
                candidate_local,
                quality,
                eligible,
                reason,
                reduction,
            ));
        }
        evaluated.sort_by(|a, b| {
            b.3.total_cmp(&a.3)
                .then_with(|| candidate_priority(a.0.kind).cmp(&candidate_priority(b.0.kind)))
        });

        let mut chosen: Option<(usize, f64, f64)> = None;
        for candidate_index in 0..evaluated.len() {
            if !evaluated[candidate_index].4 {
                continue;
            }
            let mut candidate_doc = document.clone();
            candidate_doc.shapes[index] = evaluated[candidate_index].1.clone();
            let candidate_svg = candidate_doc.to_svg(SvgSerializationOptions::default());
            let rendered = render_svg(&candidate_svg, width, height)?;
            // For an isolated candidate that is pixel-equivalent in its expanded
            // local crop, no pixel outside that crop can change. Rendering keeps
            // the composited baseline current for later shapes; the expensive
            // full metric is reserved for actual loss or compositing sensitivity.
            let local_loss = original_local - evaluated[candidate_index].2;
            let (global, global_loss) = if !compositing_sensitive && local_loss <= 0.001 {
                (current_global, 0.0)
            } else {
                let global =
                    compare_rgba(source, &rendered.pixels, width, height, weights)?.raster_fidelity;
                (global, current_global - global)
            };
            if global_loss <= config.max_global_fidelity_loss {
                current_full = rendered;
                current_global = global;
                chosen = Some((candidate_index, global, global_loss));
                break;
            }
            evaluated[candidate_index].4 = false;
            evaluated[candidate_index].5 = format!(
                "Rejected: global fidelity loss {:.4}% exceeds {:.4}%",
                global_loss, config.max_global_fidelity_loss
            );
        }
        validation_time += validation_started.elapsed();

        if let Some((chosen_index, chosen_global, global_loss)) = chosen {
            let (candidate, candidate_shape, candidate_local, _, _, _, _) =
                &evaluated[chosen_index];
            document.shapes[index] = candidate_shape.clone();
            document.shapes[index].metadata.source = "semantic-reconstruction".into();
            document.shapes[index].metadata.confidence = Some(candidate.confidence);
            let chosen_kind = candidate.kind.label().to_owned();
            let local_delta = *candidate_local - original_local;
            let mut candidate_logs = vec![original_candidate_log(
                original_nodes,
                original_local,
                false,
            )];
            candidate_logs.extend(evaluated.iter().enumerate().map(|(candidate_index, item)| candidate_log(item, candidate_index == chosen_index, if candidate_index == chosen_index { format!("Accepted: local loss {:.4}%, global loss {:.4}%, complexity reduction {:.1}%", -local_delta, global_loss, item.6 * 100.0) } else { item.5.clone() }, if candidate_index == chosen_index { Some(chosen_global) } else { None })));
            diagnostics.push(ShapeSemanticDiagnostic {
                shape_id: original_shape.id.clone(),
                original_geometry: original_kind,
                chosen_geometry: chosen_kind.clone(),
                original_nodes,
                final_nodes: candidate.geometry.node_count(),
                reconstructed: true,
                confidence: Some(candidate.confidence),
                fit_error_px: Some(candidate.fit_error),
                local_fidelity_delta: Some(local_delta),
                global_fidelity_delta: Some(-global_loss),
                bounds: shape_bounds(&document.shapes[index]),
                candidates: candidate_logs,
                decision: format!("Accepted {chosen_kind}: raster-safe semantic simplification"),
            });
        } else {
            let mut logs = vec![original_candidate_log(original_nodes, original_local, true)];
            logs.extend(
                evaluated
                    .iter()
                    .map(|item| candidate_log(item, false, item.5.clone(), None)),
            );
            diagnostics.push(ShapeSemanticDiagnostic { shape_id: original_shape.id.clone(), original_geometry: original_kind.clone(), chosen_geometry: original_kind, original_nodes, final_nodes: original_nodes, reconstructed: false, confidence: None, fit_error_px: None, local_fidelity_delta: None, global_fidelity_delta: None, bounds, candidates: logs, decision: "Kept original path: no candidate passed all geometric, local-raster, and global-raster gates".into() });
        }
    }
    let after = document.statistics();
    Ok(SemanticPassSummary {
        analysis_time_ms: analysis_time.as_secs_f64() * 1000.0,
        candidate_validation_time_ms: validation_time.as_secs_f64() * 1000.0,
        cache_hits,
        evaluated_shapes: diagnostics
            .iter()
            .filter(|d| d.original_geometry == "Path")
            .count(),
        replaced_shapes: diagnostics.iter().filter(|d| d.reconstructed).count(),
        before_node_count: before.node_count,
        after_node_count: after.node_count,
        before_primitive_types: before.primitive_types,
        after_primitive_types: after.primitive_types,
        diagnostics,
    })
}

fn cached_candidates(
    source_identity: &str,
    shape: &VectorShape,
    sampled: &sampling::SampledPath,
    config: SemanticGeometryConfig,
) -> (Vec<GeometryCandidate>, bool) {
    let key = hex_digest(
        format!(
            "{source_identity}|{:?}|{:?}|{:?}",
            shape.geometry, shape.transform, config
        )
        .as_bytes(),
    );
    let cache = ANALYSIS_CACHE.get_or_init(|| Mutex::new(VecDeque::new()));
    if let Ok(mut entries) = cache.lock() {
        if let Some(index) = entries.iter().position(|(entry_key, _)| entry_key == &key) {
            let entry = entries.remove(index).unwrap();
            let result = entry.1.clone();
            entries.push_front(entry);
            return (result, true);
        }
    }
    let result = detect_candidates(
        sampled,
        shape.transform,
        config.fit_tolerance_px,
        config.fast_only,
    );
    if let Ok(mut entries) = cache.lock() {
        entries.push_front((key, result.clone()));
        while entries.len() > ANALYSIS_CACHE_LIMIT {
            entries.pop_back();
        }
    }
    (result, false)
}

fn local_acceptance(
    candidate: &GeometryCandidate,
    reduction: f64,
    loss: f64,
    quality: f64,
    original_fidelity: f64,
    config: SemanticGeometryConfig,
) -> (bool, String) {
    // Polygon fitting preserves the observed corners rather than snapping to a
    // regular template, so it may use a slightly lower structural-confidence
    // floor while retaining the same raster and fit-error safety gates.
    let minimum_confidence = if candidate.kind == CandidateKind::Polygon {
        (config.minimum_confidence - 0.06).max(0.76)
    } else {
        config.minimum_confidence
    };
    if candidate.confidence < minimum_confidence {
        return (
            false,
            format!(
                "Rejected: confidence {:.2}% below {:.2}%",
                candidate.confidence * 100.0,
                minimum_confidence * 100.0
            ),
        );
    }
    if candidate.fit_error > config.fit_tolerance_px {
        return (
            false,
            format!(
                "Rejected: fit RMS {:.3}px exceeds {:.3}px",
                candidate.fit_error, config.fit_tolerance_px
            ),
        );
    }
    if reduction < config.minimum_complexity_reduction {
        return (
            false,
            format!(
                "Rejected: complexity reduction {:.1}% below {:.1}%",
                reduction * 100.0,
                config.minimum_complexity_reduction * 100.0
            ),
        );
    }
    if loss > config.max_local_fidelity_loss {
        return (
            false,
            format!(
                "Rejected: local fidelity loss {:.4}% exceeds {:.4}%",
                loss, config.max_local_fidelity_loss
            ),
        );
    }
    if quality <= original_fidelity + 0.02 {
        return (
            false,
            format!(
                "Rejected: quality {:.4} did not beat original {:.4}",
                quality, original_fidelity
            ),
        );
    }
    (true, "Passed local geometric and raster gates".into())
}

fn candidate_quality(
    fidelity: f64,
    confidence: f64,
    reduction: f64,
    fit_error: f64,
    tolerance: f64,
    structural_penalty: f64,
) -> f64 {
    fidelity + 0.80 * confidence + 0.45 * reduction
        - 0.55 * (fit_error / tolerance.max(1e-9)).min(2.0)
        - structural_penalty
}

fn candidate_priority(kind: CandidateKind) -> usize {
    match kind {
        CandidateKind::Circle => 0,
        CandidateKind::Rect => 1,
        CandidateKind::RoundedRect => 2,
        CandidateKind::Ellipse => 3,
        CandidateKind::Polygon => 4,
        CandidateKind::Line => 5,
        CandidateKind::OriginalPath => 6,
    }
}

fn candidate_log(
    item: &(GeometryCandidate, VectorShape, f64, f64, bool, String, f64),
    accepted: bool,
    reason: String,
    global: Option<f64>,
) -> CandidateDiagnostic {
    CandidateDiagnostic {
        kind: item.0.kind.label().into(),
        fit_rms_px: item.0.fit_error,
        max_error_px: item.0.max_error,
        confidence: item.0.confidence,
        local_fidelity: Some(item.2),
        global_fidelity: global,
        complexity_nodes: item.0.geometry.node_count(),
        complexity_reduction: item.6,
        quality_score: Some(item.3),
        accepted,
        reason,
    }
}

fn original_candidate_log(nodes: usize, fidelity: f64, accepted: bool) -> CandidateDiagnostic {
    CandidateDiagnostic {
        kind: CandidateKind::OriginalPath.label().into(),
        fit_rms_px: 0.0,
        max_error_px: 0.0,
        confidence: 1.0,
        local_fidelity: Some(fidelity),
        global_fidelity: None,
        complexity_nodes: nodes,
        complexity_reduction: 0.0,
        quality_score: Some(fidelity),
        accepted,
        reason: if accepted {
            "Chosen because no semantic candidate passed every acceptance gate".into()
        } else {
            "Baseline candidate".into()
        },
    }
}

fn unchanged_diagnostic(
    shape: &VectorShape,
    bounds: Option<Bounds>,
    decision: &str,
) -> ShapeSemanticDiagnostic {
    ShapeSemanticDiagnostic {
        shape_id: shape.id.clone(),
        original_geometry: shape.geometry.kind().into(),
        chosen_geometry: shape.geometry.kind().into(),
        original_nodes: shape.geometry.node_count(),
        final_nodes: shape.geometry.node_count(),
        reconstructed: false,
        confidence: shape.metadata.confidence,
        fit_error_px: None,
        local_fidelity_delta: None,
        global_fidelity_delta: None,
        bounds,
        candidates: Vec::new(),
        decision: decision.into(),
    }
}

#[derive(Clone, Copy)]
struct PixelCrop {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

fn crop_region(
    document: &VectorDocument,
    bounds: Bounds,
    width: u32,
    height: u32,
) -> Option<PixelCrop> {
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
    (x1 > x0 && y1 > y0).then_some(PixelCrop {
        x: x0,
        y: y0,
        width: x1 - x0,
        height: y1 - y0,
    })
}

fn render_isolated_fidelity(
    document: &VectorDocument,
    shape: &VectorShape,
    source: &[u8],
    crop: PixelCrop,
    weights: FidelityWeights,
) -> Result<f64, String> {
    let sx = document.view_box.width / document.width;
    let sy = document.view_box.height / document.height;
    let local = VectorDocument {
        width: crop.width as f64,
        height: crop.height as f64,
        view_box: crate::svg::scene::ViewBox {
            x: document.view_box.x + crop.x as f64 * sx,
            y: document.view_box.y + crop.y as f64 * sy,
            width: crop.width as f64 * sx,
            height: crop.height as f64 * sy,
        },
        shapes: vec![shape.clone()],
    };
    let rendered = render_svg(
        &local.to_svg(SvgSerializationOptions::default()),
        crop.width,
        crop.height,
    )?;
    let source_crop = extract_crop(source, document.width as u32, crop);
    Ok(compare_rgba(
        &source_crop,
        &rendered.pixels,
        crop.width,
        crop.height,
        weights,
    )?
    .raster_fidelity)
}

fn compare_crop(
    source: &[u8],
    rendered: &[u8],
    width: u32,
    _height: u32,
    crop: PixelCrop,
    weights: FidelityWeights,
) -> Result<f64, String> {
    let a = extract_crop(source, width, crop);
    let b = extract_crop(rendered, width, crop);
    Ok(compare_rgba(&a, &b, crop.width, crop.height, weights)?.raster_fidelity)
}

fn extract_crop(source: &[u8], source_width: u32, crop: PixelCrop) -> Vec<u8> {
    let mut output = Vec::with_capacity(crop.width as usize * crop.height as usize * 4);
    for y in crop.y..crop.y + crop.height {
        let start = ((y * source_width + crop.x) * 4) as usize;
        let end = start + crop.width as usize * 4;
        output.extend_from_slice(&source[start..end]);
    }
    output
}

fn hex_digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[allow(dead_code)]
fn _stats(document: &VectorDocument) -> SceneStatistics {
    document.statistics()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::svg::scene::{
        Fill, Paint, PathCommand, PathGeometry, Point, ShapeMetadata, Transform, ViewBox,
    };

    fn doc(path: PathGeometry) -> VectorDocument {
        VectorDocument {
            width: 64.0,
            height: 64.0,
            view_box: ViewBox {
                x: 0.0,
                y: 0.0,
                width: 64.0,
                height: 64.0,
            },
            shapes: vec![VectorShape {
                id: "test".into(),
                geometry: Geometry::Path(path),
                fill: Fill {
                    paint: Paint::Color("#111111".into()),
                    opacity: 1.0,
                    rule: crate::svg::scene::FillRule::NonZero,
                },
                stroke: None,
                opacity: 1.0,
                transform: Transform::IDENTITY,
                z_index: 0,
                metadata: ShapeMetadata {
                    source: "test".into(),
                    confidence: None,
                },
            }],
        }
    }
    fn circle_path() -> PathGeometry {
        let k = 0.5522847498 * 18.0;
        PathGeometry {
            commands: vec![
                PathCommand::MoveTo(Point { x: 50.0, y: 32.0 }),
                PathCommand::CubicBezier {
                    control1: Point {
                        x: 50.0,
                        y: 32.0 + k,
                    },
                    control2: Point {
                        x: 32.0 + k,
                        y: 50.0,
                    },
                    to: Point { x: 32.0, y: 50.0 },
                },
                PathCommand::CubicBezier {
                    control1: Point {
                        x: 32.0 - k,
                        y: 50.0,
                    },
                    control2: Point {
                        x: 14.0,
                        y: 32.0 + k,
                    },
                    to: Point { x: 14.0, y: 32.0 },
                },
                PathCommand::CubicBezier {
                    control1: Point {
                        x: 14.0,
                        y: 32.0 - k,
                    },
                    control2: Point {
                        x: 32.0 - k,
                        y: 14.0,
                    },
                    to: Point { x: 32.0, y: 14.0 },
                },
                PathCommand::CubicBezier {
                    control1: Point {
                        x: 32.0 + k,
                        y: 14.0,
                    },
                    control2: Point {
                        x: 50.0,
                        y: 32.0 - k,
                    },
                    to: Point { x: 50.0, y: 32.0 },
                },
                PathCommand::ClosePath,
            ],
        }
    }
    #[test]
    fn semantic_circle_replacement_preserves_style_transform_and_is_deterministic() {
        let mut document = doc(circle_path());
        document.shapes[0].opacity = 0.8;
        document.shapes[0].fill.paint = Paint::Color("#335577".into());
        document.shapes[0].transform = Transform {
            e: 1.0,
            f: 1.0,
            ..Transform::IDENTITY
        };
        let source =
            render_svg(&document.to_svg(SvgSerializationOptions::default()), 64, 64).unwrap();
        let config = SemanticGeometryConfig::for_options(&Preset::Logo, &ProcessingMode::Balanced);
        let mut second_document = document.clone();
        let first =
            reconstruct_semantic_geometry(&mut document, &source.pixels, 64, 64, config).unwrap();
        let second =
            reconstruct_semantic_geometry(&mut second_document, &source.pixels, 64, 64, config)
                .unwrap();
        assert!(matches!(
            document.shapes[0].geometry,
            Geometry::Circle { .. }
        ));
        assert_eq!(document.shapes[0].opacity, 0.8);
        assert_eq!(
            document.shapes[0].fill.paint,
            Paint::Color("#335577".into())
        );
        assert_eq!(document.shapes[0].transform.e, 1.0);
        assert_eq!(first.replaced_shapes, 1);
        assert_eq!(
            first.diagnostics[0].chosen_geometry,
            second.diagnostics[0].chosen_geometry
        );
        assert_eq!(
            first.diagnostics[0].candidates[1].quality_score,
            second.diagnostics[0].candidates[1].quality_score
        );
        assert!(second.cache_hits > 0);
        let serialized = document.to_svg(SvgSerializationOptions::default());
        assert!(serialized.contains("<circle"));
    }
    #[test]
    fn compound_hole_path_is_never_flattened() {
        let path = PathGeometry {
            commands: vec![
                PathCommand::MoveTo(Point { x: 5.0, y: 5.0 }),
                PathCommand::LineTo(Point { x: 59.0, y: 5.0 }),
                PathCommand::LineTo(Point { x: 59.0, y: 59.0 }),
                PathCommand::ClosePath,
                PathCommand::MoveTo(Point { x: 20.0, y: 20.0 }),
                PathCommand::LineTo(Point { x: 44.0, y: 20.0 }),
                PathCommand::LineTo(Point { x: 44.0, y: 44.0 }),
                PathCommand::ClosePath,
            ],
        };
        let mut document = doc(path);
        let source =
            render_svg(&document.to_svg(SvgSerializationOptions::default()), 64, 64).unwrap();
        let summary = reconstruct_semantic_geometry(
            &mut document,
            &source.pixels,
            64,
            64,
            SemanticGeometryConfig::for_options(&Preset::Logo, &ProcessingMode::Balanced),
        )
        .unwrap();
        assert_eq!(summary.replaced_shapes, 0);
        assert!(summary.diagnostics[0].decision.contains("holes"));
    }
    #[test]
    fn organic_near_circle_is_not_snapped() {
        let mut document = VectorDocument::from_svg(include_str!(
            "../../../fixtures/references/semantic-organic-near-circle.svg"
        ))
        .unwrap();
        let source = render_svg(
            &document.to_svg(SvgSerializationOptions::default()),
            128,
            128,
        )
        .unwrap();
        let summary = reconstruct_semantic_geometry(
            &mut document,
            &source.pixels,
            128,
            128,
            SemanticGeometryConfig::for_options(&Preset::Logo, &ProcessingMode::Balanced),
        )
        .unwrap();
        assert_eq!(summary.replaced_shapes, 0);
        assert!(matches!(document.shapes[0].geometry, Geometry::Path(_)));
    }
    #[test]
    fn partial_arc_is_not_classified_as_full_circle() {
        let mut document = VectorDocument::from_svg(include_str!(
            "../../../fixtures/references/semantic-partial-arc.svg"
        ))
        .unwrap();
        let source = render_svg(
            &document.to_svg(SvgSerializationOptions::default()),
            128,
            128,
        )
        .unwrap();
        let summary = reconstruct_semantic_geometry(
            &mut document,
            &source.pixels,
            128,
            128,
            SemanticGeometryConfig::for_options(&Preset::Logo, &ProcessingMode::Balanced),
        )
        .unwrap();
        assert_eq!(summary.replaced_shapes, 0);
        assert!(matches!(document.shapes[0].geometry, Geometry::Path(_)));
    }
    #[test]
    fn irregular_quadrilateral_may_be_polygon_but_never_rect() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128"><path d="M18 24 L111 17 L101 108 L29 98 Z" fill="#db7644"/></svg>"##;
        let mut document = VectorDocument::from_svg(svg).unwrap();
        let source = render_svg(svg, 128, 128).unwrap();
        reconstruct_semantic_geometry(
            &mut document,
            &source.pixels,
            128,
            128,
            SemanticGeometryConfig::for_options(&Preset::Logo, &ProcessingMode::Balanced),
        )
        .unwrap();
        assert!(!matches!(
            document.shapes[0].geometry,
            Geometry::Rect { .. }
        ));
    }
    #[test]
    fn rectangle_wins_over_equivalent_polygon_candidate() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128"><path d="M20 24 L108 24 L108 104 L20 104 Z" fill="#121416"/></svg>"##;
        let mut document = VectorDocument::from_svg(svg).unwrap();
        let source = render_svg(svg, 128, 128).unwrap();
        let summary = reconstruct_semantic_geometry(
            &mut document,
            &source.pixels,
            128,
            128,
            SemanticGeometryConfig::for_options(&Preset::Logo, &ProcessingMode::Balanced),
        )
        .unwrap();
        assert!(matches!(document.shapes[0].geometry, Geometry::Rect { .. }));
        assert!(summary.diagnostics[0]
            .candidates
            .iter()
            .any(|candidate| candidate.kind == "Polygon"));
        assert_eq!(summary.diagnostics[0].chosen_geometry, "Rect");
    }
    #[test]
    fn asymmetric_rounded_shape_is_not_rounded_rect() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128"><path d="M14 34 Q14 12 36 12 L88 12 Q116 12 116 40 L116 82 Q116 110 88 110 L25 110 Q12 110 12 97 L12 48 Q12 34 14 34 Z" fill="#5577aa"/></svg>"##;
        let mut document = VectorDocument::from_svg(svg).unwrap();
        let source = render_svg(svg, 128, 128).unwrap();
        reconstruct_semantic_geometry(
            &mut document,
            &source.pixels,
            128,
            128,
            SemanticGeometryConfig::for_options(&Preset::Logo, &ProcessingMode::Balanced),
        )
        .unwrap();
        assert!(!matches!(
            document.shapes[0].geometry,
            Geometry::RoundedRect { .. }
        ));
    }
}
