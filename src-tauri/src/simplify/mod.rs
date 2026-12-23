use crate::timing::Instant;
mod fit;
pub mod topology;

use std::{
    collections::VecDeque,
    sync::{Mutex, OnceLock},
    time::Duration,
};

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::{
    semantic::{shape_bounds, Bounds},
    svg::scene::{
        Geometry, PathCommand, PathGeometry, Point, SvgSerializationOptions, VectorDocument,
        VectorShape,
    },
    validation::{compare_rgba, render_svg, FidelityWeights},
    vectorization::ProcessingMode,
};

use fit::{complexity, simplify_subpath, CurveFitConfig, FitMetrics, PathComplexity};
use topology::{analyze, equivalent, SubpathRole};

pub(crate) fn fit_local_points(points: &[Point]) -> Option<(Vec<PathCommand>, FitMetrics)> {
    if points.len() < 4 {
        return None;
    }
    let path = PathGeometry {
        commands: std::iter::once(PathCommand::MoveTo(points[0]))
            .chain(points.iter().skip(1).copied().map(PathCommand::LineTo))
            .collect(),
    };
    let fitted = simplify_subpath(
        &path,
        false,
        CurveFitConfig {
            target_rms: 0.18,
            max_error: 0.42,
            line_error: 0.08,
            corner_angle_radians: 55.0_f64.to_radians(),
            maximum_tangent_deviation: 28.0_f64.to_radians(),
        },
    )?;
    Some((fitted.commands, fitted.metrics))
}

const CACHE_LIMIT: usize = 64;
static CACHE: OnceLock<Mutex<VecDeque<(String, CachedAnalysis)>>> = OnceLock::new();

#[derive(Clone, Copy, Debug)]
pub struct BezierSimplificationConfig {
    pub target_rms_px: f64,
    pub max_error_px: f64,
    pub line_error_px: f64,
    pub corner_angle_degrees: f64,
    pub maximum_tangent_deviation_degrees: f64,
    pub minimum_complexity_gain: f64,
    pub maximum_local_fidelity_loss: f64,
    pub maximum_global_fidelity_loss: f64,
    pub thin_feature_px: f64,
    pub safety_margin_px: f64,
    pub fast: bool,
}

