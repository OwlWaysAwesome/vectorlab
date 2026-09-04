use serde::Serialize;

use crate::{
    semantic::{
        fit::{detect_candidates, CandidateKind, GeometryCandidate},
        sampling::{sample_path, Bounds},
    },
    simplify::topology::{analyze, SubpathRole},
    svg::scene::{
        Geometry, Paint, PathGeometry, Point, Stroke, StrokeLineCap, StrokeLineJoin, Transform,
        VectorShape,
    },
};

#[derive(Clone, Copy, Debug)]
pub struct StrokeConfig {
    pub fit_tolerance_px: f64,
    pub maximum_width_variation: f64,
    pub maximum_center_offset_px: f64,
    pub minimum_confidence: f64,
    pub minimum_complexity_gain: f64,
    pub maximum_thin_bar_width_px: f64,
    pub minimum_thin_bar_aspect: f64,
    pub samples: usize,
    pub obvious_primitives_only: bool,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WidthStatistics {
    pub mean: f64,
    pub median: f64,
    pub standard_deviation: f64,
    pub minimum: f64,
    pub maximum: f64,
    pub relative_variation: f64,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CorrespondenceSample {
    pub outer: Point,
    pub inner: Point,
    pub center: Point,
    pub width: f64,
}

#[derive(Clone, Debug)]
pub struct StrokeCandidate {
    pub geometry: Geometry,
    pub stroke: Stroke,
    pub width: WidthStatistics,
    pub confidence: f64,
    pub fit_error_px: f64,
    pub kind: &'static str,
    pub cap: StrokeLineCap,
    pub join: StrokeLineJoin,
    pub correspondences: Vec<CorrespondenceSample>,
}

pub fn infer_candidate(
    shape: &VectorShape,
    scene_units_per_px: f64,
    config: StrokeConfig,
) -> Option<StrokeCandidate> {
    if shape.stroke.is_some()
        || shape.fill.paint == Paint::None
        || !uniform_transform(shape.transform, 0.025)
    {
        return None;
    }
    match &shape.geometry {
        Geometry::Path(path) => infer_closed_pair(shape, path, scene_units_per_px, config)
            .or_else(|| infer_outline_bar(shape, path, scene_units_per_px, config)),
        Geometry::Rect { .. } | Geometry::RoundedRect { .. } => {
            infer_thin_bar(shape, scene_units_per_px, config)
        }
        _ => None,
    }
}

fn infer_closed_pair(
    shape: &VectorShape,
    path: &PathGeometry,
    scene_units_per_px: f64,
    config: StrokeConfig,
) -> Option<StrokeCandidate> {
    let tolerance = config.fit_tolerance_px * scene_units_per_px;
    let topology = analyze(path, shape.fill.rule, tolerance * 0.35);
    if topology.subpaths.len() != 2
        || topology
            .contours
            .iter()
            .any(|contour| contour.self_intersecting)
    {
        return None;
    }
    let outer_index = topology
        .contours
        .iter()
        .position(|contour| contour.role == SubpathRole::Outer)?;
    let hole_index = topology
        .contours
        .iter()
        .position(|contour| contour.role == SubpathRole::Hole)?;
    if topology.contours[hole_index].parent != Some(outer_index) {
        return None;
    }
    let outer_path = PathGeometry {
        commands: topology.subpaths[outer_index].commands.clone(),
    };
    let inner_path = PathGeometry {
        commands: topology.subpaths[hole_index].commands.clone(),
    };
    let outer_sampled = sample_path(&outer_path, tolerance * 0.35);
    let inner_sampled = sample_path(&inner_path, tolerance * 0.35);
    let outer_candidates = detect_candidates(
        &outer_sampled,
        Transform::IDENTITY,
        tolerance,
        config.obvious_primitives_only,
    );
    let inner_candidates = detect_candidates(
        &inner_sampled,
        Transform::IDENTITY,
        tolerance,
        config.obvious_primitives_only,
    );
    let kinds = [
        CandidateKind::Circle,
        CandidateKind::Ellipse,
        CandidateKind::RoundedRect,
        CandidateKind::Rect,
    ];
    for kind in kinds {
        let Some(outer) = best(&outer_candidates, kind) else {
            continue;
        };
        let Some(inner) = best_optional(&inner_candidates, kind) else {
            continue;
        };
        if outer.confidence.min(inner.confidence)
            < (if kind == CandidateKind::RoundedRect {
                0.40
            } else {
                0.50
            })
        {
            continue;
        }
        if let Some(candidate) = pair_primitives(shape, outer, inner, scene_units_per_px, config) {
            return Some(candidate);
        }
    }
    infer_axis_aligned_rounded_pair(
        shape,
        &topology.contours[outer_index].samples,
        &topology.contours[hole_index].samples,
        scene_units_per_px,
        config,
    )
}

fn infer_axis_aligned_rounded_pair(
    shape: &VectorShape,
    outer: &[Point],
    inner: &[Point],
    scene_units_per_px: f64,
    config: StrokeConfig,
) -> Option<StrokeCandidate> {
    if outer.len() < 12 || inner.len() < 12 {
        return None;
    }
    let outer_bounds = Bounds::from_points(outer)?;
    let inner_bounds = Bounds::from_points(inner)?;
    let offsets = [
        inner_bounds.x - outer_bounds.x,
        inner_bounds.y - outer_bounds.y,
        outer_bounds.x + outer_bounds.width - inner_bounds.x - inner_bounds.width,
        outer_bounds.y + outer_bounds.height - inner_bounds.y - inner_bounds.height,
    ];
    let width = width_stats(&offsets, scene_units_per_px)?;
    if width.relative_variation > config.maximum_width_variation {
        return None;
    }
    let width_scene = width.mean * scene_units_per_px;
    let outer_radius = corner_radius_from_top(
        outer,
        outer_bounds,
        config.fit_tolerance_px * scene_units_per_px * 1.5,
    )?;
    let inner_radius = corner_radius_from_top(
        inner,
        inner_bounds,
        config.fit_tolerance_px * scene_units_per_px * 1.5,
    )?;
    if (outer_radius - inner_radius - width_scene).abs() / width_scene.max(1e-9)
        > config.maximum_width_variation * 2.0
        || inner_radius <= width_scene * 0.75
    {
        return None;
    }
    let radius = (outer_radius + inner_radius) * 0.5;
    let geometry = Geometry::RoundedRect {
        x: outer_bounds.x + width_scene * 0.5,
        y: outer_bounds.y + width_scene * 0.5,
        width: outer_bounds.width - width_scene,
        height: outer_bounds.height - width_scene,
        rx: radius,
        ry: radius,
    };
    let confidence = (0.96 - width.relative_variation * 1.5).clamp(0.0, 1.0);
    if confidence < config.minimum_confidence {
        return None;
    }
    let mut stroke = Stroke::solid(shape.fill.paint.clone(), width_scene);
    stroke.opacity = shape.fill.opacity;
    stroke.line_join = StrokeLineJoin::Round;
    Some(StrokeCandidate {
        geometry,
        stroke,
        width,
        confidence,
        fit_error_px: config.fit_tolerance_px * 0.75,
        kind: "RoundedRectStroke",
        cap: StrokeLineCap::Butt,
        join: StrokeLineJoin::Round,
        correspondences: Vec::new(),
    })
}

fn corner_radius_from_top(points: &[Point], bounds: Bounds, tolerance: f64) -> Option<f64> {
    let mut top: Vec<f64> = points
        .iter()
        .filter(|point| point.y <= bounds.y + tolerance)
        .map(|point| point.x)
        .collect();
    if top.len() < 2 {
        return None;
    }
    top.sort_by(f64::total_cmp);
    let left = top[top.len() / 5];
    let right = top[top.len() - 1 - top.len() / 5];
    Some(((left - bounds.x) + (bounds.x + bounds.width - right)) * 0.5)
}

fn pair_primitives(
    shape: &VectorShape,
    outer: &GeometryCandidate,
    inner: &GeometryCandidate,
    scene_units_per_px: f64,
    config: StrokeConfig,
) -> Option<StrokeCandidate> {
    let mut widths = Vec::new();
    let (geometry, kind, cap, join) = match (&outer.geometry, &inner.geometry) {
        (
            Geometry::Circle {
                cx: ox,
                cy: oy,
                radius: or,
            },
            Geometry::Circle {
                cx: ix,
                cy: iy,
                radius: ir,
            },
        ) => {
            let offset = Point {
                x: ox - ix,
                y: oy - iy,
            }
            .x
            .hypot(oy - iy)
                / scene_units_per_px;
            if offset > config.maximum_center_offset_px || or <= ir {
                return None;
            }
            widths.resize(config.samples, or - ir);
            (
                Geometry::Circle {
                    cx: (ox + ix) * 0.5,
                    cy: (oy + iy) * 0.5,
                    radius: (or + ir) * 0.5,
                },
                "CircleStroke",
                StrokeLineCap::Butt,
                StrokeLineJoin::Round,
            )
        }
        (
            Geometry::Ellipse {
                cx: ox,
                cy: oy,
                rx: orx,
                ry: ory,
            },
            Geometry::Ellipse {
                cx: ix,
                cy: iy,
                rx: irx,
                ry: iry,
            },
        ) => {
            let offset = (ox - ix).hypot(oy - iy) / scene_units_per_px;
            let wx = orx - irx;
            let wy = ory - iry;
            if offset > config.maximum_center_offset_px || wx <= 0.0 || wy <= 0.0 {
                return None;
            }
            for index in 0..config.samples {
                let angle = std::f64::consts::TAU * index as f64 / config.samples as f64;
                let c = angle.cos();
                let s = angle.sin();
                let ro = 1.0 / ((c / orx).powi(2) + (s / ory).powi(2)).sqrt();
                let ri = 1.0 / ((c / irx).powi(2) + (s / iry).powi(2)).sqrt();
                widths.push(ro - ri);
            }
            (
                Geometry::Ellipse {
                    cx: (ox + ix) * 0.5,
                    cy: (oy + iy) * 0.5,
                    rx: (orx + irx) * 0.5,
                    ry: (ory + iry) * 0.5,
                },
                "EllipseStroke",
                StrokeLineCap::Butt,
                StrokeLineJoin::Round,
            )
        }
        (
            Geometry::Rect {
                x: ox,
                y: oy,
                width: ow,
                height: oh,
            },
            Geometry::Rect {
                x: ix,
                y: iy,
                width: iw,
                height: ih,
            },
        ) => {
            widths.extend([
                ix - ox,
                iy - oy,
                (ox + ow) - (ix + iw),
                (oy + oh) - (iy + ih),
            ]);
            let mean = widths.iter().sum::<f64>() / 4.0;
            if mean <= 0.0 {
                return None;
            }
            (
                Geometry::Rect {
                    x: ox + mean * 0.5,
                    y: oy + mean * 0.5,
                    width: ow - mean,
                    height: oh - mean,
                },
                "RectStroke",
                StrokeLineCap::Butt,
                StrokeLineJoin::Miter,
            )
        }
        (
            Geometry::RoundedRect {
                x: ox,
                y: oy,
                width: ow,
                height: oh,
                rx: _orx,
                ry: _ory,
            },
            Geometry::RoundedRect {
                x: ix,
                y: iy,
                width: iw,
                height: ih,
                rx: irx,
                ry: iry,
            },
        ) => {
            widths.extend([
                ix - ox,
                iy - oy,
                (ox + ow) - (ix + iw),
                (oy + oh) - (iy + ih),
            ]);
            let mean = widths.iter().sum::<f64>() / widths.len() as f64;
            if mean <= 0.0 {
                return None;
            }
            let stable_width = (mean / scene_units_per_px).floor().max(1.0) * scene_units_per_px;
            (
                Geometry::RoundedRect {
                    x: ix - stable_width * 0.5,
                    y: iy - stable_width * 0.5,
                    width: iw + stable_width,
                    height: ih + stable_width,
                    rx: irx + stable_width * 0.5,
                    ry: iry + stable_width * 0.5,
                },
                "RoundedRectStroke",
                StrokeLineCap::Butt,
                StrokeLineJoin::Round,
            )
        }
        _ => return None,
    };
    let width = width_stats(&widths, scene_units_per_px)?;
    if width.relative_variation > config.maximum_width_variation {
        return None;
    }
    let fit_error_px = outer.max_error.max(inner.max_error) / scene_units_per_px;
    let fit_limit = if outer.kind == CandidateKind::RoundedRect {
        config.fit_tolerance_px * 1.35
    } else {
        config.fit_tolerance_px
    };
    if fit_error_px > fit_limit {
        return None;
    }
    let width_confidence =
        (1.0 - width.relative_variation / config.maximum_width_variation.max(1e-9)).clamp(0.0, 1.0);
    let residual_confidence =
        (1.0 - fit_error_px / config.fit_tolerance_px.max(1e-9) * 0.35).clamp(0.0, 1.0);
    let confidence = if outer.kind == CandidateKind::RoundedRect {
        (0.97 - width.relative_variation * 1.5 - fit_error_px / fit_limit.max(1e-9) * 0.08)
            .clamp(0.0, 1.0)
    } else {
        width_confidence * 0.60
            + residual_confidence * 0.30
            + outer.confidence.min(inner.confidence) * 0.10
    };
    if confidence < config.minimum_confidence {
        return None;
    }
    let width_scene = if kind == "RoundedRectStroke" {
        width.mean.floor().max(1.0) * scene_units_per_px
    } else {
        width.mean * scene_units_per_px
    };
    let mut stroke = Stroke::solid(shape.fill.paint.clone(), width_scene);
    stroke.opacity = shape.fill.opacity;
    stroke.line_cap = cap;
    stroke.line_join = join;
    let correspondences = primitive_correspondences(&geometry, width_scene, config.samples.min(32));
    Some(StrokeCandidate {
        geometry,
        stroke,
        width,
        confidence,
        fit_error_px,
        kind,
        cap,
        join,
        correspondences,
    })
}

fn infer_thin_bar(
    shape: &VectorShape,
    scene_units_per_px: f64,
    config: StrokeConfig,
) -> Option<StrokeCandidate> {
    let (x, y, width, height, roundness) = match shape.geometry {
        Geometry::Rect {
            x,
            y,
            width,
            height,
        } => (x, y, width, height, None),
        Geometry::RoundedRect {
            x,
            y,
            width,
            height,
            rx,
            ry,
        } => (x, y, width, height, Some((rx, ry))),
        _ => return None,
    };
    let thin = width.min(height);
    let long = width.max(height);
    let thin_px = thin / scene_units_per_px;
    if thin_px > config.maximum_thin_bar_width_px
        || long / thin.max(1e-9) < config.minimum_thin_bar_aspect
    {
        return None;
    }
    let horizontal = width >= height;
    let (cap, inset) = if let Some((rx, ry)) = roundness {
        let radius = if horizontal { ry } else { rx };
        if (radius - thin * 0.5).abs() / thin.max(1e-9) > 0.12 {
            return None;
        }
        (StrokeLineCap::Round, thin * 0.5)
    } else {
        (StrokeLineCap::Butt, 0.0)
    };
    let geometry = if horizontal {
        Geometry::Line {
            from: Point {
                x: x + inset,
                y: y + height * 0.5,
            },
            to: Point {
                x: x + width - inset,
                y: y + height * 0.5,
            },
        }
    } else {
        Geometry::Line {
            from: Point {
                x: x + width * 0.5,
                y: y + inset,
            },
            to: Point {
                x: x + width * 0.5,
                y: y + height - inset,
            },
        }
    };
    let mut stroke = Stroke::solid(shape.fill.paint.clone(), thin);
    stroke.opacity = shape.fill.opacity;
    stroke.line_cap = cap;
    stroke.line_join = StrokeLineJoin::Miter;
    let width = WidthStatistics {
        mean: thin_px,
        median: thin_px,
        standard_deviation: 0.0,
        minimum: thin_px,
        maximum: thin_px,
        relative_variation: 0.0,
    };
    Some(StrokeCandidate {
        geometry,
        stroke,
        width,
        confidence: 0.97,
        fit_error_px: 0.0,
        kind: if cap == StrokeLineCap::Round {
            "RoundCapLine"
        } else {
            "ButtCapLine"
        },
        cap,
        join: StrokeLineJoin::Miter,
        correspondences: Vec::new(),
    })
}

fn infer_outline_bar(
    shape: &VectorShape,
    path: &PathGeometry,
    scene_units_per_px: f64,
    config: StrokeConfig,
) -> Option<StrokeCandidate> {
    let sampled = sample_path(path, config.fit_tolerance_px * scene_units_per_px * 0.35);
    if !sampled.closed || sampled.subpath_count != 1 || sampled.points.len() < 6 {
        return None;
    }
    let center = centroid(&sampled.points);
    let (xx, xy, yy) = covariance(&sampled.points, center);
    let bounds = Bounds::from_points(&sampled.points)?;
    let angle = if bounds.width / bounds.height.max(1e-9) >= config.minimum_thin_bar_aspect {
        0.0
    } else if bounds.height / bounds.width.max(1e-9) >= config.minimum_thin_bar_aspect {
        std::f64::consts::FRAC_PI_2
    } else {
        0.5 * (2.0 * xy).atan2(xx - yy)
    };
    let direction = Point {
        x: angle.cos(),
        y: angle.sin(),
    };
    let normal = Point {
        x: -direction.y,
        y: direction.x,
    };
    let mut min_t = f64::INFINITY;
    let mut max_t = f64::NEG_INFINITY;
    let mut min_n = f64::INFINITY;
    let mut max_n = f64::NEG_INFINITY;
    let mut projected = Vec::with_capacity(sampled.points.len());
    for point in &sampled.points {
        let dx = point.x - center.x;
        let dy = point.y - center.y;
        let along = dx * direction.x + dy * direction.y;
        let across = dx * normal.x + dy * normal.y;
        min_t = min_t.min(along);
        max_t = max_t.max(along);
        min_n = min_n.min(across);
        max_n = max_n.max(across);
        projected.push((along, across));
    }
    let length = max_t - min_t;
    let midpoint = (min_t + max_t) * 0.5;
    let central: Vec<f64> = projected
        .iter()
        .filter(|(along, _)| (*along - midpoint).abs() <= length * 0.25)
        .map(|(_, across)| *across)
        .collect();
    let mut central_sorted = central.clone();
    central_sorted.sort_by(f64::total_cmp);
    let middle = central_sorted.len() / 2;
    let central_min = central_sorted.get(middle / 2).copied().unwrap_or(min_n);
    let central_max = central_sorted
        .get(middle + (central_sorted.len().saturating_sub(middle)) / 2)
        .copied()
        .unwrap_or(max_n);
    let estimated_thickness = if central.len() >= 2 {
        central_max - central_min
    } else {
        max_n - min_n
    };
    // VTracer extrema include anti-alias fringe geometry. Quantizing inward by
    // half a validation pixel estimates the stable interior separation without
    // turning fringe coverage into stroke width.
    let thickness = ((estimated_thickness / scene_units_per_px) * 2.0)
        .floor()
        .max(1.0)
        * 0.5
        * scene_units_per_px;
    let thickness_px = thickness / scene_units_per_px;
    if thickness_px > config.maximum_thin_bar_width_px
        || length / thickness.max(1e-9) < config.minimum_thin_bar_aspect
    {
        return None;
    }
    let cap = if path.node_count() > 6 {
        StrokeLineCap::Round
    } else {
        StrokeLineCap::Butt
    };
    let inset = if cap == StrokeLineCap::Round {
        thickness * 0.5
    } else {
        0.0
    };
    let across_center = if central.len() >= 2 {
        (central_min + central_max) * 0.5
    } else {
        (min_n + max_n) * 0.5
    };
    let base = Point {
        x: center.x + normal.x * across_center,
        y: center.y + normal.y * across_center,
    };
    let geometry = Geometry::Line {
        from: Point {
            x: base.x + direction.x * (min_t + inset),
            y: base.y + direction.y * (min_t + inset),
        },
        to: Point {
            x: base.x + direction.x * (max_t - inset),
            y: base.y + direction.y * (max_t - inset),
        },
    };
    let mut stroke = Stroke::solid(shape.fill.paint.clone(), thickness);
    stroke.opacity = shape.fill.opacity;
    stroke.line_cap = cap;
    let width = WidthStatistics {
        mean: thickness_px,
        median: thickness_px,
        standard_deviation: 0.0,
        minimum: thickness_px,
        maximum: thickness_px,
        relative_variation: 0.0,
    };
    Some(StrokeCandidate {
        geometry,
        stroke,
        width,
        confidence: 0.91,
        fit_error_px: config.fit_tolerance_px * 0.5,
        kind: if cap == StrokeLineCap::Round {
            "RoundCapLine"
        } else {
            "ButtCapLine"
        },
        cap,
        join: StrokeLineJoin::Miter,
        correspondences: Vec::new(),
    })
}

pub fn complexity_gain(shape: &VectorShape, candidate: &StrokeCandidate) -> f64 {
    let before = shape.geometry.node_count() + shape.geometry.path_command_count();
    let after = candidate.geometry.node_count() + candidate.geometry.path_command_count();
    if before == 0 {
        0.0
    } else {
        before.saturating_sub(after) as f64 / before as f64
    }
}

fn best(candidates: &[GeometryCandidate], kind: CandidateKind) -> Option<&GeometryCandidate> {
    candidates
        .iter()
        .filter(|c| c.kind == kind)
        .max_by(|a, b| a.confidence.total_cmp(&b.confidence))
}
fn best_optional(
    candidates: &[GeometryCandidate],
    kind: CandidateKind,
) -> Option<&GeometryCandidate> {
    best(candidates, kind)
}
fn width_stats(values: &[f64], units: f64) -> Option<WidthStatistics> {
    if values.is_empty() {
        return None;
    }
    let mut px: Vec<f64> = values.iter().map(|v| v / units).collect();
    if px.iter().any(|v| !v.is_finite() || *v <= 0.0) {
        return None;
    }
    let mean = px.iter().sum::<f64>() / px.len() as f64;
    let variance = px.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / px.len() as f64;
    px.sort_by(f64::total_cmp);
    Some(WidthStatistics {
        mean,
        median: px[px.len() / 2],
        standard_deviation: variance.sqrt(),
        minimum: px[0],
        maximum: *px.last().unwrap(),
        relative_variation: variance.sqrt() / mean.max(1e-9),
    })
}
fn uniform_transform(t: Transform, tolerance: f64) -> bool {
    let sx = t.a.hypot(t.b);
    let sy = t.c.hypot(t.d);
    sx > 1e-9
        && sy > 1e-9
        && (sx - sy).abs() / sx.max(sy) <= tolerance
        && (t.a * t.c + t.b * t.d).abs() / (sx * sy) <= tolerance
}
fn primitive_correspondences(
    geometry: &Geometry,
    width: f64,
    count: usize,
) -> Vec<CorrespondenceSample> {
    let mut output = Vec::new();
    match geometry {
        Geometry::Circle { cx, cy, radius } => {
            for i in 0..count {
                let a = std::f64::consts::TAU * i as f64 / count as f64;
                let n = Point {
                    x: a.cos(),
                    y: a.sin(),
                };
                let center = Point {
                    x: cx + n.x * radius,
                    y: cy + n.y * radius,
                };
                output.push(CorrespondenceSample {
                    outer: Point {
                        x: center.x + n.x * width * 0.5,
                        y: center.y + n.y * width * 0.5,
                    },
                    inner: Point {
                        x: center.x - n.x * width * 0.5,
                        y: center.y - n.y * width * 0.5,
                    },
                    center,
                    width,
                });
            }
        }
        _ => {}
    }
    output
}

fn centroid(points: &[Point]) -> Point {
    let count = points.len().max(1) as f64;
    Point {
        x: points.iter().map(|point| point.x).sum::<f64>() / count,
        y: points.iter().map(|point| point.y).sum::<f64>() / count,
    }
}

fn covariance(points: &[Point], center: Point) -> (f64, f64, f64) {
    let mut xx = 0.0;
    let mut xy = 0.0;
    let mut yy = 0.0;
    for point in points {
        let x = point.x - center.x;
        let y = point.y - center.y;
        xx += x * x;
        xy += x * y;
        yy += y * y;
    }
    (xx, xy, yy)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::svg::scene::{Fill, FillRule, ShapeMetadata};
    fn shape(geometry: Geometry) -> VectorShape {
        VectorShape {
            id: "test".into(),
            geometry,
            fill: Fill {
                paint: Paint::Color("#111111".into()),
                opacity: 1.0,
                rule: FillRule::NonZero,
            },
            stroke: None,
            opacity: 1.0,
            transform: Transform::IDENTITY,
            z_index: 0,
            metadata: ShapeMetadata {
                source: "test".into(),
                confidence: None,
            },
        }
    }
    fn config() -> StrokeConfig {
        StrokeConfig {
            fit_tolerance_px: 0.8,
            maximum_width_variation: 0.08,
            maximum_center_offset_px: 0.35,
            minimum_confidence: 0.82,
            minimum_complexity_gain: 0.3,
            maximum_thin_bar_width_px: 8.0,
            minimum_thin_bar_aspect: 6.0,
            samples: 64,
            obvious_primitives_only: false,
        }
    }
    #[test]
    fn thin_rect_becomes_butt_cap_line() {
        let candidate = infer_candidate(
            &shape(Geometry::Rect {
                x: 2.0,
                y: 10.0,
                width: 60.0,
                height: 4.0,
            }),
            1.0,
            config(),
        )
        .unwrap();
        assert_eq!(candidate.cap, StrokeLineCap::Butt);
        assert!((candidate.stroke.width - 4.0).abs() < 1e-9);
    }
    #[test]
    fn capsule_becomes_round_cap_line() {
        let candidate = infer_candidate(
            &shape(Geometry::RoundedRect {
                x: 2.0,
                y: 10.0,
                width: 60.0,
                height: 4.0,
                rx: 2.0,
                ry: 2.0,
            }),
            1.0,
            config(),
        )
        .unwrap();
        assert_eq!(candidate.cap, StrokeLineCap::Round);
    }
    #[test]
    fn variable_width_statistics_are_rejected() {
        let stats = width_stats(&[4.0, 4.1, 7.0, 3.8], 1.0).unwrap();
        assert!(stats.relative_variation > config().maximum_width_variation);
    }
    #[test]
    fn non_uniform_transform_is_not_stroke_safe() {
        let mut item = shape(Geometry::Rect {
            x: 0.0,
            y: 0.0,
            width: 60.0,
            height: 4.0,
        });
        item.transform = Transform {
            a: 2.0,
            d: 1.0,
            ..Transform::IDENTITY
        };
        assert!(infer_candidate(&item, 1.0, config()).is_none());
    }
    #[test]
    fn concentric_circle_outline_becomes_closed_stroke() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><path fill="black" fill-rule="evenodd" d="M90 50A40 40 0 1 1 10 50A40 40 0 1 1 90 50Z M82 50A32 32 0 1 0 18 50A32 32 0 1 0 82 50Z"/></svg>"#;
        let document = crate::svg::scene::VectorDocument::from_svg(svg).unwrap();
        let candidate = infer_candidate(&document.shapes[0], 1.0, config()).unwrap();
        assert!(matches!(candidate.geometry, Geometry::Circle { .. }));
        assert!((candidate.stroke.width - 8.0).abs() < 0.2);
        assert!(candidate.width.relative_variation < 0.01);
        assert_eq!(candidate.join, StrokeLineJoin::Round);
    }
    #[test]
    fn matched_rectangle_outline_becomes_miter_joined_stroke() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="80"><path fill="black" fill-rule="evenodd" d="M10 10H90V70H10Z M16 16H84V64H16Z"/></svg>"#;
        let document = crate::svg::scene::VectorDocument::from_svg(svg).unwrap();
        let candidate = infer_candidate(&document.shapes[0], 1.0, config()).unwrap();
        assert!(matches!(candidate.geometry, Geometry::Rect { .. }));
        assert!((candidate.stroke.width - 6.0).abs() < 1e-9);
        assert_eq!(candidate.join, StrokeLineJoin::Miter);
    }
    #[test]
    fn asymmetric_ring_is_not_forced_into_a_stroke() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><path fill="black" fill-rule="evenodd" d="M90 50A40 40 0 1 1 10 50A40 40 0 1 1 90 50Z M76 50A26 18 0 1 0 24 50A26 18 0 1 0 76 50Z"/></svg>"#;
        let document = crate::svg::scene::VectorDocument::from_svg(svg).unwrap();
        assert!(infer_candidate(&document.shapes[0], 1.0, config()).is_none());
    }
    #[test]
    fn traced_round_line_has_an_obvious_centerline() {
        let svg = include_str!("../../../fixtures/references/stroke-line-round-vtracer.svg");
        let document = crate::svg::scene::VectorDocument::from_svg(svg).unwrap();
        assert!(infer_candidate(&document.shapes[0], 1.0, config()).is_some());
    }
    #[test]
    fn traced_circle_has_an_obvious_closed_centerline() {
        let svg = include_str!("../../../fixtures/references/stroke-circle-vtracer.svg");
        let document = crate::svg::scene::VectorDocument::from_svg(svg).unwrap();
        assert!(infer_candidate(&document.shapes[0], 1.0, config()).is_some());
    }
    #[test]
    fn traced_rounded_rect_has_an_obvious_closed_centerline() {
        let svg = include_str!("../../../fixtures/references/stroke-rounded-rect-vtracer.svg");
        let document = crate::svg::scene::VectorDocument::from_svg(svg).unwrap();
        assert!(infer_candidate(&document.shapes[0], 1.0, config()).is_some());
    }
}
