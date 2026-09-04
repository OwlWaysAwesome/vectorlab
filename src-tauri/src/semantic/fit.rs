use std::f64::consts::PI;

use crate::svg::scene::{Geometry, Point, Transform};

use super::sampling::{distance, Bounds, SampledPath};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CandidateKind {
    OriginalPath,
    Line,
    Circle,
    Ellipse,
    Rect,
    RoundedRect,
    Polygon,
}

impl CandidateKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::OriginalPath => "OriginalPath",
            Self::Line => "Line",
            Self::Circle => "Circle",
            Self::Ellipse => "Ellipse",
            Self::Rect => "Rect",
            Self::RoundedRect => "RoundedRect",
            Self::Polygon => "Polygon",
        }
    }
}

#[derive(Clone, Debug)]
pub struct GeometryCandidate {
    pub geometry: Geometry,
    pub transform: Transform,
    pub kind: CandidateKind,
    pub fit_error: f64,
    pub max_error: f64,
    pub confidence: f64,
    pub structural_penalty: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct LineFit {
    pub from: Point,
    pub to: Point,
    pub rms: f64,
    pub max_error: f64,
    pub confidence: f64,
}

pub fn fit_line(points: &[Point], tolerance: f64) -> Option<LineFit> {
    if points.len() < 2 {
        return None;
    }
    let center = centroid(points);
    let (xx, xy, yy) = covariance(points, center);
    let angle = 0.5 * (2.0 * xy).atan2(xx - yy);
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
    let mut sum_sq = 0.0;
    let mut max_error: f64 = 0.0;
    for point in points {
        let dx = point.x - center.x;
        let dy = point.y - center.y;
        let along = dx * direction.x + dy * direction.y;
        let error = (dx * normal.x + dy * normal.y).abs();
        min_t = min_t.min(along);
        max_t = max_t.max(along);
        sum_sq += error * error;
        max_error = max_error.max(error);
    }
    let extent = max_t - min_t;
    if extent < tolerance.max(0.25) * 3.0 {
        return None;
    }
    let rms = (sum_sq / points.len() as f64).sqrt();
    let confidence =
        residual_confidence(rms, max_error, tolerance) * (extent / (extent + tolerance * 4.0));
    Some(LineFit {
        from: Point {
            x: center.x + direction.x * min_t,
            y: center.y + direction.y * min_t,
        },
        to: Point {
            x: center.x + direction.x * max_t,
            y: center.y + direction.y * max_t,
        },
        rms,
        max_error,
        confidence,
    })
}

pub fn detect_candidates(
    sampled: &SampledPath,
    original_transform: Transform,
    tolerance: f64,
    fast_only: bool,
) -> Vec<GeometryCandidate> {
    if sampled.points.len() < 2 || sampled.subpath_count != 1 || sampled.length <= tolerance * 3.0 {
        return Vec::new();
    }
    if !sampled.closed {
        if let Some(line) = fit_line(&sampled.points, tolerance) {
            if line.confidence >= 0.8 {
                return vec![GeometryCandidate {
                    geometry: Geometry::Line {
                        from: line.from,
                        to: line.to,
                    },
                    transform: original_transform,
                    kind: CandidateKind::Line,
                    fit_error: line.rms,
                    max_error: line.max_error,
                    confidence: line.confidence,
                    structural_penalty: 0.0,
                }];
            }
        }
        return Vec::new();
    }
    let mut points = sampled.points.clone();
    if points.len() > 1 && distance(points[0], *points.last().unwrap()) < 1e-7 {
        points.pop();
    }
    if points.len() < 3 {
        return Vec::new();
    }
    let mut candidates = Vec::new();
    if points.len() >= 8 {
        if let Some(candidate) = fit_circle(&points, original_transform, tolerance) {
            candidates.push(candidate);
        }
    }
    if let Some(candidate) = fit_rectangle(&points, original_transform, tolerance) {
        candidates.push(candidate);
    }
    if !fast_only {
        if points.len() >= 8 {
            if let Some(candidate) = fit_ellipse(&points, original_transform, tolerance) {
                candidates.push(candidate);
            }
            if let Some(candidate) = fit_rounded_rect(&points, original_transform, tolerance) {
                candidates.push(candidate);
            }
        }
        if let Some(candidate) = fit_polygon(&points, original_transform, tolerance) {
            candidates.push(candidate);
        }
    }
    candidates
}

fn fit_circle(points: &[Point], transform: Transform, tolerance: f64) -> Option<GeometryCandidate> {
    let center_mean = centroid(points);
    let mut matrix = [[0.0; 4]; 3];
    for point in points {
        let x = point.x - center_mean.x;
        let y = point.y - center_mean.y;
        let rhs = x * x + y * y;
        let row = [2.0 * x, 2.0 * y, 1.0];
        for i in 0..3 {
            for j in 0..3 {
                matrix[i][j] += row[i] * row[j];
            }
            matrix[i][3] += row[i] * rhs;
        }
    }
    let solution = solve3(matrix)?;
    let center = Point {
        x: center_mean.x + solution[0],
        y: center_mean.y + solution[1],
    };
    let radius = (solution[0] * solution[0] + solution[1] * solution[1] + solution[2]).sqrt();
    if !radius.is_finite() || radius <= tolerance * 2.0 {
        return None;
    }
    let (rms, max_error) = radial_residual(points, center, radius);
    let bounds = Bounds::from_points(points)?;
    let aspect = bounds.width.min(bounds.height) / bounds.width.max(bounds.height).max(1e-12);
    let coverage = angular_coverage(points, center);
    if coverage < 5.65 || aspect < 0.88 {
        return None;
    }
    let coverage_score = ((coverage - 5.65) / (2.0 * PI - 5.65)).clamp(0.0, 1.0);
    let aspect_score = ((aspect - 0.88) / 0.12).clamp(0.0, 1.0);
    let confidence = residual_confidence(rms, max_error, tolerance)
        * (0.7 + 0.15 * coverage_score + 0.15 * aspect_score);
    Some(GeometryCandidate {
        geometry: Geometry::Circle {
            cx: center.x,
            cy: center.y,
            radius,
        },
        transform,
        kind: CandidateKind::Circle,
        fit_error: rms,
        max_error,
        confidence,
        structural_penalty: if aspect < 0.95 { 0.15 } else { 0.0 },
    })
}

fn fit_ellipse(points: &[Point], original: Transform, tolerance: f64) -> Option<GeometryCandidate> {
    let mean = centroid(points);
    let (xx, xy, yy) = covariance(points, mean);
    let mut angle = 0.5 * (2.0 * xy).atan2(xx - yy);
    // Axis alignment is preferable and avoids unstable PCA orientation on nearly circular contours.
    if angle.sin().abs() < 0.08 || angle.cos().abs() < 0.08 {
        angle = 0.0;
    }
    let (sin, cos) = angle.sin_cos();
    let projected: Vec<Point> = points
        .iter()
        .map(|p| {
            let dx = p.x - mean.x;
            let dy = p.y - mean.y;
            Point {
                x: cos * dx + sin * dy,
                y: -sin * dx + cos * dy,
            }
        })
        .collect();
    let bounds = Bounds::from_points(&projected)?;
    let rx = bounds.width * 0.5;
    let ry = bounds.height * 0.5;
    if rx <= tolerance * 2.0 || ry <= tolerance * 2.0 {
        return None;
    }
    let local_center = Point {
        x: bounds.x + rx,
        y: bounds.y + ry,
    };
    let mut sum_sq = 0.0;
    let mut max_error: f64 = 0.0;
    for p in &projected {
        let normalized =
            (((p.x - local_center.x) / rx).powi(2) + ((p.y - local_center.y) / ry).powi(2)).sqrt();
        let error = (normalized - 1.0).abs() * rx.min(ry);
        sum_sq += error * error;
        max_error = max_error.max(error);
    }
    let rms = (sum_sq / points.len() as f64).sqrt();
    let aspect = rx.min(ry) / rx.max(ry);
    if aspect > 0.94 {
        return None;
    } // Let a well-supported circle compete instead.
    let confidence =
        residual_confidence(rms, max_error, tolerance) * ((0.94 - aspect) / 0.20).clamp(0.55, 1.0);
    let extra = Transform {
        a: cos,
        b: sin,
        c: -sin,
        d: cos,
        e: mean.x,
        f: mean.y,
    };
    Some(GeometryCandidate {
        geometry: Geometry::Ellipse {
            cx: local_center.x,
            cy: local_center.y,
            rx,
            ry,
        },
        transform: original.then(extra),
        kind: CandidateKind::Ellipse,
        fit_error: rms,
        max_error,
        confidence,
        structural_penalty: if angle.abs() > 0.08 { 0.04 } else { 0.0 },
    })
}

fn fit_rectangle(
    points: &[Point],
    original: Transform,
    tolerance: f64,
) -> Option<GeometryCandidate> {
    let corners = detect_corners(points, tolerance * 1.15);
    if corners.len() != 4 {
        return None;
    }
    let mut side_lengths = [0.0; 4];
    let mut perpendicular_error: f64 = 0.0;
    let mut parallel_error: f64 = 0.0;
    let mut directions = [(0.0, 0.0); 4];
    for i in 0..4 {
        let a = corners[i];
        let b = corners[(i + 1) % 4];
        let dx = b.x - a.x;
        let dy = b.y - a.y;
        side_lengths[i] = (dx * dx + dy * dy).sqrt();
        if side_lengths[i] <= tolerance * 3.0 {
            return None;
        }
        directions[i] = (dx / side_lengths[i], dy / side_lengths[i]);
    }
    for i in 0..4 {
        perpendicular_error = perpendicular_error.max(
            (directions[i].0 * directions[(i + 1) % 4].0
                + directions[i].1 * directions[(i + 1) % 4].1)
                .abs(),
        );
    }
    for i in 0..2 {
        parallel_error = parallel_error.max(
            (directions[i].0 * directions[i + 2].1 - directions[i].1 * directions[i + 2].0).abs(),
        );
    }
    if perpendicular_error > 0.10 || parallel_error > 0.08 {
        return None;
    }
    let axis_error = directions
        .iter()
        .map(|(x, y)| x.abs().min(y.abs()))
        .fold(0.0, f64::max);
    let (geometry, transform) = if axis_error < 0.07 {
        let bounds = Bounds::from_points(&corners)?;
        (
            Geometry::Rect {
                x: bounds.x,
                y: bounds.y,
                width: bounds.width,
                height: bounds.height,
            },
            original,
        )
    } else {
        let center = centroid(&corners);
        let angle = directions[0].1.atan2(directions[0].0);
        let (sin, cos) = angle.sin_cos();
        let projected: Vec<Point> = corners
            .iter()
            .map(|p| {
                let dx = p.x - center.x;
                let dy = p.y - center.y;
                Point {
                    x: cos * dx + sin * dy,
                    y: -sin * dx + cos * dy,
                }
            })
            .collect();
        let bounds = Bounds::from_points(&projected)?;
        let extra = Transform {
            a: cos,
            b: sin,
            c: -sin,
            d: cos,
            e: center.x,
            f: center.y,
        };
        (
            Geometry::Rect {
                x: bounds.x,
                y: bounds.y,
                width: bounds.width,
                height: bounds.height,
            },
            original.then(extra),
        )
    };
    let (rms, max_error) = boundary_residual(points, &corners);
    let structural = (perpendicular_error * 4.0 + parallel_error * 3.0).clamp(0.0, 1.0);
    let confidence = residual_confidence(rms, max_error, tolerance) * (1.0 - structural * 0.35);
    Some(GeometryCandidate {
        geometry,
        transform,
        kind: CandidateKind::Rect,
        fit_error: rms,
        max_error,
        confidence,
        structural_penalty: structural * 0.2,
    })
}

fn fit_rounded_rect(
    points: &[Point],
    transform: Transform,
    tolerance: f64,
) -> Option<GeometryCandidate> {
    let bounds = Bounds::from_points(points)?;
    let min_size = bounds.width.min(bounds.height);
    if min_size <= tolerance * 8.0 {
        return None;
    }
    let center = Point {
        x: bounds.x + bounds.width * 0.5,
        y: bounds.y + bounds.height * 0.5,
    };
    let hx = bounds.width * 0.5;
    let hy = bounds.height * 0.5;
    let mut best = (f64::INFINITY, f64::INFINITY, 0.0);
    for step in 2..=18 {
        let radius = min_size * step as f64 / 40.0;
        let mut sum = 0.0;
        let mut max_error: f64 = 0.0;
        for p in points {
            let qx = (p.x - center.x).abs() - (hx - radius);
            let qy = (p.y - center.y).abs() - (hy - radius);
            let outside = qx.max(0.0).hypot(qy.max(0.0));
            let inside = qx.max(qy).min(0.0);
            let error = (outside + inside - radius).abs();
            sum += error * error;
            max_error = max_error.max(error);
        }
        let rms = (sum / points.len() as f64).sqrt();
        if rms < best.0 {
            best = (rms, max_error, radius);
        }
    }
    let (rms, max_error, radius) = best;
    if radius < min_size * 0.07 || radius > min_size * 0.42 {
        return None;
    }
    let corners = detect_corners(points, tolerance * 1.1);
    // A rounded rectangle should have broad tangent transitions, not four sharp RDP corners.
    if corners.len() == 4 && rms > tolerance * 0.35 {
        return None;
    }
    let confidence = residual_confidence(rms, max_error, tolerance) * 0.96;
    Some(GeometryCandidate {
        geometry: Geometry::RoundedRect {
            x: bounds.x,
            y: bounds.y,
            width: bounds.width,
            height: bounds.height,
            rx: radius,
            ry: radius,
        },
        transform,
        kind: CandidateKind::RoundedRect,
        fit_error: rms,
        max_error,
        confidence,
        structural_penalty: 0.05,
    })
}

fn fit_polygon(
    points: &[Point],
    transform: Transform,
    tolerance: f64,
) -> Option<GeometryCandidate> {
    let corners = detect_corners(points, tolerance * 1.5);
    if !(3..=12).contains(&corners.len()) {
        return None;
    }
    let (rms, max_error) = boundary_residual(points, &corners);
    let perimeter: f64 = corners
        .iter()
        .enumerate()
        .map(|(i, p)| distance(*p, corners[(i + 1) % corners.len()]))
        .sum();
    if perimeter <= tolerance * corners.len() as f64 * 3.0 {
        return None;
    }
    let confidence = residual_confidence(rms, max_error, tolerance)
        * (1.0 - (corners.len().saturating_sub(8) as f64 * 0.03));
    Some(GeometryCandidate {
        geometry: Geometry::Polygon { points: corners },
        transform,
        kind: CandidateKind::Polygon,
        fit_error: rms,
        max_error,
        confidence,
        structural_penalty: 0.02,
    })
}

pub fn detect_corners(points: &[Point], tolerance: f64) -> Vec<Point> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let split = points
        .iter()
        .enumerate()
        .skip(1)
        .max_by(|(_, a), (_, b)| distance(**a, points[0]).total_cmp(&distance(**b, points[0])))
        .map(|(i, _)| i)
        .unwrap_or(1);
    let mut first = Vec::new();
    rdp(&points[..=split], tolerance.max(0.05), &mut first);
    let mut second_arc = points[split..].to_vec();
    second_arc.push(points[0]);
    let mut second = Vec::new();
    rdp(&second_arc, tolerance.max(0.05), &mut second);
    first.pop();
    first.extend(second);
    if first.len() > 1 && distance(first[0], *first.last().unwrap()) < 1e-7 {
        first.pop();
    }
    first
}

