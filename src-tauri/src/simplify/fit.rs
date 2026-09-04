use std::f64::consts::PI;

use serde::Serialize;

use crate::{
    semantic::{
        detect_corners,
        sampling::{distance, sample_path},
    },
    svg::scene::{PathCommand, PathGeometry, Point},
};

#[derive(Clone, Copy, Debug)]
pub struct CurveFitConfig {
    pub target_rms: f64,
    pub max_error: f64,
    pub line_error: f64,
    pub corner_angle_radians: f64,
    pub maximum_tangent_deviation: f64,
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PathComplexity {
    pub subpaths: usize,
    pub anchors: usize,
    pub lines: usize,
    pub cubics: usize,
    pub quadratics: usize,
    pub arcs: usize,
    pub commands: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct FitMetrics {
    pub rms: f64,
    pub max_error: f64,
    pub maximum_tangent_deviation: f64,
    pub added_inflections: usize,
}

#[derive(Clone, Debug)]
pub struct SimplifiedSubpath {
    pub commands: Vec<PathCommand>,
    pub metrics: FitMetrics,
    pub protected_corners: usize,
}

#[derive(Clone, Copy, Debug)]
enum FittedSegment {
    Line(Point),
    Cubic {
        control1: Point,
        control2: Point,
        to: Point,
    },
}

pub fn complexity(path: &PathGeometry) -> PathComplexity {
    let mut result = PathComplexity::default();
    for command in &path.commands {
        match command {
            PathCommand::MoveTo(_) => {
                result.subpaths += 1;
                result.anchors += 1;
            }
            PathCommand::LineTo(_) => {
                result.lines += 1;
                result.anchors += 1;
            }
            PathCommand::CubicBezier { .. } => {
                result.cubics += 1;
                result.anchors += 1;
            }
            PathCommand::QuadraticBezier { .. } => {
                result.quadratics += 1;
                result.anchors += 1;
            }
            PathCommand::Arc { .. } => {
                result.arcs += 1;
                result.anchors += 1;
            }
            PathCommand::ClosePath => {}
        }
    }
    result.commands = path.commands.len();
    result
}

/// Deterministic Schneider-style recursive cubic fitting adapted for VectorLab.
/// Chord-length parameterization is used once per recursion. Intentional corners
/// split the input before fitting, while line-like sections serialize as LineTo.
pub fn simplify_subpath(
    path: &PathGeometry,
    closed: bool,
    config: CurveFitConfig,
) -> Option<SimplifiedSubpath> {
    if path
        .commands
        .iter()
        .any(|command| matches!(command, PathCommand::Arc { .. }))
    {
        return None;
    }
    let sampled = sample_path(path, (config.target_rms * 0.35).max(0.02));
    let mut points = deduplicate(&sampled.points, config.target_rms * 0.03);
    if closed && points.len() > 1 && distance(points[0], *points.last().unwrap()) < 1e-7 {
        points.pop();
    }
    if points.len() < if closed { 6 } else { 3 } {
        return None;
    }
    let corner_indices = protected_corner_indices(&points, closed, config);
    let seam_is_protected_corner = closed && !corner_indices.is_empty();
    let mut segments = Vec::new();
    let start_point;
    if closed {
        let seam = corner_indices
            .first()
            .copied()
            .unwrap_or_else(|| stable_seam(&points));
        let mut rotated = points[seam..].to_vec();
        rotated.extend_from_slice(&points[..=seam]);
        start_point = rotated[0];
        let rotated_corners: Vec<usize> = corner_indices
            .iter()
            .map(|index| {
                if *index >= seam {
                    *index - seam
                } else {
                    points.len() - seam + *index
                }
            })
            .filter(|index| *index > 0 && *index < rotated.len() - 1)
            .collect();
        fit_sections(&rotated, &rotated_corners, config, &mut segments)?;
    } else {
        start_point = points[0];
        let internal: Vec<usize> = corner_indices
            .into_iter()
            .filter(|index| *index > 0 && *index + 1 < points.len())
            .collect();
        fit_sections(&points, &internal, config, &mut segments)?;
    }
    let mut commands = vec![PathCommand::MoveTo(start_point)];
    for segment in segments {
        commands.push(match segment {
            FittedSegment::Line(to) => PathCommand::LineTo(to),
            FittedSegment::Cubic {
                control1,
                control2,
                to,
            } => PathCommand::CubicBezier {
                control1,
                control2,
                to,
            },
        });
    }
    if closed {
        commands.push(PathCommand::ClosePath);
    }
    let candidate = PathGeometry {
        commands: commands.clone(),
    };
    let mut metrics = geometric_metrics(&points, &candidate, closed, config.target_rms * 0.25);
    if seam_is_protected_corner {
        metrics.maximum_tangent_deviation = 0.0;
    }
    if metrics.rms > config.target_rms
        || metrics.max_error > config.max_error
        || metrics.maximum_tangent_deviation > config.maximum_tangent_deviation
        || metrics.added_inflections > 1
    {
        return None;
    }
    Some(SimplifiedSubpath {
        commands,
        metrics,
        protected_corners: protected_corner_indices(&points, closed, config).len(),
    })
}

fn fit_sections(
    points: &[Point],
    corners: &[usize],
    config: CurveFitConfig,
    output: &mut Vec<FittedSegment>,
) -> Option<()> {
    let mut boundaries = Vec::with_capacity(corners.len() + 2);
    boundaries.push(0);
    boundaries.extend_from_slice(corners);
    boundaries.push(points.len() - 1);
    boundaries.sort_unstable();
    boundaries.dedup();
    for pair in boundaries.windows(2) {
        if pair[1] <= pair[0] {
            continue;
        }
        let section = &points[pair[0]..=pair[1]];
        fit_recursive(section, config, 0, output)?;
    }
    Some(())
}

fn fit_recursive(
    points: &[Point],
    config: CurveFitConfig,
    depth: usize,
    output: &mut Vec<FittedSegment>,
) -> Option<()> {
    if points.len() < 2 {
        return Some(());
    }
    if maximum_line_distance(points) <= config.line_error {
        output.push(FittedSegment::Line(points[points.len() - 1]));
        return Some(());
    }
    let tangent_start = normalize(sub(points[1], points[0]))?;
    let tangent_end = normalize(sub(points[points.len() - 2], points[points.len() - 1]))?;
    let parameters = chord_parameters(points);
    let cubic = generate_cubic(points, &parameters, tangent_start, tangent_end);
    let (error, split) = maximum_fit_error(points, &parameters, cubic);
    if error.sqrt() <= config.max_error {
        output.push(FittedSegment::Cubic {
            control1: cubic[1],
            control2: cubic[2],
            to: cubic[3],
        });
        return Some(());
    }
    if depth >= 12 || split < 2 || split + 2 >= points.len() {
        return None;
    }
    fit_recursive(&points[..=split], config, depth + 1, output)?;
    fit_recursive(&points[split..], config, depth + 1, output)
}

fn generate_cubic(
    points: &[Point],
    parameters: &[f64],
    tangent_start: Point,
    tangent_end: Point,
) -> [Point; 4] {
    let p0 = points[0];
    let p3 = points[points.len() - 1];
    let mut c00 = 0.0;
    let mut c01 = 0.0;
    let mut c11 = 0.0;
    let mut x0 = 0.0;
    let mut x1 = 0.0;
    for (point, u) in points.iter().zip(parameters) {
        let one = 1.0 - u;
        let b0 = one * one * one;
        let b1 = 3.0 * u * one * one;
        let b2 = 3.0 * u * u * one;
        let b3 = u * u * u;
        let a1 = mul(tangent_start, b1);
        let a2 = mul(tangent_end, b2);
        let base = add(mul(p0, b0 + b1), mul(p3, b2 + b3));
        let residual = sub(*point, base);
        c00 += dot(a1, a1);
        c01 += dot(a1, a2);
        c11 += dot(a2, a2);
        x0 += dot(a1, residual);
        x1 += dot(a2, residual);
    }
    let determinant = c00 * c11 - c01 * c01;
    let chord = distance(p0, p3);
    let fallback = chord / 3.0;
    let (mut alpha1, mut alpha2) = if determinant.abs() > 1e-12 {
        (
            (x0 * c11 - x1 * c01) / determinant,
            (c00 * x1 - c01 * x0) / determinant,
        )
    } else {
        (fallback, fallback)
    };
    let epsilon = chord * 1e-4;
    if alpha1 < epsilon || alpha2 < epsilon || !alpha1.is_finite() || !alpha2.is_finite() {
        alpha1 = fallback;
        alpha2 = fallback;
    }
    [
        p0,
        add(p0, mul(tangent_start, alpha1)),
        add(p3, mul(tangent_end, alpha2)),
        p3,
    ]
}

fn maximum_fit_error(points: &[Point], parameters: &[f64], cubic: [Point; 4]) -> (f64, usize) {
    let mut maximum = 0.0;
    let mut split = points.len() / 2;
    for index in 1..points.len() - 1 {
        let candidate = evaluate_cubic(cubic, parameters[index]);
        let error = squared_distance(points[index], candidate);
        if error > maximum {
            maximum = error;
            split = index;
        }
    }
    (maximum, split)
}

fn geometric_metrics(
    original: &[Point],
    candidate: &PathGeometry,
    closed: bool,
    tolerance: f64,
) -> FitMetrics {
    let sampled = sample_path(candidate, tolerance.max(0.02));
    let mut candidate_points = sampled.points;
    if closed
        && candidate_points.len() > 1
        && distance(candidate_points[0], *candidate_points.last().unwrap()) < 1e-7
    {
        candidate_points.pop();
    }
    let mut sum = 0.0;
    let mut maximum: f64 = 0.0;
    for point in original {
        let error = nearest_polyline_distance(*point, &candidate_points, closed);
        sum += error * error;
        maximum = maximum.max(error);
    }
    FitMetrics {
        rms: (sum / original.len() as f64).sqrt(),
        max_error: maximum,
        maximum_tangent_deviation: seam_tangent_deviation(&candidate_points, closed),
        added_inflections: inflection_count(&candidate_points, closed)
            .saturating_sub(inflection_count(original, closed)),
    }
}

fn protected_corner_indices(points: &[Point], closed: bool, config: CurveFitConfig) -> Vec<usize> {
    let candidates = detect_corners(points, config.max_error.max(0.05));
    let mut indices = Vec::new();
    for corner in candidates {
        let Some((index, _)) = points
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| distance(**a, corner).total_cmp(&distance(**b, corner)))
        else {
            continue;
        };
        if !closed && (index == 0 || index + 1 == points.len()) {
            continue;
        }
        let previous = if index == 0 {
            points.len() - 1
        } else {
            index - 1
        };
        let next = (index + 1) % points.len();
        let incoming = normalize(sub(points[index], points[previous]));
        let outgoing = normalize(sub(points[next], points[index]));
        if let (Some(incoming), Some(outgoing)) = (incoming, outgoing) {
            let turn = dot(incoming, outgoing).clamp(-1.0, 1.0).acos();
            if turn >= config.corner_angle_radians {
                indices.push(index);
            }
        }
    }
    indices.sort_unstable();
    indices.dedup();
    indices
}

fn stable_seam(points: &[Point]) -> usize {
    (0..points.len())
        .min_by(|a, b| local_turn(points, *a).total_cmp(&local_turn(points, *b)))
        .unwrap_or(0)
}

fn local_turn(points: &[Point], index: usize) -> f64 {
    let previous = points[(index + points.len() - 1) % points.len()];
    let current = points[index];
    let next = points[(index + 1) % points.len()];
    let Some(a) = normalize(sub(current, previous)) else {
        return PI;
    };
    let Some(b) = normalize(sub(next, current)) else {
        return PI;
    };
    dot(a, b).clamp(-1.0, 1.0).acos().abs()
}

fn seam_tangent_deviation(points: &[Point], closed: bool) -> f64 {
    if !closed || points.len() < 4 {
        return 0.0;
    }
    let Some(incoming) = normalize(sub(points[0], points[points.len() - 1])) else {
        return PI;
    };
    let Some(outgoing) = normalize(sub(points[1], points[0])) else {
        return PI;
    };
    dot(incoming, outgoing).clamp(-1.0, 1.0).acos()
}

fn inflection_count(points: &[Point], closed: bool) -> usize {
    if points.len() < 3 {
        return 0;
    }
    let count = if closed {
        points.len()
    } else {
        points.len() - 2
    };
    let mut signs = Vec::new();
    for index in 0..count {
        let a = points[index];
        let b = points[(index + 1) % points.len()];
        let c = points[(index + 2) % points.len()];
        let cross = (b.x - a.x) * (c.y - b.y) - (b.y - a.y) * (c.x - b.x);
        if cross.abs() > 1e-6 {
            signs.push(cross.signum() as i8);
        }
    }
    signs.windows(2).filter(|pair| pair[0] != pair[1]).count()
}

fn maximum_line_distance(points: &[Point]) -> f64 {
    let from = points[0];
    let to = points[points.len() - 1];
    points[1..points.len() - 1]
        .iter()
        .map(|point| segment_distance(*point, from, to))
        .fold(0.0, f64::max)
}
fn nearest_polyline_distance(point: Point, points: &[Point], closed: bool) -> f64 {
    if points.len() < 2 {
        return f64::INFINITY;
    }
    let mut result = points
        .windows(2)
        .map(|pair| segment_distance(point, pair[0], pair[1]))
        .fold(f64::INFINITY, f64::min);
    if closed {
        result = result.min(segment_distance(point, points[points.len() - 1], points[0]));
    }
    result
}
fn segment_distance(point: Point, from: Point, to: Point) -> f64 {
    let delta = sub(to, from);
    let length = dot(delta, delta);
    if length <= 1e-20 {
        return distance(point, from);
    }
    let t = (dot(sub(point, from), delta) / length).clamp(0.0, 1.0);
    distance(point, add(from, mul(delta, t)))
}
fn chord_parameters(points: &[Point]) -> Vec<f64> {
    let mut values = vec![0.0; points.len()];
    for i in 1..points.len() {
        values[i] = values[i - 1] + distance(points[i], points[i - 1]);
    }
    let total = *values.last().unwrap();
    if total > 1e-12 {
        for value in &mut values {
            *value /= total;
        }
    }
    values
}
fn deduplicate(points: &[Point], epsilon: f64) -> Vec<Point> {
    let mut output = Vec::with_capacity(points.len());
    for point in points {
        if output
            .last()
            .map_or(true, |last| distance(*last, *point) > epsilon.max(1e-9))
        {
            output.push(*point);
        }
    }
    output
}
fn evaluate_cubic(points: [Point; 4], u: f64) -> Point {
    let one = 1.0 - u;
    add(
        add(
            mul(points[0], one * one * one),
            mul(points[1], 3.0 * one * one * u),
        ),
        add(mul(points[2], 3.0 * one * u * u), mul(points[3], u * u * u)),
    )
}
fn normalize(point: Point) -> Option<Point> {
    let length = point.x.hypot(point.y);
    (length > 1e-12).then(|| mul(point, 1.0 / length))
}
fn add(a: Point, b: Point) -> Point {
    Point {
        x: a.x + b.x,
        y: a.y + b.y,
    }
}
fn sub(a: Point, b: Point) -> Point {
    Point {
        x: a.x - b.x,
        y: a.y - b.y,
    }
}
fn mul(a: Point, s: f64) -> Point {
    Point {
        x: a.x * s,
        y: a.y * s,
    }
}
fn dot(a: Point, b: Point) -> f64 {
    a.x * b.x + a.y * b.y
}
fn squared_distance(a: Point, b: Point) -> f64 {
    (a.x - b.x).powi(2) + (a.y - b.y).powi(2)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fits_smooth_curve_deterministically() {
        let path = PathGeometry {
            commands: vec![
                PathCommand::MoveTo(Point { x: 0.0, y: 0.0 }),
                PathCommand::CubicBezier {
                    control1: Point { x: 10.0, y: 20.0 },
                    control2: Point { x: 20.0, y: 20.0 },
                    to: Point { x: 30.0, y: 0.0 },
                },
                PathCommand::CubicBezier {
                    control1: Point { x: 40.0, y: -20.0 },
                    control2: Point { x: 50.0, y: -20.0 },
                    to: Point { x: 60.0, y: 0.0 },
                },
            ],
        };
        let config = CurveFitConfig {
            target_rms: 0.5,
            max_error: 1.0,
            line_error: 0.1,
            corner_angle_radians: 0.7,
            maximum_tangent_deviation: 0.7,
        };
        let first = simplify_subpath(&path, false, config).unwrap();
        let second = simplify_subpath(&path, false, config).unwrap();
        assert_eq!(first.commands, second.commands);
        assert!(first.metrics.max_error <= 1.0);
    }
    #[test]
    fn preserves_sharp_corner_as_section_boundary() {
        let path = PathGeometry {
            commands: vec![
                PathCommand::MoveTo(Point { x: 0.0, y: 0.0 }),
                PathCommand::CubicBezier {
                    control1: Point { x: 10.0, y: 0.0 },
                    control2: Point { x: 20.0, y: 0.0 },
                    to: Point { x: 30.0, y: 0.0 },
                },
                PathCommand::LineTo(Point { x: 30.0, y: 30.0 }),
            ],
        };
        let config = CurveFitConfig {
            target_rms: 0.2,
            max_error: 0.5,
            line_error: 0.1,
            corner_angle_radians: 0.6,
            maximum_tangent_deviation: 1.7,
        };
        let result = simplify_subpath(&path, false, config).unwrap();
        assert!(result.protected_corners >= 1);
        assert!(result.commands.iter().any(
            |command| matches!(command,PathCommand::LineTo(point) if *point==Point{x:30.0,y:0.0})
        ));
    }
    #[test]
    fn closed_curve_retains_closure_and_stable_seam() {
        let k = 0.55228475 * 20.0;
        let path = PathGeometry {
            commands: vec![
                PathCommand::MoveTo(Point { x: 52.0, y: 32.0 }),
                PathCommand::CubicBezier {
                    control1: Point {
                        x: 52.0,
                        y: 32.0 + k,
                    },
                    control2: Point {
                        x: 32.0 + k,
                        y: 52.0,
                    },
                    to: Point { x: 32.0, y: 52.0 },
                },
                PathCommand::CubicBezier {
                    control1: Point {
                        x: 32.0 - k,
                        y: 52.0,
                    },
                    control2: Point {
                        x: 12.0,
                        y: 32.0 + k,
                    },
                    to: Point { x: 12.0, y: 32.0 },
                },
                PathCommand::CubicBezier {
                    control1: Point {
                        x: 12.0,
                        y: 32.0 - k,
                    },
                    control2: Point {
                        x: 32.0 - k,
                        y: 12.0,
                    },
                    to: Point { x: 32.0, y: 12.0 },
                },
                PathCommand::CubicBezier {
                    control1: Point {
                        x: 32.0 + k,
                        y: 12.0,
                    },
                    control2: Point {
                        x: 52.0,
                        y: 32.0 - k,
                    },
                    to: Point { x: 52.0, y: 32.0 },
                },
                PathCommand::ClosePath,
            ],
        };
        let config = CurveFitConfig {
            target_rms: 0.25,
            max_error: 0.6,
            line_error: 0.08,
            corner_angle_radians: 0.7,
            maximum_tangent_deviation: 0.6,
        };
        let result = simplify_subpath(&path, true, config).unwrap();
        assert!(matches!(
            result.commands.last(),
            Some(PathCommand::ClosePath)
        ));
        assert!(result.metrics.maximum_tangent_deviation <= 0.6);
    }
    #[test]
    fn heart_cusp_remains_an_anchor() {
        let path = PathGeometry {
            commands: vec![
                PathCommand::MoveTo(Point { x: 64.0, y: 112.0 }),
                PathCommand::CubicBezier {
                    control1: Point { x: 50.0, y: 95.0 },
                    control2: Point { x: 15.0, y: 75.0 },
                    to: Point { x: 15.0, y: 43.0 },
                },
                PathCommand::CubicBezier {
                    control1: Point { x: 15.0, y: 17.0 },
                    control2: Point { x: 48.0, y: 10.0 },
                    to: Point { x: 64.0, y: 34.0 },
                },
                PathCommand::CubicBezier {
                    control1: Point { x: 80.0, y: 10.0 },
                    control2: Point { x: 113.0, y: 17.0 },
                    to: Point { x: 113.0, y: 43.0 },
                },
                PathCommand::CubicBezier {
                    control1: Point { x: 113.0, y: 75.0 },
                    control2: Point { x: 78.0, y: 95.0 },
                    to: Point { x: 64.0, y: 112.0 },
                },
                PathCommand::ClosePath,
            ],
        };
        let config = CurveFitConfig {
            target_rms: 0.3,
            max_error: 0.7,
            line_error: 0.1,
            corner_angle_radians: 0.6,
            maximum_tangent_deviation: 0.6,
        };
        let result = simplify_subpath(&path, true, config).unwrap();
        assert!(result.commands.iter().any(|command|matches!(command,PathCommand::MoveTo(point)|PathCommand::LineTo(point)|PathCommand::CubicBezier{to:point,..} if distance(*point,Point{x:64.0,y:112.0})<1e-6)));
    }
}
