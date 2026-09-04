use std::f64::consts::PI;

use crate::svg::scene::{Geometry, PathCommand, PathGeometry, Point, Transform, VectorShape};

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Bounds {
    pub fn from_points(points: &[Point]) -> Option<Self> {
        let first = *points.first()?;
        let (mut min_x, mut max_x, mut min_y, mut max_y) = (first.x, first.x, first.y, first.y);
        for point in &points[1..] {
            min_x = min_x.min(point.x);
            max_x = max_x.max(point.x);
            min_y = min_y.min(point.y);
            max_y = max_y.max(point.y);
        }
        Some(Self {
            x: min_x,
            y: min_y,
            width: max_x - min_x,
            height: max_y - min_y,
        })
    }

    pub fn expanded(self, margin: f64) -> Self {
        Self {
            x: self.x - margin,
            y: self.y - margin,
            width: self.width + margin * 2.0,
            height: self.height + margin * 2.0,
        }
    }

    pub fn intersects(self, other: Self) -> bool {
        self.x < other.x + other.width
            && self.x + self.width > other.x
            && self.y < other.y + other.height
            && self.y + self.height > other.y
    }
}

#[derive(Clone, Debug)]
pub struct SampledPath {
    pub points: Vec<Point>,
    pub closed: bool,
    pub subpath_count: usize,
    pub length: f64,
}

pub fn sample_path(path: &PathGeometry, tolerance: f64) -> SampledPath {
    let tolerance = tolerance.max(0.02);
    let mut points = Vec::new();
    let mut current = Point { x: 0.0, y: 0.0 };
    let mut start = current;
    let mut closed = false;
    let mut subpath_count = 0;
    for command in &path.commands {
        match *command {
            PathCommand::MoveTo(to) => {
                current = to;
                start = to;
                points.push(to);
                subpath_count += 1;
            }
            PathCommand::LineTo(to) => {
                points.push(to);
                current = to;
            }
            PathCommand::CubicBezier {
                control1,
                control2,
                to,
            } => {
                flatten_cubic(current, control1, control2, to, tolerance, 0, &mut points);
                current = to;
            }
            PathCommand::QuadraticBezier { control, to } => {
                flatten_quadratic(current, control, to, tolerance, 0, &mut points);
                current = to;
            }
            PathCommand::Arc {
                rx,
                ry,
                x_axis_rotation,
                large_arc,
                sweep,
                to,
            } => {
                flatten_arc(
                    current,
                    to,
                    rx.abs(),
                    ry.abs(),
                    x_axis_rotation,
                    large_arc,
                    sweep,
                    tolerance,
                    &mut points,
                );
                current = to;
            }
            PathCommand::ClosePath => {
                if distance(current, start) > 1e-9 {
                    points.push(start);
                }
                current = start;
                closed = true;
            }
        }
    }
    let length = points
        .windows(2)
        .map(|pair| distance(pair[0], pair[1]))
        .sum();
    SampledPath {
        points,
        closed,
        subpath_count,
        length,
    }
}

fn flatten_cubic(
    p0: Point,
    p1: Point,
    p2: Point,
    p3: Point,
    tolerance: f64,
    depth: u8,
    output: &mut Vec<Point>,
) {
    if depth >= 10 || (line_distance(p1, p0, p3).max(line_distance(p2, p0, p3)) <= tolerance) {
        output.push(p3);
        return;
    }
    let p01 = midpoint(p0, p1);
    let p12 = midpoint(p1, p2);
    let p23 = midpoint(p2, p3);
    let p012 = midpoint(p01, p12);
    let p123 = midpoint(p12, p23);
    let split = midpoint(p012, p123);
    flatten_cubic(p0, p01, p012, split, tolerance, depth + 1, output);
    flatten_cubic(split, p123, p23, p3, tolerance, depth + 1, output);
}

fn flatten_quadratic(
    p0: Point,
    p1: Point,
    p2: Point,
    tolerance: f64,
    depth: u8,
    output: &mut Vec<Point>,
) {
    if depth >= 10 || line_distance(p1, p0, p2) <= tolerance {
        output.push(p2);
        return;
    }
    let p01 = midpoint(p0, p1);
    let p12 = midpoint(p1, p2);
    let split = midpoint(p01, p12);
    flatten_quadratic(p0, p01, split, tolerance, depth + 1, output);
    flatten_quadratic(split, p12, p2, tolerance, depth + 1, output);
}