fn rdp(points: &[Point], epsilon: f64, output: &mut Vec<Point>) {
    if points.len() <= 2 {
        output.push(points[0]);
        if points.len() == 2 {
            output.push(points[1]);
        }
        return;
    }
    let mut index = 0;
    let mut maximum = 0.0;
    for i in 1..points.len() - 1 {
        let d = segment_distance(points[i], points[0], points[points.len() - 1]);
        if d > maximum {
            index = i;
            maximum = d;
        }
    }
    if maximum > epsilon {
        let mut left = Vec::new();
        let mut right = Vec::new();
        rdp(&points[..=index], epsilon, &mut left);
        rdp(&points[index..], epsilon, &mut right);
        left.pop();
        output.extend(left);
        output.extend(right);
    } else {
        output.push(points[0]);
        output.push(points[points.len() - 1]);
    }
}

fn boundary_residual(points: &[Point], corners: &[Point]) -> (f64, f64) {
    let mut sum = 0.0;
    let mut maximum: f64 = 0.0;
    for point in points {
        let error = corners
            .iter()
            .enumerate()
            .map(|(i, from)| segment_distance(*point, *from, corners[(i + 1) % corners.len()]))
            .fold(f64::INFINITY, f64::min);
        sum += error * error;
        maximum = maximum.max(error);
    }
    ((sum / points.len().max(1) as f64).sqrt(), maximum)
}

