use serde::Serialize;

use crate::{
    semantic::sampling::{sample_path, Bounds},
    svg::scene::{FillRule, PathCommand, PathGeometry, Point},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum SubpathRole {
    Outer,
    Hole,
    Island,
    Unknown,
}

#[derive(Clone, Debug)]
pub struct Subpath {
    pub commands: Vec<PathCommand>,
    pub closed: bool,
    pub role: SubpathRole,
}

#[derive(Clone, Debug)]
pub struct ContourTopology {
    pub index: usize,
    pub closed: bool,
    pub role: SubpathRole,
    pub signed_area: f64,
    pub orientation: i8,
    pub bounds: Option<Bounds>,
    pub parent: Option<usize>,
    pub depth: usize,
    pub self_intersecting: bool,
    pub samples: Vec<Point>,
}

#[derive(Clone, Debug)]
pub struct PathTopology {
    pub fill_rule: FillRule,
    pub subpaths: Vec<Subpath>,
    pub contours: Vec<ContourTopology>,
    pub filled_components: usize,
    pub holes: usize,
    pub minimum_contour_gap: Option<f64>,
}

pub fn decompose(path: &PathGeometry) -> Vec<Subpath> {
    let mut output = Vec::new();
    let mut current = Vec::new();
    let mut closed = false;
    for command in &path.commands {
        if matches!(command, PathCommand::MoveTo(_)) && !current.is_empty() {
            output.push(Subpath {
                commands: std::mem::take(&mut current),
                closed,
                role: SubpathRole::Unknown,
            });
            closed = false;
        }
        if matches!(command, PathCommand::ClosePath) {
            closed = true;
        }
        current.push(command.clone());
    }
    if !current.is_empty() {
        output.push(Subpath {
            commands: current,
            closed,
            role: SubpathRole::Unknown,
        });
    }
    output
}

pub fn analyze(path: &PathGeometry, fill_rule: FillRule, tolerance: f64) -> PathTopology {
    let mut subpaths = decompose(path);
    let mut contours: Vec<ContourTopology> = subpaths
        .iter()
        .enumerate()
        .map(|(index, subpath)| {
            let sampled = sample_path(
                &PathGeometry {
                    commands: subpath.commands.clone(),
                },
                tolerance.max(0.03),
            );
            let mut samples = sampled.points;
            if samples.len() > 1 && distance(samples[0], *samples.last().unwrap()) < 1e-7 {
                samples.pop();
            }
            let signed_area = if subpath.closed {
                polygon_area(&samples)
            } else {
                0.0
            };
            ContourTopology {
                index,
                closed: subpath.closed,
                role: SubpathRole::Unknown,
                signed_area,
                orientation: if signed_area > 1e-9 {
                    1
                } else if signed_area < -1e-9 {
                    -1
                } else {
                    0
                },
                bounds: Bounds::from_points(&samples),
                parent: None,
                depth: 0,
                self_intersecting: subpath.closed && self_intersects(&samples),
                samples,
            }
        })
        .collect();

    for child in 0..contours.len() {
        if !contours[child].closed || contours[child].samples.is_empty() {
            continue;
        }
        let probe = contours[child].samples[0];
        let mut containing = Vec::new();
        for parent in 0..contours.len() {
            if child == parent || !contours[parent].closed {
                continue;
            }
            if contains_bounds(contours[parent].bounds, probe)
                && point_in_polygon(probe, &contours[parent].samples)
            {
                containing.push(parent);
            }
        }
        contours[child].parent = containing.into_iter().min_by(|a, b| {
            contours[*a]
                .signed_area
                .abs()
                .total_cmp(&contours[*b].signed_area.abs())
        });
    }
    for index in 0..contours.len() {
        let mut cursor = contours[index].parent;
        let mut depth = 0;
        let mut seen = vec![index];
        while let Some(parent) = cursor {
            if seen.contains(&parent) {
                break;
            }
            seen.push(parent);
            depth += 1;
            cursor = contours[parent].parent;
        }
        contours[index].depth = depth;
    }

    let orientations: Vec<i8> = contours.iter().map(|contour| contour.orientation).collect();
    let parents: Vec<Option<usize>> = contours.iter().map(|contour| contour.parent).collect();
    for contour in &mut contours {
        contour.role = if !contour.closed || contour.orientation == 0 {
            SubpathRole::Unknown
        } else if fill_rule == FillRule::EvenOdd {
            if contour.depth % 2 == 1 {
                SubpathRole::Hole
            } else if contour.depth == 0 {
                SubpathRole::Outer
            } else {
                SubpathRole::Island
            }
        } else {
            let mut winding_before = 0i32;
            let mut cursor = contour.parent;
            while let Some(parent) = cursor {
                winding_before += i32::from(orientations[parent]);
                cursor = parents[parent];
            }
            let winding_after = winding_before + i32::from(contour.orientation);
            match (winding_before != 0, winding_after != 0) {
                (false, true) if contour.depth == 0 => SubpathRole::Outer,
                (false, true) => SubpathRole::Island,
                (true, false) => SubpathRole::Hole,
                _ => SubpathRole::Unknown,
            }
        };
        subpaths[contour.index].role = contour.role;
    }

    let filled_components = contours
        .iter()
        .filter(|contour| matches!(contour.role, SubpathRole::Outer | SubpathRole::Island))
        .count();
    let holes = contours
        .iter()
        .filter(|contour| contour.role == SubpathRole::Hole)
        .count();
    let minimum_contour_gap = minimum_gap(&contours);
    PathTopology {
        fill_rule,
        subpaths,
        contours,
        filled_components,
        holes,
        minimum_contour_gap,
    }
}

pub fn equivalent(original: &PathTopology, candidate: &PathTopology) -> bool {
    original.fill_rule == candidate.fill_rule
        && original.subpaths.len() == candidate.subpaths.len()
        && original.filled_components == candidate.filled_components
        && original.holes == candidate.holes
        && original
            .contours
            .iter()
            .zip(&candidate.contours)
            .all(|(a, b)| {
                a.closed == b.closed
                    && a.role == b.role
                    && a.parent == b.parent
                    && a.depth == b.depth
                    && a.orientation == b.orientation
                    && a.self_intersecting == b.self_intersecting
            })
}

fn polygon_area(points: &[Point]) -> f64 {
    if points.len() < 3 {
        return 0.0;
    }
    points
        .iter()
        .enumerate()
        .map(|(index, point)| {
            let next = points[(index + 1) % points.len()];
            point.x * next.y - next.x * point.y
        })
        .sum::<f64>()
        * 0.5
}

fn point_in_polygon(point: Point, polygon: &[Point]) -> bool {
    if polygon.len() < 3 {
        return false;
    }
    let mut inside = false;
    let mut previous = polygon[polygon.len() - 1];
    for current in polygon {
        if ((current.y > point.y) != (previous.y > point.y))
            && point.x
                < (previous.x - current.x) * (point.y - current.y) / (previous.y - current.y)
                    + current.x
        {
            inside = !inside;
        }
        previous = *current;
    }
    inside
}

fn self_intersects(points: &[Point]) -> bool {
    if points.len() < 4 {
        return false;
    }
    for first in 0..points.len() {
        let first_next = (first + 1) % points.len();
        for second in first + 1..points.len() {
            let second_next = (second + 1) % points.len();
            if first == second
                || first_next == second
                || second_next == first
                || first == 0 && second_next == 0
            {
                continue;
            }
            if segments_intersect(
                points[first],
                points[first_next],
                points[second],
                points[second_next],
            ) {
                return true;
            }
        }
    }
    false
}

fn segments_intersect(a: Point, b: Point, c: Point, d: Point) -> bool {
    let ab_c = cross(a, b, c);
    let ab_d = cross(a, b, d);
    let cd_a = cross(c, d, a);
    let cd_b = cross(c, d, b);
    ab_c.signum() != ab_d.signum() && cd_a.signum() != cd_b.signum()
}

fn cross(a: Point, b: Point, c: Point) -> f64 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

fn minimum_gap(contours: &[ContourTopology]) -> Option<f64> {
    let mut minimum = f64::INFINITY;
    for first in 0..contours.len() {
        for second in first + 1..contours.len() {
            for a in &contours[first].samples {
                for b in &contours[second].samples {
                    minimum = minimum.min(distance(*a, *b));
                }
            }
        }
    }
    minimum.is_finite().then_some(minimum)
}

fn contains_bounds(bounds: Option<Bounds>, point: Point) -> bool {
    bounds.is_some_and(|bounds| {
        point.x >= bounds.x
            && point.x <= bounds.x + bounds.width
            && point.y >= bounds.y
            && point.y <= bounds.y + bounds.height
    })
}

fn distance(a: Point, b: Point) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(data: &str, rule: FillRule) -> PathTopology {
        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"100\" height=\"100\"><path d=\"{data}\" fill=\"black\" fill-rule=\"{}\"/></svg>",
            if rule == FillRule::EvenOdd { "evenodd" } else { "nonzero" }
        );
        let document = crate::svg::scene::VectorDocument::from_svg(&svg).unwrap();
        let crate::svg::scene::Geometry::Path(path) = &document.shapes[0].geometry else {
            panic!()
        };
        analyze(path, rule, 0.1)
    }

    #[test]
    fn decomposes_open_and_closed_subpaths() {
        let topology = path("M0 0L10 0 M20 20L80 20L80 80Z", FillRule::NonZero);
        assert_eq!(topology.subpaths.len(), 2);
        assert!(!topology.subpaths[0].closed);
        assert!(topology.subpaths[1].closed);
    }

    #[test]
    fn evenodd_builds_nested_hole_and_island_hierarchy() {
        let topology = path(
            "M0 0H100V100H0Z M20 20H80V80H20Z M40 40H60V60H40Z",
            FillRule::EvenOdd,
        );
        assert_eq!(topology.filled_components, 2);
        assert_eq!(topology.holes, 1);
        assert_eq!(topology.contours[1].role, SubpathRole::Hole);
        assert_eq!(topology.contours[2].role, SubpathRole::Island);
        assert_eq!(topology.contours[2].parent, Some(1));
    }

    #[test]
    fn detects_figure_eight_self_intersection() {
        let topology = path("M10 10L90 90L10 90L90 10Z", FillRule::EvenOdd);
        assert!(topology.contours[0].self_intersecting);
    }

    #[test]
    fn equivalence_rejects_lost_holes_and_reversed_winding() {
        let original = path("M0 0H100V100H0Z M20 20H80V80H20Z", FillRule::EvenOdd);
        let lost_hole = path("M0 0H100V100H0Z", FillRule::EvenOdd);
        let reversed_outer = path("M0 0V100H100V0Z M20 20H80V80H20Z", FillRule::EvenOdd);

        assert!(!equivalent(&original, &lost_hole));
        assert!(!equivalent(&original, &reversed_outer));
    }
}