impl BezierSimplificationConfig {
    pub fn for_mode(mode: &ProcessingMode) -> Self {
        match mode {
            ProcessingMode::Fast => Self {
                target_rms_px: 0.12,
                max_error_px: 0.28,
                line_error_px: 0.08,
                corner_angle_degrees: 32.0,
                maximum_tangent_deviation_degrees: 18.0,
                minimum_complexity_gain: 0.30,
                maximum_local_fidelity_loss: 0.06,
                maximum_global_fidelity_loss: 0.025,
                thin_feature_px: 2.5,
                safety_margin_px: 2.0,
                fast: true,
            },
            ProcessingMode::Balanced => Self {
                target_rms_px: 0.32,
                max_error_px: 0.72,
                line_error_px: 0.16,
                corner_angle_degrees: 38.0,
                maximum_tangent_deviation_degrees: 28.0,
                minimum_complexity_gain: 0.18,
                maximum_local_fidelity_loss: 0.18,
                maximum_global_fidelity_loss: 0.08,
                thin_feature_px: 2.0,
                safety_margin_px: 2.5,
                fast: false,
            },
            ProcessingMode::MaxPrecision => Self {
                target_rms_px: 0.18,
                max_error_px: 0.42,
                line_error_px: 0.10,
                corner_angle_degrees: 34.0,
                maximum_tangent_deviation_degrees: 20.0,
                minimum_complexity_gain: 0.18,
                maximum_local_fidelity_loss: 0.08,
                maximum_global_fidelity_loss: 0.035,
                thin_feature_px: 3.0,
                safety_margin_px: 3.0,
                fast: false,
            },
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubpathDecision {
    pub index: usize,
    pub role: String,
    pub status: String,
    pub before_anchors: usize,
    pub after_anchors: usize,
    pub fit_rms_px: Option<f64>,
    pub max_error_px: Option<f64>,
    pub protected_corners: usize,
    pub reason: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ControlHandle {
    pub anchor: Point,
    pub control: Point,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PathSimplificationDiagnostic {
    pub shape_id: String,
    pub status: String,
    pub reason: String,
    pub before: PathComplexity,
    pub after: PathComplexity,
    pub node_reduction: f64,
    pub command_reduction: f64,
    pub topology_unchanged: bool,
    pub local_fidelity_delta: Option<f64>,
    pub global_fidelity_delta: Option<f64>,
    pub bounds: Option<Bounds>,
    pub subpaths: Vec<SubpathDecision>,
    pub original_path_data: String,
    pub simplified_path_data: Option<String>,
    pub transform: [f64; 6],
    pub anchors: Vec<Point>,
    pub control_handles: Vec<ControlHandle>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SimplificationSummary {
    pub topology_analysis_time_ms: f64,
    pub fitting_time_ms: f64,
    pub geometric_checks_time_ms: f64,
    pub raster_validation_time_ms: f64,
    pub cache_hits: usize,
    pub paths_evaluated: usize,
    pub paths_simplified: usize,
    pub before_nodes: usize,
    pub after_nodes: usize,
    pub before_commands: usize,
    pub after_commands: usize,
    pub diagnostics: Vec<PathSimplificationDiagnostic>,
}

#[derive(Clone, Debug)]
struct CachedAnalysis {
    candidate: Option<PathGeometry>,
    subpaths: Vec<SubpathDecision>,
    topology_unchanged: bool,
    reason: String,
    fitting_time: Duration,
    topology_time: Duration,
    geometric_time: Duration,
}

pub fn simplify_paths(
    document: &mut VectorDocument,
    source: &[u8],
    width: u32,
    height: u32,
    config: BezierSimplificationConfig,
) -> Result<SimplificationSummary, String> {
    let before_stats = document.statistics();
    let source_id = digest(source);
    let weights = FidelityWeights::default();
    let mut topology_time = Duration::ZERO;
    let mut fitting_time = Duration::ZERO;
    let mut geometric_time = Duration::ZERO;
    let mut raster_time = Duration::ZERO;
    let mut cache_hits = 0;
    let mut diagnostics = Vec::new();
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

    // Raster work is intentionally lazy: topology and geometric gates are much
    // cheaper, and retained paths should not pay for a render they cannot use.
    let mut current_render = None;
    let mut current_global = None;

    let scene_units_per_px = ((document.view_box.width / width as f64)
        + (document.view_box.height / height as f64))
        * 0.5;
    let fit_config = CurveFitConfig {
        target_rms: config.target_rms_px * scene_units_per_px,
        max_error: config.max_error_px * scene_units_per_px,
        line_error: config.line_error_px * scene_units_per_px,
        corner_angle_radians: config.corner_angle_degrees.to_radians(),
        maximum_tangent_deviation: config.maximum_tangent_deviation_degrees.to_radians(),
    };

    for shape_index in 0..document.shapes.len() {
        let shape = document.shapes[shape_index].clone();
        let Geometry::Path(original_path) = &shape.geometry else {
            continue;
        };
        let before = complexity(original_path);
        if path_analyses >= max_path_analyses {
            diagnostics.push(build_diagnostic(
                &shape,
                "retained",
                "Retained: deterministic simplification work budget exhausted",
                before,
                before,
                true,
                None,
                None,
                Vec::new(),
                original_path.to_path_data(6),
                None,
            ));
            continue;
        }
        path_analyses += 1;
        let cache_key = digest(
            format!(
                "{source_id}|{:?}|{:?}|{:?}",
                original_path, shape.fill.rule, config
            )
            .as_bytes(),
        );
        let (analysis, hit) = cached_analysis(&cache_key, || {
            analyze_candidate(
                original_path,
                shape.fill.rule,
                fit_config,
                config,
                scene_units_per_px,
            )
        });
        cache_hits += usize::from(hit);
        topology_time += analysis.topology_time;
        fitting_time += analysis.fitting_time;
        geometric_time += analysis.geometric_time;
        let original_data = original_path.to_path_data(6);

        let Some(candidate_path) = analysis.candidate.clone() else {
            diagnostics.push(build_diagnostic(
                &shape,
                "retained",
                &analysis.reason,
                before,
                before,
                analysis.topology_unchanged,
                None,
                None,
                analysis.subpaths,
                original_data,
                None,
            ));
            continue;
        };
        let after = complexity(&candidate_path);
        let mut candidate_shape = shape.clone();
        candidate_shape.geometry = Geometry::Path(candidate_path.clone());
        let mut candidate_document = document.clone();
        candidate_document.shapes[shape_index] = candidate_shape.clone();
        let candidate_svg = candidate_document.to_svg(SvgSerializationOptions::default());

        let validation_started = Instant::now();
        if current_render.is_none() {
            let rendered = render_svg(
                &document.to_svg(SvgSerializationOptions::default()),
                width,
                height,
            )?;
            let fidelity =
                compare_rgba(source, &rendered.pixels, width, height, weights)?.raster_fidelity;
            current_render = Some(rendered);
            current_global = Some(fidelity);
        }
        let original_render = current_render
            .as_ref()
            .expect("baseline render is initialized before candidate validation");
        let original_global =
            current_global.expect("baseline fidelity is initialized before candidate validation");
        let candidate_render = render_svg(&candidate_svg, width, height)?;
        let affected = union_bounds(shape_bounds(&shape), shape_bounds(&candidate_shape))
            .map(|bounds| bounds.expanded(config.safety_margin_px * scene_units_per_px));
        let local = if let Some(bounds) =
            affected.and_then(|bounds| crop_region(document, bounds, width, height))
        {
            let source_crop = extract_crop(source, width, bounds);
            let original_crop = extract_crop(&original_render.pixels, width, bounds);
            let candidate_crop = extract_crop(&candidate_render.pixels, width, bounds);
            let original_fidelity = compare_rgba(
                &source_crop,
                &original_crop,
                bounds.width,
                bounds.height,
                weights,
            )?
            .raster_fidelity;
            let candidate_fidelity = compare_rgba(
                &source_crop,
                &candidate_crop,
                bounds.width,
                bounds.height,
                weights,
            )?
            .raster_fidelity;
            Some((original_fidelity, candidate_fidelity))
        } else {
            None
        };
        let global =
            compare_rgba(source, &candidate_render.pixels, width, height, weights)?.raster_fidelity;
        raster_time += validation_started.elapsed();
        let local_loss = local.map_or(f64::INFINITY, |(original, candidate)| original - candidate);
        let global_loss = original_global - global;

        if local_loss <= config.maximum_local_fidelity_loss
            && global_loss <= config.maximum_global_fidelity_loss
        {
            document.shapes[shape_index] = candidate_shape;
            document.shapes[shape_index].metadata.source = "bezier-simplification".into();
            current_render = Some(candidate_render);
            current_global = Some(global);
            diagnostics.push(build_diagnostic(&shape, "accepted", &format!("Accepted: topology unchanged, {:.1}% node reduction, max local fidelity loss {:.4}%", reduction(before.anchors, after.anchors) * 100.0, local_loss), before, after, true, local.map(|(original,candidate)|candidate-original), Some(-global_loss), analysis.subpaths, original_data, Some(candidate_path)));
        } else {
            let reason = if local_loss > config.maximum_local_fidelity_loss {
                format!(
                    "Rejected: local fidelity loss {:.4}% exceeds {:.4}%",
                    local_loss, config.maximum_local_fidelity_loss
                )
            } else {
                format!(
                    "Rejected: global fidelity loss {:.4}% exceeds {:.4}%",
                    global_loss, config.maximum_global_fidelity_loss
                )
            };
            diagnostics.push(build_diagnostic(
                &shape,
                "rejected",
                &reason,
                before,
                before,
                true,
                local.map(|(original, candidate)| candidate - original),
                Some(-global_loss),
                analysis.subpaths,
                original_data,
                Some(candidate_path),
            ));
        }
    }
    let after_stats = document.statistics();
    Ok(SimplificationSummary {
        topology_analysis_time_ms: topology_time.as_secs_f64() * 1000.0,
        fitting_time_ms: fitting_time.as_secs_f64() * 1000.0,
        geometric_checks_time_ms: geometric_time.as_secs_f64() * 1000.0,
        raster_validation_time_ms: raster_time.as_secs_f64() * 1000.0,
        cache_hits,
        paths_evaluated: diagnostics.len(),
        paths_simplified: diagnostics
            .iter()
            .filter(|item| item.status == "accepted")
            .count(),
        before_nodes: before_stats.node_count,
        after_nodes: after_stats.node_count,
        before_commands: before_stats.path_command_count,
        after_commands: after_stats.path_command_count,
        diagnostics,
    })
}

fn analyze_candidate(
    path: &PathGeometry,
    fill_rule: crate::svg::scene::FillRule,
    fit_config: CurveFitConfig,
    config: BezierSimplificationConfig,
    scene_units_per_px: f64,
) -> CachedAnalysis {
    let topology_started = Instant::now();
    let original_topology = analyze(path, fill_rule, fit_config.target_rms * 0.3);
    let topology_time = topology_started.elapsed();
    if original_topology
        .contours
        .iter()
        .any(|contour| contour.self_intersecting)
    {
        return no_candidate("Skipped: probable self-intersection", topology_time);
    }
    if original_topology.subpaths.len() > 1
        && original_topology
            .contours
            .iter()
            .any(|contour| contour.closed && contour.role == SubpathRole::Unknown)
    {
        return no_candidate("Skipped: unknown compound topology", topology_time);
    }
    if original_topology
        .minimum_contour_gap
        .is_some_and(|gap| gap / scene_units_per_px < config.thin_feature_px)
    {
        return no_candidate(
            "Skipped: thin inter-contour feature is below the protected width",
            topology_time,
        );
    }

    let fitting_started = Instant::now();
    let mut commands = Vec::new();
    let mut decisions = Vec::new();
    let mut changed = false;
    for (index, subpath) in original_topology.subpaths.iter().enumerate() {
        let subpath_path = PathGeometry {
            commands: subpath.commands.clone(),
        };
        let before = complexity(&subpath_path);
        if config.fast && before.cubics + before.quadratics > 6 {
            commands.extend(subpath.commands.clone());
            decisions.push(subpath_decision(
                index,
                subpath.role,
                "retained",
                before.anchors,
                before.anchors,
                None,
                0,
                "Fast mode skips non-obvious curve fitting",
            ));
            continue;
        }
        let Some(candidate) = simplify_subpath(&subpath_path, subpath.closed, fit_config) else {
            commands.extend(subpath.commands.clone());
            decisions.push(subpath_decision(
                index,
                subpath.role,
                "retained",
                before.anchors,
                before.anchors,
                None,
                0,
                "Geometric fit or cusp/tangent gate failed",
            ));
            continue;
        };
        let after = complexity(&PathGeometry {
            commands: candidate.commands.clone(),
        });
        let gain = combined_reduction(before, after);
        let diagnostic_metrics = FitMetrics {
            rms: candidate.metrics.rms / scene_units_per_px,
            max_error: candidate.metrics.max_error / scene_units_per_px,
            maximum_tangent_deviation: candidate.metrics.maximum_tangent_deviation,
            added_inflections: candidate.metrics.added_inflections,
        };
        if gain < config.minimum_complexity_gain {
            commands.extend(subpath.commands.clone());
            decisions.push(subpath_decision(
                index,
                subpath.role,
                "retained",
                before.anchors,
                before.anchors,
                Some(diagnostic_metrics),
                candidate.protected_corners,
                "Complexity gain below configured minimum",
            ));
            continue;
        }
        changed = true;
        commands.extend(candidate.commands.clone());
        decisions.push(subpath_decision(
            index,
            subpath.role,
            "simplified",
            before.anchors,
            after.anchors,
            Some(diagnostic_metrics),
            candidate.protected_corners,
            "Passed geometric fitting gates",
        ));
    }
    let fitting_time = fitting_started.elapsed();
    if !changed {
        return CachedAnalysis {
            candidate: None,
            subpaths: decisions,
            topology_unchanged: true,
            reason: "Retained: no subpath produced a worthwhile safe fit".into(),
            fitting_time,
            topology_time,
            geometric_time: Duration::ZERO,
        };
    }

    let geometric_started = Instant::now();
    let candidate = PathGeometry { commands };
    let candidate_topology = analyze(&candidate, fill_rule, fit_config.target_rms * 0.3);
    let topology_unchanged = equivalent(&original_topology, &candidate_topology);
    let gap_safe = match (
        original_topology.minimum_contour_gap,
        candidate_topology.minimum_contour_gap,
    ) {
        (Some(original), Some(candidate)) => {
            candidate + fit_config.max_error
                >= original.min(config.thin_feature_px * scene_units_per_px)
        }
        (None, None) => true,
        _ => false,
    };
    let geometric_time = geometric_started.elapsed();
    if !topology_unchanged {
        return CachedAnalysis {
            candidate: None,
            subpaths: decisions,
            topology_unchanged: false,
            reason: "Rejected: contour hierarchy, winding, closure, or fill topology changed"
                .into(),
            fitting_time,
            topology_time,
            geometric_time,
        };
    }
    if !gap_safe {
        return CachedAnalysis {
            candidate: None,
            subpaths: decisions,
            topology_unchanged: true,
            reason: "Rejected: simplification reduced a protected thin gap".into(),
            fitting_time,
            topology_time,
            geometric_time,
        };
    }
    CachedAnalysis {
        candidate: Some(candidate),
        subpaths: decisions,
        topology_unchanged: true,
        reason: "Passed topology and geometric pre-gates".into(),
        fitting_time,
        topology_time,
        geometric_time,
    }
}

fn no_candidate(reason: &str, topology_time: Duration) -> CachedAnalysis {
    CachedAnalysis {
        candidate: None,
        subpaths: Vec::new(),
        topology_unchanged: false,
        reason: reason.into(),
        fitting_time: Duration::ZERO,
        topology_time,
        geometric_time: Duration::ZERO,
    }
}
fn combined_reduction(before: PathComplexity, after: PathComplexity) -> f64 {
    reduction(
        before.anchors + before.commands,
        after.anchors + after.commands,
    )
}
fn reduction(before: usize, after: usize) -> f64 {
    if before == 0 {
        0.0
    } else {
        before.saturating_sub(after) as f64 / before as f64
    }
}
fn subpath_decision(
    index: usize,
    role: SubpathRole,
    status: &str,
    before: usize,
    after: usize,
    metrics: Option<FitMetrics>,
    corners: usize,
    reason: &str,
) -> SubpathDecision {
    SubpathDecision {
        index,
        role: format!("{role:?}"),
        status: status.into(),
        before_anchors: before,
        after_anchors: after,
        fit_rms_px: metrics.map(|m| m.rms),
        max_error_px: metrics.map(|m| m.max_error),
        protected_corners: corners,
        reason: reason.into(),
    }
}

#[allow(clippy::too_many_arguments)]
fn build_diagnostic(
    shape: &VectorShape,
    status: &str,
    reason: &str,
    before: PathComplexity,
    after: PathComplexity,
    topology_unchanged: bool,
    local: Option<f64>,
    global: Option<f64>,
    subpaths: Vec<SubpathDecision>,
    original_data: String,
    candidate: Option<PathGeometry>,
) -> PathSimplificationDiagnostic {
    let simplified_path_data = candidate.as_ref().map(|path| path.to_path_data(6));
    let (anchors, control_handles) = candidate.as_ref().map(overlay_geometry).unwrap_or_default();
    PathSimplificationDiagnostic {
        shape_id: shape.id.clone(),
        status: status.into(),
        reason: reason.into(),
        before,
        after,
        node_reduction: reduction(before.anchors, after.anchors),
        command_reduction: reduction(before.commands, after.commands),
        topology_unchanged,
        local_fidelity_delta: local,
        global_fidelity_delta: global,
        bounds: shape_bounds(shape),
        subpaths,
        original_path_data: original_data,
        simplified_path_data,
        transform: [
            shape.transform.a,
            shape.transform.b,
            shape.transform.c,
            shape.transform.d,
            shape.transform.e,
            shape.transform.f,
        ],
        anchors,
        control_handles,
    }
}
fn overlay_geometry(path: &PathGeometry) -> (Vec<Point>, Vec<ControlHandle>) {
    let mut anchors = Vec::new();
    let mut handles = Vec::new();
    let mut current = Point { x: 0.0, y: 0.0 };
    for command in &path.commands {
        match command {
            PathCommand::MoveTo(point) | PathCommand::LineTo(point) => {
                anchors.push(*point);
                current = *point
            }
            PathCommand::CubicBezier {
                control1,
                control2,
                to,
            } => {
                handles.push(ControlHandle {
                    anchor: current,
                    control: *control1,
                });
                handles.push(ControlHandle {
                    anchor: *to,
                    control: *control2,
                });
                anchors.push(*to);
                current = *to
            }
            PathCommand::QuadraticBezier { control, to } => {
                handles.push(ControlHandle {
                    anchor: current,
                    control: *control,
                });
                anchors.push(*to);
                current = *to
            }
            PathCommand::Arc { to, .. } => {
                anchors.push(*to);
                current = *to
            }
            PathCommand::ClosePath => {}
        }
    }
    (anchors, handles)
}

fn cached_analysis(key: &str, compute: impl FnOnce() -> CachedAnalysis) -> (CachedAnalysis, bool) {
    let cache = CACHE.get_or_init(|| Mutex::new(VecDeque::new()));
    if let Ok(mut entries) = cache.lock() {
        if let Some(index) = entries.iter().position(|(entry, _)| entry == key) {
            let entry = entries.remove(index).unwrap();
            let result = entry.1.clone();
            entries.push_front(entry);
            return (result, true);
        }
    }
    let result = compute();
    if let Ok(mut entries) = cache.lock() {
        entries.push_front((key.into(), result.clone()));
        while entries.len() > CACHE_LIMIT {
            entries.pop_back();
        }
    }
    (result, false)
}
fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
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
fn extract_crop(source: &[u8], source_width: u32, crop: PixelCrop) -> Vec<u8> {
    let mut output = Vec::with_capacity(crop.width as usize * crop.height as usize * 4);
    for y in crop.y..crop.y + crop.height {
        let start = ((y * source_width + crop.x) * 4) as usize;
        output.extend_from_slice(&source[start..start + crop.width as usize * 4]);
    }
    output
}
fn union_bounds(a: Option<Bounds>, b: Option<Bounds>) -> Option<Bounds> {
    match (a, b) {
        (Some(a), Some(b)) => {
            let x = a.x.min(b.x);
            let y = a.y.min(b.y);
            let right = (a.x + a.width).max(b.x + b.width);
            let bottom = (a.y + a.height).max(b.y + b.height);
            Some(Bounds {
                x,
                y,
                width: right - x,
                height: bottom - y,
            })
        }
        (Some(value), None) | (None, Some(value)) => Some(value),
        (None, None) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::svg::scene::{FillRule, VectorDocument};
    #[test]
    fn simplification_preserves_evenodd_fill_rule_and_holes() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><path fill="black" fill-rule="evenodd" d="M5 5C35 5 65 5 95 5C95 35 95 65 95 95C65 95 35 95 5 95C5 65 5 35 5 5Z M35 35C45 35 55 35 65 35C65 45 65 55 65 65C55 65 45 65 35 65C35 55 35 45 35 35Z"/></svg>"#;
        let mut document = VectorDocument::from_svg(svg).unwrap();
        let source = render_svg(svg, 100, 100).unwrap();
        let summary = simplify_paths(
            &mut document,
            &source.pixels,
            100,
            100,
            BezierSimplificationConfig::for_mode(&ProcessingMode::Balanced),
        )
        .unwrap();
        assert_eq!(document.shapes[0].fill.rule, FillRule::EvenOdd);
        let Geometry::Path(path) = &document.shapes[0].geometry else {
            panic!()
        };
        let topology = analyze(path, FillRule::EvenOdd, 0.1);
        assert_eq!(topology.holes, 1);
        assert!(summary.diagnostics[0].topology_unchanged);
    }
    #[test]
    fn thin_compound_feature_is_rejected_before_raster_candidate() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><path fill="black" fill-rule="evenodd" d="M0 0H100V100H0Z M1 1H99V99H1Z"/></svg>"#;
        let mut document = VectorDocument::from_svg(svg).unwrap();
        let source = render_svg(svg, 100, 100).unwrap();
        let summary = simplify_paths(
            &mut document,
            &source.pixels,
            100,
            100,
            BezierSimplificationConfig::for_mode(&ProcessingMode::Balanced),
        )
        .unwrap();
        assert_eq!(summary.paths_simplified, 0);
        assert!(summary.diagnostics[0].reason.contains("thin"));
        assert_eq!(summary.raster_validation_time_ms, 0.0);
    }
    #[test]
    fn self_intersecting_path_is_skipped() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><path fill="black" fill-rule="evenodd" d="M10 10L90 90L10 90L90 10Z"/></svg>"#;
        let mut document = VectorDocument::from_svg(svg).unwrap();
        let source = render_svg(svg, 100, 100).unwrap();
        let summary = simplify_paths(
            &mut document,
            &source.pixels,
            100,
            100,
            BezierSimplificationConfig::for_mode(&ProcessingMode::Balanced),
        )
        .unwrap();
        assert_eq!(summary.paths_simplified, 0);
        assert!(summary.diagnostics[0].reason.contains("self-intersection"));
        assert_eq!(summary.raster_validation_time_ms, 0.0);
    }
    #[test]
    fn accepted_cleanup_reduces_nodes_preserves_transform_and_is_cached() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128"><path transform="translate(4 3)" fill="#2455aa" d="M10 10C16 10 24 10 30 10C36 10 44 10 50 10C56 10 64 10 70 10C70 16 70 24 70 30C70 36 70 44 70 50C70 56 70 64 70 70C64 70 56 70 50 70C44 70 36 70 30 70C24 70 16 70 10 70C10 64 10 56 10 50C10 44 10 36 10 30C10 24 10 16 10 10Z"/></svg>"##;
        let original = VectorDocument::from_svg(svg).unwrap();
        let source = render_svg(svg, 128, 128).unwrap();
        let mut first = original.clone();
        let summary = simplify_paths(
            &mut first,
            &source.pixels,
            128,
            128,
            BezierSimplificationConfig::for_mode(&ProcessingMode::Balanced),
        )
        .unwrap();
        assert_eq!(summary.paths_simplified, 1);
        assert!(summary.after_nodes < summary.before_nodes);
        assert_eq!(first.shapes[0].transform, original.shapes[0].transform);
        let Geometry::Path(first_path) = &first.shapes[0].geometry else {
            panic!()
        };
        assert_eq!(
            analyze(first_path, FillRule::NonZero, 0.1).contours[0].orientation,
            analyze(
                match &original.shapes[0].geometry {
                    Geometry::Path(path) => path,
                    _ => panic!(),
                },
                FillRule::NonZero,
                0.1
            )
            .contours[0]
                .orientation
        );
        let mut second = original;
        let second_summary = simplify_paths(
            &mut second,
            &source.pixels,
            128,
            128,
            BezierSimplificationConfig::for_mode(&ProcessingMode::Balanced),
        )
        .unwrap();
        assert!(second_summary.cache_hits > 0);
        assert_eq!(
            first.to_svg(SvgSerializationOptions::default()),
            second.to_svg(SvgSerializationOptions::default())
        );
    }
    #[test]
    fn raster_gate_can_reject_an_otherwise_geometric_candidate() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128"><path fill="#2455aa" d="M10 10C16 10 24 10 30 10C36 10 44 10 50 10C56 10 64 10 70 10C70 16 70 24 70 30C70 36 70 44 70 50C70 56 70 64 70 70C64 70 56 70 50 70C44 70 36 70 30 70C24 70 16 70 10 70C10 64 10 56 10 50C10 44 10 36 10 30C10 24 10 16 10 10Z"/></svg>"##;
        let mut document = VectorDocument::from_svg(svg).unwrap();
        let source = render_svg(svg, 128, 128).unwrap();
        let mut config = BezierSimplificationConfig::for_mode(&ProcessingMode::Balanced);
        config.maximum_local_fidelity_loss = -0.001;
        let summary = simplify_paths(&mut document, &source.pixels, 128, 128, config).unwrap();
        assert_eq!(summary.paths_simplified, 0);
        assert_eq!(summary.diagnostics[0].status, "rejected");
    }
}