fn segment_distance(point: Point, from: Point, to: Point) -> f64 {
    let dx = to.x - from.x;
    let dy = to.y - from.y;
    let denom = dx * dx + dy * dy;
    if denom <= 1e-20 {
        return distance(point, from);
    }
    let t = (((point.x - from.x) * dx + (point.y - from.y) * dy) / denom).clamp(0.0, 1.0);
    distance(
        point,
        Point {
            x: from.x + dx * t,
            y: from.y + dy * t,
        },
    )
}

fn centroid(points: &[Point]) -> Point {
    let n = points.len().max(1) as f64;
    Point {
        x: points.iter().map(|p| p.x).sum::<f64>() / n,
        y: points.iter().map(|p| p.y).sum::<f64>() / n,
    }
}
fn covariance(points: &[Point], center: Point) -> (f64, f64, f64) {
    let n = points.len().max(1) as f64;
    points.iter().fold((0.0, 0.0, 0.0), |(xx, xy, yy), p| {
        let x = p.x - center.x;
        let y = p.y - center.y;
        (xx + x * x / n, xy + x * y / n, yy + y * y / n)
    })
}
fn radial_residual(points: &[Point], center: Point, radius: f64) -> (f64, f64) {
    let mut sum = 0.0;
    let mut maximum: f64 = 0.0;
    for p in points {
        let e = (distance(*p, center) - radius).abs();
        sum += e * e;
        maximum = maximum.max(e);
    }
    ((sum / points.len() as f64).sqrt(), maximum)
}
fn angular_coverage(points: &[Point], center: Point) -> f64 {
    let mut angles: Vec<f64> = points
        .iter()
        .map(|p| (p.y - center.y).atan2(p.x - center.x).rem_euclid(2.0 * PI))
        .collect();
    angles.sort_by(f64::total_cmp);
    let mut max_gap: f64 = 0.0;
    for pair in angles.windows(2) {
        max_gap = max_gap.max(pair[1] - pair[0]);
    }
    max_gap = max_gap.max(angles[0] + 2.0 * PI - angles[angles.len() - 1]);
    2.0 * PI - max_gap
}
fn residual_confidence(rms: f64, maximum: f64, tolerance: f64) -> f64 {
    let rms_score = (1.0 - rms / tolerance.max(1e-9)).clamp(0.0, 1.0);
    let max_score = (1.0 - maximum / (tolerance * 2.5).max(1e-9)).clamp(0.0, 1.0);
    0.72 * rms_score + 0.28 * max_score
}