#[allow(clippy::too_many_arguments)]
fn flatten_arc(
    from: Point,
    to: Point,
    rx: f64,
    ry: f64,
    rotation: f64,
    large: bool,
    sweep: bool,
    tolerance: f64,
    output: &mut Vec<Point>,
) {
    if rx <= 1e-12 || ry <= 1e-12 || distance(from, to) <= 1e-12 {
        output.push(to);
        return;
    }
    let phi = rotation.to_radians();
    let (sin_phi, cos_phi) = phi.sin_cos();
    let dx = (from.x - to.x) * 0.5;
    let dy = (from.y - to.y) * 0.5;
    let x1 = cos_phi * dx + sin_phi * dy;
    let y1 = -sin_phi * dx + cos_phi * dy;
    let scale = ((x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry))
        .sqrt()
        .max(1.0);
    let rx = rx * scale;
    let ry = ry * scale;
    let numerator = (rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1).max(0.0);
    let denominator = rx * rx * y1 * y1 + ry * ry * x1 * x1;
    let sign = if large == sweep { -1.0 } else { 1.0 };
    let factor = if denominator <= 1e-20 {
        0.0
    } else {
        sign * (numerator / denominator).sqrt()
    };
    let cx1 = factor * rx * y1 / ry;
    let cy1 = factor * -ry * x1 / rx;
    let cx = cos_phi * cx1 - sin_phi * cy1 + (from.x + to.x) * 0.5;
    let cy = sin_phi * cx1 + cos_phi * cy1 + (from.y + to.y) * 0.5;
    let ux = (x1 - cx1) / rx;
    let uy = (y1 - cy1) / ry;
    let vx = (-x1 - cx1) / rx;
    let vy = (-y1 - cy1) / ry;
    let start = uy.atan2(ux);
    let mut delta = (ux * vy - uy * vx).atan2(ux * vx + uy * vy);
    if !sweep && delta > 0.0 {
        delta -= 2.0 * PI;
    }
    if sweep && delta < 0.0 {
        delta += 2.0 * PI;
    }
    let max_radius = rx.max(ry);
    let angular_step =
        (2.0 * (1.0 - tolerance.min(max_radius) / max_radius).acos()).clamp(PI / 64.0, PI / 4.0);
    let steps = (delta.abs() / angular_step).ceil().clamp(1.0, 256.0) as usize;
    for index in 1..=steps {
        let angle = start + delta * index as f64 / steps as f64;
        let (sin, cos) = angle.sin_cos();
        output.push(Point {
            x: cx + cos_phi * rx * cos - sin_phi * ry * sin,
            y: cy + sin_phi * rx * cos + cos_phi * ry * sin,
        });
    }
}

pub fn geometry_bounds(geometry: &Geometry, transform: Transform) -> Option<Bounds> {
    if let Geometry::Circle { cx, cy, radius } = geometry {
        return transformed_ellipse_bounds(*cx, *cy, *radius, *radius, transform);
    }
    if let Geometry::Ellipse { cx, cy, rx, ry } = geometry {
        return transformed_ellipse_bounds(*cx, *cy, *rx, *ry, transform);
    }
    let mut points = match geometry {
        Geometry::Path(path) => sample_path(path, 0.05).points,
        Geometry::Circle { .. } | Geometry::Ellipse { .. } => unreachable!(),
        Geometry::Rect {
            x,
            y,
            width,
            height,
        }
        | Geometry::RoundedRect {
            x,
            y,
            width,
            height,
            ..
        } => vec![
            Point { x: *x, y: *y },
            Point {
                x: x + width,
                y: *y,
            },
            Point {
                x: x + width,
                y: y + height,
            },
            Point {
                x: *x,
                y: y + height,
            },
        ],
        Geometry::Line { from, to } => vec![*from, *to],
        Geometry::Polyline { points } | Geometry::Polygon { points } => points.clone(),
    };
    for point in &mut points {
        *point = transform.apply(*point);
    }
    Bounds::from_points(&points)
}

fn transformed_ellipse_bounds(
    cx: f64,
    cy: f64,
    rx: f64,
    ry: f64,
    transform: Transform,
) -> Option<Bounds> {
    if rx < 0.0 || ry < 0.0 {
        return None;
    }
    let center = transform.apply(Point { x: cx, y: cy });
    let extent_x = ((transform.a * rx).powi(2) + (transform.c * ry).powi(2)).sqrt();
    let extent_y = ((transform.b * rx).powi(2) + (transform.d * ry).powi(2)).sqrt();
    Some(Bounds {
        x: center.x - extent_x,
        y: center.y - extent_y,
        width: extent_x * 2.0,
        height: extent_y * 2.0,
    })
}

pub fn shape_bounds(shape: &VectorShape) -> Option<Bounds> {
    let mut bounds = geometry_bounds(&shape.geometry, shape.transform)?;
    if let Some(stroke) = &shape.stroke {
        bounds = bounds.expanded(stroke.width * 0.5);
    }
    Some(bounds)
}

pub fn distance(a: Point, b: Point) -> f64 {
    ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt()
}
fn midpoint(a: Point, b: Point) -> Point {
    Point {
        x: (a.x + b.x) * 0.5,
        y: (a.y + b.y) * 0.5,
    }
}
fn line_distance(point: Point, from: Point, to: Point) -> f64 {
    let length = distance(from, to);
    if length <= 1e-12 {
        distance(point, from)
    } else {
        ((to.x - from.x) * (from.y - point.y) - (from.x - point.x) * (to.y - from.y)).abs() / length
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cubic_sampling_captures_interior_extrema() {
        let path = PathGeometry {
            commands: vec![
                PathCommand::MoveTo(Point { x: 0.0, y: 0.0 }),
                PathCommand::CubicBezier {
                    control1: Point { x: 0.0, y: 100.0 },
                    control2: Point { x: 10.0, y: 100.0 },
                    to: Point { x: 10.0, y: 0.0 },
                },
            ],
        };
        let bounds = geometry_bounds(&Geometry::Path(path), Transform::IDENTITY).unwrap();
        assert!(bounds.height > 74.9 && bounds.height < 75.1);
    }
    #[test]
    fn affine_ellipse_bounds_include_rotated_extrema() {
        let angle = 30_f64.to_radians();
        let bounds = geometry_bounds(
            &Geometry::Ellipse {
                cx: 0.0,
                cy: 0.0,
                rx: 20.0,
                ry: 8.0,
            },
            Transform {
                a: angle.cos(),
                b: angle.sin(),
                c: -angle.sin(),
                d: angle.cos(),
                e: 40.0,
                f: 30.0,
            },
        )
        .unwrap();
        assert!(bounds.width > 35.0 && bounds.width < 36.0);
        assert!(bounds.height > 24.0 && bounds.height < 25.0);
    }
}