fn solve3(mut a: [[f64; 4]; 3]) -> Option<[f64; 3]> {
    for column in 0..3 {
        let pivot =
            (column..3).max_by(|&i, &j| a[i][column].abs().total_cmp(&a[j][column].abs()))?;
        if a[pivot][column].abs() < 1e-12 {
            return None;
        }
        a.swap(column, pivot);
        let divisor = a[column][column];
        for j in column..4 {
            a[column][j] /= divisor;
        }
        for row in 0..3 {
            if row == column {
                continue;
            }
            let factor = a[row][column];
            for j in column..4 {
                a[row][j] -= factor * a[column][j];
            }
        }
    }
    Some([a[0][3], a[1][3], a[2][3]])
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ring(rx: f64, ry: f64, count: usize) -> Vec<Point> {
        (0..count)
            .map(|i| {
                let a = 2.0 * PI * i as f64 / count as f64;
                Point {
                    x: 30.0 + rx * a.cos(),
                    y: 20.0 + ry * a.sin(),
                }
            })
            .collect()
    }
    #[test]
    fn circle_fit_is_stable() {
        let c = fit_circle(&ring(12.0, 12.0, 80), Transform::IDENTITY, 0.5).unwrap();
        assert!(matches!(c.geometry, Geometry::Circle { .. }));
        assert!(c.fit_error < 1e-8);
        assert!(c.confidence > 0.97);
    }
    #[test]
    fn ellipse_is_not_a_circle() {
        assert!(fit_circle(&ring(18.0, 10.0, 80), Transform::IDENTITY, 0.5).is_none());
        assert!(fit_ellipse(&ring(18.0, 10.0, 80), Transform::IDENTITY, 0.5).is_some());
    }
    #[test]
    fn orthogonal_line_fit_rejects_meaningful_curve() {
        let points = vec![
            Point { x: 0.0, y: 0.0 },
            Point { x: 5.0, y: 1.5 },
            Point { x: 10.0, y: 0.0 },
        ];
        assert!(fit_line(&points, 0.5).unwrap().confidence < 0.8);
    }
    #[test]
    fn trapezoid_is_not_rectangle() {
        let p = vec![
            Point { x: 0.0, y: 0.0 },
            Point { x: 10.0, y: 0.0 },
            Point { x: 8.0, y: 8.0 },
            Point { x: 2.0, y: 8.0 },
        ];
        let mut dense = Vec::new();
        for i in 0..4 {
            for s in 0..10 {
                let t = s as f64 / 10.0;
                dense.push(Point {
                    x: p[i].x + (p[(i + 1) % 4].x - p[i].x) * t,
                    y: p[i].y + (p[(i + 1) % 4].y - p[i].y) * t,
                });
            }
        }
        assert!(fit_rectangle(&dense, Transform::IDENTITY, 0.4).is_none());
    }
    #[test]
    fn axis_aligned_rectangle_is_detected() {
        let p = vec![
            Point { x: 0.0, y: 0.0 },
            Point { x: 88.0, y: 0.0 },
            Point { x: 88.0, y: 80.0 },
            Point { x: 0.0, y: 80.0 },
        ];
        assert!(
            fit_rectangle(&p, Transform::IDENTITY, 0.9).is_some(),
            "corners={:?}",
            detect_corners(&p, 1.0)
        );
    }
    #[test]
    fn rotated_rectangle_uses_a_clean_transform() {
        let angle = 0.42_f64;
        let (sin, cos) = angle.sin_cos();
        let corners = [(-30.0, -14.0), (30.0, -14.0), (30.0, 14.0), (-30.0, 14.0)];
        let p: Vec<Point> = corners
            .into_iter()
            .map(|(x, y)| Point {
                x: 70.0 + cos * x - sin * y,
                y: 60.0 + sin * x + cos * y,
            })
            .collect();
        let fit = fit_rectangle(&p, Transform::IDENTITY, 0.6).unwrap();
        assert!(matches!(fit.geometry, Geometry::Rect { .. }));
        assert!(!fit.transform.is_identity());
    }
    #[test]
    fn rounded_rectangle_detector_is_conservative_but_functional() {
        let (x, y, w, h, r) = (5.0, 8.0, 90.0, 54.0, 12.0);
        let mut p = Vec::new();
        for corner in 0..4 {
            let (cx, cy, start) = match corner {
                0 => (x + w - r, y + r, -PI / 2.0),
                1 => (x + w - r, y + h - r, 0.0),
                2 => (x + r, y + h - r, PI / 2.0),
                _ => (x + r, y + r, PI),
            };
            for i in 0..16 {
                let a = start + (i as f64 / 15.0) * (PI / 2.0);
                p.push(Point {
                    x: cx + r * a.cos(),
                    y: cy + r * a.sin(),
                });
            }
        }
        let fit = fit_rounded_rect(&p, Transform::IDENTITY, 0.7).unwrap();
        assert!(matches!(fit.geometry, Geometry::RoundedRect { .. }));
        assert!(fit.confidence > 0.9);
    }
    #[test]
    fn polygon_detector_recovers_triangle_corners() {
        let corners = [
            Point { x: 20.0, y: 90.0 },
            Point { x: 60.0, y: 10.0 },
            Point { x: 105.0, y: 92.0 },
        ];
        let mut dense = Vec::new();
        for i in 0..3 {
            for s in 0..20 {
                let t = s as f64 / 20.0;
                dense.push(Point {
                    x: corners[i].x + (corners[(i + 1) % 3].x - corners[i].x) * t,
                    y: corners[i].y + (corners[(i + 1) % 3].y - corners[i].y) * t,
                });
            }
        }
        let fit = fit_polygon(&dense, Transform::IDENTITY, 0.5).unwrap();
        let Geometry::Polygon { points } = fit.geometry else {
            panic!("expected polygon")
        };
        assert_eq!(points.len(), 3);
    }
}
