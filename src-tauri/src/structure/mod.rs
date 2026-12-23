//! Conservative, bounded recovery of design relationships between scene shapes.
use crate::timing::Instant;

use serde::Serialize;

use crate::{
    semantic::sampling::{sample_path, shape_bounds, Bounds},
    svg::scene::{Geometry, SvgSerializationOptions, VectorDocument, VectorShape},
    validation::{compare_rgba, render_svg, FidelityWeights},
    vectorization::{Preset, ProcessingMode, StructureSelection, SymmetryMode},
};

#[derive(Clone, Copy, Debug)]
pub struct StructureConfig {
    pub enabled: bool,
    pub symmetry: bool,
    pub shared_geometry: bool,
    pub alignment: bool,
    pub min_confidence: f64,
    pub max_reflection_rms_px: f64,
    pub max_adjustment_px: f64,
    pub max_relative_dimension_variance: f64,
    pub max_global_fidelity_loss: f64,
    pub min_group_members: usize,
}

impl StructureConfig {
    pub fn for_options(
        preset: &Preset,
        mode: &ProcessingMode,
        controls: &StructureSelection,
    ) -> Self {
        let (min_confidence, rms, adjustment, variance, fidelity): (f64, f64, f64, f64, f64) =
            match mode {
                ProcessingMode::Fast => (0.975, 0.30, 0.35, 0.012, 0.012),
                ProcessingMode::Balanced => (0.945, 0.48, 0.60, 0.022, 0.025),
                ProcessingMode::MaxPrecision => (0.970, 0.28, 0.35, 0.014, 0.012),
            };
        let preset_factor: f64 = match preset {
            Preset::Logo => 1.0,
            Preset::LineArt => 0.75,
            Preset::Illustration => 0.45,
            Preset::Detailed => 0.15,
            Preset::Auto => 0.75,
        };
        let strong = controls.symmetry == SymmetryMode::Strong;
        Self {
            enabled: preset_factor > 0.2
                && (controls.shared_geometry
                    || controls.alignment
                    || controls.symmetry != SymmetryMode::Off),
            symmetry: controls.symmetry != SymmetryMode::Off,
            shared_geometry: controls.shared_geometry,
            alignment: controls.alignment,
            min_confidence: (min_confidence - if strong { 0.018 } else { 0.0 }
                + (1.0 - preset_factor) * 0.04)
                .min(0.995),
            max_reflection_rms_px: rms * preset_factor * if strong { 1.25 } else { 1.0 },
            max_adjustment_px: adjustment * preset_factor * if strong { 1.25 } else { 1.0 },
            max_relative_dimension_variance: variance * preset_factor,
            max_global_fidelity_loss: fidelity * preset_factor,
            min_group_members: 2,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StructuralRelation {
    pub kind: String,
    pub member_shapes: Vec<String>,
    pub confidence: f64,
    pub geometric_error: f64,
    pub raster_delta: f64,
    pub complexity_delta: f64,
    pub accepted: bool,
    pub axis: Option<f64>,
    pub canonical_value: Option<f64>,
    pub before_values: Vec<f64>,
    pub reason: String,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StructureSummary {
    pub discovery_time_ms: f64,
    pub geometry_matching_time_ms: f64,
    pub joint_fitting_time_ms: f64,
    pub raster_validation_time_ms: f64,
    pub candidates_evaluated: usize,
    pub relations_accepted: usize,
    pub mirror_groups: usize,
    pub repeated_groups: usize,
    pub shared_radii: usize,
    pub shared_dimensions: usize,
    pub alignments: usize,
    pub equal_spacing_groups: usize,
    pub rotational_groups: usize,
    pub relations: Vec<StructuralRelation>,
}

#[derive(Clone)]
struct Candidate {
    kind: &'static str,
    members: Vec<usize>,
    replacement: Vec<Geometry>,
    confidence: f64,
    error: f64,
    axis: Option<f64>,
    canonical: Option<f64>,
    before: Vec<f64>,
}

pub fn reconstruct_structure(
    document: &mut VectorDocument,
    source: &[u8],
    width: u32,
    height: u32,
    config: StructureConfig,
) -> Result<StructureSummary, String> {
    let started = Instant::now();
    if !config.enabled || document.shapes.len() < config.min_group_members {
        return Ok(StructureSummary::default());
    }
    let discovery = Instant::now();
    let mut candidates = Vec::new();
    if config.shared_geometry {
        candidates.extend(shared_measurement_candidates(document, config));
    }
    if config.alignment {
        candidates.extend(alignment_and_spacing_candidates(document, config));
    }
    if config.symmetry {
        candidates.extend(mirror_candidates(document, config));
    }
    candidates.extend(repetition_candidates(document, config));
    let discovery_ms = discovery.elapsed().as_secs_f64() * 1000.0;
    // Higher-confidence, larger coherent relations win; a shape is only mutated once.
    candidates.sort_by(|a, b| {
        b.confidence
            .total_cmp(&a.confidence)
            .then(b.members.len().cmp(&a.members.len()))
    });
    let matching_ms = (started.elapsed().as_secs_f64() * 1000.0 - discovery_ms).max(0.0);
    let mut summary = StructureSummary {
        discovery_time_ms: discovery_ms,
        geometry_matching_time_ms: matching_ms,
        candidates_evaluated: candidates.len(),
        ..Default::default()
    };
    let mut occupied = vec![false; document.shapes.len()];
    let baseline = fidelity(document, source, width, height)?;
    let fit_started = Instant::now();
    let mut raster_ms = 0.0;
    for candidate in candidates {
        let ids = candidate
            .members
            .iter()
            .map(|&i| document.shapes[i].id.clone())
            .collect::<Vec<_>>();
        let diagnostic_only = candidate
            .members
            .iter()
            .zip(candidate.replacement.iter())
            .all(|(&i, g)| document.shapes[i].geometry == *g);
        if diagnostic_only {
            summary.relations_accepted += 1;
            count_kind(&mut summary, candidate.kind);
            summary.relations.push(relation(
                candidate,
                ids,
                true,
                0.0,
                "Recognized: consistent transformed copies; geometry already canonical",
            ));
            continue;
        }
        if candidate.members.iter().any(|&i| occupied[i]) {
            summary.relations.push(relation(
                candidate,
                ids,
                false,
                0.0,
                "Retained: conflicts with a stronger accepted relation",
            ));
            continue;
        }
        let mut proposed = document.clone();
        for (slot, geometry) in candidate.members.iter().zip(candidate.replacement.iter()) {
            proposed.shapes[*slot].geometry = geometry.clone();
        }
        let raster_started = Instant::now();
        let proposed_fidelity = fidelity(&proposed, source, width, height)?;
        raster_ms += raster_started.elapsed().as_secs_f64() * 1000.0;
        let delta = proposed_fidelity - baseline;
        let accepted = candidate.confidence >= config.min_confidence
            && delta >= -config.max_global_fidelity_loss;
        let reason = if accepted {
            format!("Accepted: shared constraint confidence {:.1}% and whole-group raster delta {delta:+.4}", candidate.confidence*100.0)
        } else {
            format!("Retained: confidence {:.1}% or raster delta {delta:+.4} did not pass conservative gates", candidate.confidence*100.0)
        };
        if accepted {
            *document = proposed;
            for &i in &candidate.members {
                occupied[i] = true;
            }
            summary.relations_accepted += 1;
            count_kind(&mut summary, candidate.kind);
        }
        summary
            .relations
            .push(relation(candidate, ids, accepted, delta, &reason));
    }
    summary.joint_fitting_time_ms =
        (fit_started.elapsed().as_secs_f64() * 1000.0 - raster_ms).max(0.0);
    summary.raster_validation_time_ms = raster_ms;
    Ok(summary)
}

fn fidelity(doc: &VectorDocument, source: &[u8], width: u32, height: u32) -> Result<f64, String> {
    let svg = doc.to_svg(SvgSerializationOptions {
        precision: 6,
        pretty: false,
    });
    let raster = render_svg(&svg, width, height)?;
    Ok(compare_rgba(
        source,
        &raster.pixels,
        width,
        height,
        FidelityWeights::default(),
    )?
    .raster_fidelity)
}

fn relation(
    c: Candidate,
    ids: Vec<String>,
    accepted: bool,
    delta: f64,
    reason: &str,
) -> StructuralRelation {
    StructuralRelation {
        kind: c.kind.into(),
        member_shapes: ids,
        confidence: c.confidence,
        geometric_error: c.error,
        raster_delta: delta,
        complexity_delta: 0.0,
        accepted,
        axis: c.axis,
        canonical_value: c.canonical,
        before_values: c.before,
        reason: reason.into(),
    }
}
fn count_kind(s: &mut StructureSummary, k: &str) {
    match k {
        "verticalMirror" | "horizontalMirror" => s.mirror_groups += 1,
        "equalRadius" => s.shared_radii += 1,
        "equalWidth" | "equalHeight" | "sharedCornerRadius" => s.shared_dimensions += 1,
        "centerXAlignment" | "centerYAlignment" => s.alignments += 1,
        "equalSpacing" => s.equal_spacing_groups += 1,
        "repeatedTranslation" | "repeatedReflection" => s.repeated_groups += 1,
        "rotationalGroup" => s.rotational_groups += 1,
        _ => {}
    }
}

fn compatible(a: &VectorShape, b: &VectorShape) -> bool {
    a.geometry.kind() == b.geometry.kind()
        && a.fill.paint == b.fill.paint
        && (a.fill.opacity - b.fill.opacity).abs() < 0.02
        && (a.opacity - b.opacity).abs() < 0.02
        && a.stroke == b.stroke
        && a.transform.is_identity()
        && b.transform.is_identity()
        && normalized_geometry_error(&a.geometry, &b.geometry) < 0.025
}
fn normalized_geometry_error(a: &Geometry, b: &Geometry) -> f64 {
    match (a, b) {
        (Geometry::Path(a), Geometry::Path(b)) => {
            let a = sample_path(a, 0.35).points;
            let b = sample_path(b, 0.35).points;
            if a.len() < 3 || b.len() < 3 {
                return 1.0;
            }
            let n = 32usize;
            let ba = crate::semantic::sampling::geometry_bounds(
                &Geometry::Path(crate::svg::scene::PathGeometry {
                    commands: a
                        .iter()
                        .enumerate()
                        .map(|(i, p)| {
                            if i == 0 {
                                crate::svg::scene::PathCommand::MoveTo(*p)
                            } else {
                                crate::svg::scene::PathCommand::LineTo(*p)
                            }
                        })
                        .collect(),
                }),
                crate::svg::scene::Transform::IDENTITY,
            );
            let bb = crate::semantic::sampling::geometry_bounds(
                &Geometry::Path(crate::svg::scene::PathGeometry {
                    commands: b
                        .iter()
                        .enumerate()
                        .map(|(i, p)| {
                            if i == 0 {
                                crate::svg::scene::PathCommand::MoveTo(*p)
                            } else {
                                crate::svg::scene::PathCommand::LineTo(*p)
                            }
                        })
                        .collect(),
                }),
                crate::svg::scene::Transform::IDENTITY,
            );
            let (Some(ba), Some(bb)) = (ba, bb) else {
                return 1.0;
            };
            (0..n)
                .map(|i| {
                    let pa = a[i * (a.len() - 1) / (n - 1)];
                    let pb = b[i * (b.len() - 1) / (n - 1)];
                    let ax = (pa.x - ba.x) / ba.width.max(1e-6);
                    let ay = (pa.y - ba.y) / ba.height.max(1e-6);
                    let bx = (pb.x - bb.x) / bb.width.max(1e-6);
                    let by = (pb.y - bb.y) / bb.height.max(1e-6);
                    ((ax - bx).powi(2) + (ay - by).powi(2)).sqrt()
                })
                .sum::<f64>()
                / n as f64
        }
        _ => 0.0,
    }
}
fn center(b: Bounds) -> (f64, f64) {
    (b.x + b.width / 2.0, b.y + b.height / 2.0)
}
fn confidence(error: f64, limit: f64) -> f64 {
    (1.0 - error / limit.max(1e-6) * 0.08).clamp(0.0, 1.0)
}

fn shared_measurement_candidates(doc: &VectorDocument, cfg: StructureConfig) -> Vec<Candidate> {
    let mut out = Vec::new();
    let circles = doc
        .shapes
        .iter()
        .enumerate()
        .filter_map(|(i, s)| {
            if let Geometry::Circle { radius, .. } = s.geometry {
                Some((i, radius))
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    for group in tight_clusters(&circles, cfg.max_relative_dimension_variance) {
        if group.len() >= 2 {
            let vals = group.iter().map(|x| x.1).collect::<Vec<_>>();
            let mean = mean(&vals);
            let err = rms(&vals, mean);
            let members = group.iter().map(|x| x.0).collect::<Vec<_>>();
            let replacement = members
                .iter()
                .map(|&i| match doc.shapes[i].geometry {
                    Geometry::Circle { cx, cy, .. } => Geometry::Circle {
                        cx,
                        cy,
                        radius: mean,
                    },
                    ref g => g.clone(),
                })
                .collect();
            out.push(Candidate {
                kind: "equalRadius",
                members,
                replacement,
                confidence: confidence(err, cfg.max_adjustment_px),
                error: err,
                axis: None,
                canonical: Some(mean),
                before: vals,
            });
        }
    }
    for dimension in [0, 1] {
        let vals = doc
            .shapes
            .iter()
            .enumerate()
            .filter_map(|(i, s)| {
                shape_bounds(s).map(|b| (i, if dimension == 0 { b.width } else { b.height }))
            })
            .collect::<Vec<_>>();
        for group in tight_clusters(&vals, cfg.max_relative_dimension_variance) {
            if group.len() < 3 {
                continue;
            }
            let before = group.iter().map(|x| x.1).collect::<Vec<_>>();
            let canonical = mean(&before);
            let members = group.iter().map(|x| x.0).collect::<Vec<_>>();
            let mut replacement = Vec::new();
            let mut ok = true;
            for &i in &members {
                if let Some(g) = set_dimension(&doc.shapes[i].geometry, dimension, canonical) {
                    replacement.push(g)
                } else {
                    ok = false;
                    break;
                }
            }
            if ok {
                let err = rms(&before, canonical);
                out.push(Candidate {
                    kind: if dimension == 0 {
                        "equalWidth"
                    } else {
                        "equalHeight"
                    },
                    members,
                    replacement,
                    confidence: confidence(err, cfg.max_adjustment_px),
                    error: err,
                    axis: None,
                    canonical: Some(canonical),
                    before,
                });
            }
        }
    }
    let rounded = doc
        .shapes
        .iter()
        .enumerate()
        .filter_map(|(i, s)| {
            if let Geometry::RoundedRect { rx, ry, .. } = s.geometry {
                Some((i, (rx + ry) / 2.0))
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    for group in tight_clusters(&rounded, cfg.max_relative_dimension_variance) {
        if group.len() >= 2 {
            let before = group.iter().map(|x| x.1).collect::<Vec<_>>();
            let v = mean(&before);
            let members = group.iter().map(|x| x.0).collect::<Vec<_>>();
            let replacement = members
                .iter()
                .map(|&i| match doc.shapes[i].geometry {
                    Geometry::RoundedRect {
                        x,
                        y,
                        width,
                        height,
                        ..
                    } => Geometry::RoundedRect {
                        x,
                        y,
                        width,
                        height,
                        rx: v,
                        ry: v,
                    },
                    ref g => g.clone(),
                })
                .collect();
            out.push(Candidate {
                kind: "sharedCornerRadius",
                members,
                replacement,
                confidence: confidence(rms(&before, v), cfg.max_adjustment_px),
                error: rms(&before, v),
                axis: None,
                canonical: Some(v),
                before,
            });
        }
    }
    out
}

fn tight_clusters(values: &[(usize, f64)], tol: f64) -> Vec<Vec<(usize, f64)>> {
    let mut v = values.to_vec();
    v.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut out: Vec<Vec<(usize, f64)>> = Vec::new();
    for x in v {
        if let Some(g) = out.last_mut() {
            let m = mean(&g.iter().map(|x| x.1).collect::<Vec<_>>());
            if (x.1 - m).abs() / m.abs().max(1.0) <= tol {
                g.push(x);
                continue;
            }
        }
        out.push(vec![x]);
    }
    out
}
fn set_dimension(g: &Geometry, d: usize, v: f64) -> Option<Geometry> {
    match *g {
        Geometry::Rect {
            x,
            y,
            width,
            height,
        } => Some(if d == 0 {
            Geometry::Rect {
                x: x + (width - v) / 2.0,
                y,
                width: v,
                height,
            }
        } else {
            Geometry::Rect {
                x,
                y: y + (height - v) / 2.0,
                width,
                height: v,
            }
        }),
        Geometry::RoundedRect {
            x,
            y,
            width,
            height,
            rx,
            ry,
        } => Some(if d == 0 {
            Geometry::RoundedRect {
                x: x + (width - v) / 2.0,
                y,
                width: v,
                height,
                rx,
                ry,
            }
        } else {
            Geometry::RoundedRect {
                x,
                y: y + (height - v) / 2.0,
                width,
                height: v,
                rx,
                ry,
            }
        }),
        Geometry::Circle { cx, cy, .. } => Some(Geometry::Circle {
            cx,
            cy,
            radius: v / 2.0,
        }),
        Geometry::Ellipse { cx, cy, rx, ry } => Some(if d == 0 {
            Geometry::Ellipse {
                cx,
                cy,
                rx: v / 2.0,
                ry,
            }
        } else {
            Geometry::Ellipse {
                cx,
                cy,
                rx,
                ry: v / 2.0,
            }
        }),
        _ => None,
    }
}

fn alignment_and_spacing_candidates(doc: &VectorDocument, cfg: StructureConfig) -> Vec<Candidate> {
    let mut out = Vec::new();
    let bounds = doc
        .shapes
        .iter()
        .enumerate()
        .filter_map(|(i, s)| shape_bounds(s).map(|b| (i, b)))
        .collect::<Vec<_>>();
    for axis in [0, 1] {
        let mut vals = bounds
            .iter()
            .map(|(i, b)| {
                (
                    *i,
                    if axis == 0 {
                        center(*b).0
                    } else {
                        center(*b).1
                    },
                )
            })
            .collect::<Vec<_>>();
        vals.sort_by(|a, b| a.1.total_cmp(&b.1));
        for group in tight_absolute_clusters(&vals, cfg.max_adjustment_px) {
            if group.len() < 3 {
                continue;
            }
            if !group
                .windows(2)
                .all(|pair| compatible(&doc.shapes[pair[0].0], &doc.shapes[pair[1].0]))
            {
                continue;
            }
            let before = group.iter().map(|x| x.1).collect::<Vec<_>>();
            let v = mean(&before);
            let members = group.iter().map(|x| x.0).collect::<Vec<_>>();
            let replacement = members
                .iter()
                .map(|&i| {
                    translate_center(
                        &doc.shapes[i].geometry,
                        axis,
                        v,
                        shape_bounds(&doc.shapes[i]).unwrap(),
                    )
                })
                .collect();
            let err = rms(&before, v);
            out.push(Candidate {
                kind: if axis == 0 {
                    "centerXAlignment"
                } else {
                    "centerYAlignment"
                },
                members,
                replacement,
                confidence: confidence(err, cfg.max_adjustment_px),
                error: err,
                axis: None,
                canonical: Some(v),
                before,
            });
        }
    }
    for axis in [0, 1] {
        let mut ordered = bounds.clone();
        ordered.sort_by(|a, b| {
            if axis == 0 {
                center(a.1).0.total_cmp(&center(b.1).0)
            } else {
                center(a.1).1.total_cmp(&center(b.1).1)
            }
        });
        if ordered.len() >= 3 && ordered.len() <= 12 {
            for win in ordered.windows(3) {
                let cross = if axis == 0 {
                    [center(win[0].1).1, center(win[1].1).1, center(win[2].1).1]
                } else {
                    [center(win[0].1).0, center(win[1].1).0, center(win[2].1).0]
                };
                if rms(&cross, mean(&cross)) > cfg.max_adjustment_px {
                    continue;
                }
                let pos = win
                    .iter()
                    .map(|x| {
                        if axis == 0 {
                            center(x.1).0
                        } else {
                            center(x.1).1
                        }
                    })
                    .collect::<Vec<_>>();
                let spacing = (pos[2] - pos[0]) / 2.0;
                let target = [pos[0], pos[0] + spacing, pos[0] + 2.0 * spacing];
                let err = (pos[1] - target[1]).abs();
                if err > cfg.max_adjustment_px {
                    continue;
                }
                let members = win.iter().map(|x| x.0).collect::<Vec<_>>();
                if !compatible(&doc.shapes[members[0]], &doc.shapes[members[1]])
                    || !compatible(&doc.shapes[members[1]], &doc.shapes[members[2]])
                {
                    continue;
                }
                let replacement = members
                    .iter()
                    .enumerate()
                    .map(|(j, &i)| {
                        translate_center(
                            &doc.shapes[i].geometry,
                            axis,
                            target[j],
                            shape_bounds(&doc.shapes[i]).unwrap(),
                        )
                    })
                    .collect();
                out.push(Candidate {
                    kind: "equalSpacing",
                    members,
                    replacement,
                    confidence: confidence(err, cfg.max_adjustment_px),
                    error: err,
                    axis: None,
                    canonical: Some(spacing),
                    before: pos,
                });
            }
        }
    }
    out
}
fn tight_absolute_clusters(vals: &[(usize, f64)], tol: f64) -> Vec<Vec<(usize, f64)>> {
    let mut out: Vec<Vec<(usize, f64)>> = Vec::new();
    for &x in vals {
        if let Some(g) = out.last_mut() {
            let m = mean(&g.iter().map(|x| x.1).collect::<Vec<_>>());
            if (x.1 - m).abs() <= tol {
                g.push(x);
                continue;
            }
        }
        out.push(vec![x]);
    }
    out
}
fn translate_center(g: &Geometry, axis: usize, target: f64, b: Bounds) -> Geometry {
    let current = if axis == 0 { center(b).0 } else { center(b).1 };
    translate(
        g,
        if axis == 0 { target - current } else { 0.0 },
        if axis == 1 { target - current } else { 0.0 },
    )
}

fn mirror_candidates(doc: &VectorDocument, cfg: StructureConfig) -> Vec<Candidate> {
    let mut out = Vec::new();
    let bounds = doc.shapes.iter().map(shape_bounds).collect::<Vec<_>>();
    for orientation in [0, 1] {
        for i in 0..doc.shapes.len() {
            let Some(a) = bounds[i] else { continue };
            for j in i + 1..doc.shapes.len() {
                let Some(b) = bounds[j] else { continue };
                if !compatible(&doc.shapes[i], &doc.shapes[j]) {
                    continue;
                }
                let (acx, acy) = center(a);
                let (bcx, bcy) = center(b);
                let axis = if orientation == 0 {
                    (acx + bcx) / 2.0
                } else {
                    (acy + bcy) / 2.0
                };
                let cross = if orientation == 0 {
                    (acy - bcy).abs()
                } else {
                    (acx - bcx).abs()
                };
                let size = ((a.width - b.width).powi(2) + (a.height - b.height).powi(2)).sqrt();
                let err = (cross * cross + size * size).sqrt();
                if err > cfg.max_reflection_rms_px {
                    continue;
                }
                let (ga, gb) = joint_fit_pair(
                    &doc.shapes[i].geometry,
                    &doc.shapes[j].geometry,
                    orientation,
                    axis,
                    a,
                    b,
                );
                if ga == doc.shapes[i].geometry && gb == doc.shapes[j].geometry {
                    continue;
                }
                out.push(Candidate {
                    kind: if orientation == 0 {
                        "verticalMirror"
                    } else {
                        "horizontalMirror"
                    },
                    members: vec![i, j],
                    replacement: vec![ga, gb],
                    confidence: confidence(err, cfg.max_reflection_rms_px),
                    error: err,
                    axis: Some(axis),
                    canonical: None,
                    before: vec![],
                });
            }
        }
    }
    out
}
fn joint_fit_pair(
    a: &Geometry,
    b: &Geometry,
    o: usize,
    axis: f64,
    ba: Bounds,
    bbounds: Bounds,
) -> (Geometry, Geometry) {
    let mut aa = a.clone();
    let mut bg = b.clone();
    let sizew = (ba.width + bbounds.width) / 2.0;
    let sizeh = (ba.height + bbounds.height) / 2.0;
    aa = set_dimension(&aa, 0, sizew).unwrap_or(aa);
    bg = set_dimension(&bg, 0, sizew).unwrap_or(bg);
    aa = set_dimension(&aa, 1, sizeh).unwrap_or(aa);
    bg = set_dimension(&bg, 1, sizeh).unwrap_or(bg);
    let (ca, cb) = (center(ba), center(bbounds));
    let cross = if o == 0 {
        (ca.1 + cb.1) / 2.0
    } else {
        (ca.0 + cb.0) / 2.0
    };
    let distance = if o == 0 {
        ((ca.0 - axis).abs() + (cb.0 - axis).abs()) / 2.0
    } else {
        ((ca.1 - axis).abs() + (cb.1 - axis).abs()) / 2.0
    };
    let ta = if o == 0 {
        (axis - distance, cross)
    } else {
        (cross, axis - distance)
    };
    let tb = if o == 0 {
        (axis + distance, cross)
    } else {
        (cross, axis + distance)
    };
    (move_to(&aa, ta), move_to(&bg, tb))
}
fn move_to(g: &Geometry, target: (f64, f64)) -> Geometry {
    let b = shape_bounds_raw(g).unwrap();
    translate(g, target.0 - center(b).0, target.1 - center(b).1)
}
fn shape_bounds_raw(g: &Geometry) -> Option<Bounds> {
    let s = VectorShape {
        id: String::new(),
        geometry: g.clone(),
        fill: crate::svg::scene::Fill {
            paint: crate::svg::scene::Paint::None,
            opacity: 1.0,
            rule: Default::default(),
        },
        stroke: None,
        opacity: 1.0,
        transform: crate::svg::scene::Transform::IDENTITY,
        z_index: 0,
        metadata: crate::svg::scene::ShapeMetadata {
            source: String::new(),
            confidence: None,
        },
    };
    shape_bounds(&s)
}

fn repetition_candidates(doc: &VectorDocument, cfg: StructureConfig) -> Vec<Candidate> {
    let mut out = Vec::new();
    for i in 0..doc.shapes.len() {
        for j in i + 1..doc.shapes.len() {
            if !compatible(&doc.shapes[i], &doc.shapes[j]) {
                continue;
            }
            let (Some(a), Some(b)) = (shape_bounds(&doc.shapes[i]), shape_bounds(&doc.shapes[j]))
            else {
                continue;
            };
            if (a.width - b.width).abs() < 0.05 && (a.height - b.height).abs() < 0.05 {
                out.push(Candidate {
                    kind: "repeatedTranslation",
                    members: vec![i, j],
                    replacement: vec![
                        doc.shapes[i].geometry.clone(),
                        doc.shapes[j].geometry.clone(),
                    ],
                    confidence: 0.99,
                    error: 0.0,
                    axis: None,
                    canonical: None,
                    before: vec![],
                });
            }
        }
    }
    if !matches!(doc.shapes.len(), 3 | 4 | 5 | 6 | 8) {
        return out;
    }
    let members = (0..doc.shapes.len()).collect::<Vec<_>>();
    if members
        .windows(2)
        .all(|w| compatible(&doc.shapes[w[0]], &doc.shapes[w[1]]))
    {
        let centers = members
            .iter()
            .filter_map(|&i| shape_bounds(&doc.shapes[i]).map(center))
            .collect::<Vec<_>>();
        if centers.len() == members.len() {
            let cx = mean(&centers.iter().map(|p| p.0).collect::<Vec<_>>());
            let cy = mean(&centers.iter().map(|p| p.1).collect::<Vec<_>>());
            let radii = centers
                .iter()
                .map(|p| ((p.0 - cx).powi(2) + (p.1 - cy).powi(2)).sqrt())
                .collect::<Vec<_>>();
            let radial = rms(&radii, mean(&radii));
            let mut angles = centers
                .iter()
                .map(|p| (p.1 - cy).atan2(p.0 - cx))
                .collect::<Vec<_>>();
            angles.sort_by(|a, b| a.total_cmp(b));
            let step = std::f64::consts::TAU / members.len() as f64;
            let angular = (0..angles.len())
                .map(|i| {
                    let next = if i + 1 < angles.len() {
                        angles[i + 1]
                    } else {
                        angles[0] + std::f64::consts::TAU
                    };
                    (next - angles[i] - step).abs() * mean(&radii)
                })
                .sum::<f64>()
                / angles.len() as f64;
            let err = (radial.powi(2) + angular.powi(2)).sqrt();
            if err <= cfg.max_reflection_rms_px {
                out.push(Candidate {
                    kind: "rotationalGroup",
                    members: members.clone(),
                    replacement: members
                        .iter()
                        .map(|&i| doc.shapes[i].geometry.clone())
                        .collect(),
                    confidence: confidence(err, cfg.max_reflection_rms_px),
                    error: err,
                    axis: None,
                    canonical: Some(step.to_degrees()),
                    before: radii,
                });
            }
        }
    }
    out
}

fn translate(g: &Geometry, dx: f64, dy: f64) -> Geometry {
    match g {
        Geometry::Circle { cx, cy, radius } => Geometry::Circle {
            cx: cx + dx,
            cy: cy + dy,
            radius: *radius,
        },
        Geometry::Ellipse { cx, cy, rx, ry } => Geometry::Ellipse {
            cx: cx + dx,
            cy: cy + dy,
            rx: *rx,
            ry: *ry,
        },
        Geometry::Rect {
            x,
            y,
            width,
            height,
        } => Geometry::Rect {
            x: x + dx,
            y: y + dy,
            width: *width,
            height: *height,
        },
        Geometry::RoundedRect {
            x,
            y,
            width,
            height,
            rx,
            ry,
        } => Geometry::RoundedRect {
            x: x + dx,
            y: y + dy,
            width: *width,
            height: *height,
            rx: *rx,
            ry: *ry,
        },
        Geometry::Line { from, to } => Geometry::Line {
            from: crate::svg::scene::Point {
                x: from.x + dx,
                y: from.y + dy,
            },
            to: crate::svg::scene::Point {
                x: to.x + dx,
                y: to.y + dy,
            },
        },
        Geometry::Polyline { points } => Geometry::Polyline {
            points: points
                .iter()
                .map(|p| crate::svg::scene::Point {
                    x: p.x + dx,
                    y: p.y + dy,
                })
                .collect(),
        },
        Geometry::Polygon { points } => Geometry::Polygon {
            points: points
                .iter()
                .map(|p| crate::svg::scene::Point {
                    x: p.x + dx,
                    y: p.y + dy,
                })
                .collect(),
        },
        Geometry::Path(path) => {
            let mut p = path.clone();
            for c in &mut p.commands {
                use crate::svg::scene::PathCommand::*;
                match c {
                    MoveTo(p) | LineTo(p) => {
                        p.x += dx;
                        p.y += dy
                    }
                    CubicBezier {
                        control1,
                        control2,
                        to,
                    } => {
                        for p in [control1, control2, to] {
                            p.x += dx;
                            p.y += dy
                        }
                    }
                    QuadraticBezier { control, to } => {
                        for p in [control, to] {
                            p.x += dx;
                            p.y += dy
                        }
                    }
                    Arc { to, .. } => {
                        to.x += dx;
                        to.y += dy
                    }
                    ClosePath => {}
                }
            }
            Geometry::Path(p)
        }
    }
}
fn mean(v: &[f64]) -> f64 {
    v.iter().sum::<f64>() / v.len().max(1) as f64
}
fn rms(v: &[f64], m: f64) -> f64 {
    (v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / v.len().max(1) as f64).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::svg::scene::VectorDocument;
    fn doc(body: &str) -> VectorDocument {
        VectorDocument::from_svg(&format!("<svg width='128' height='128'>{body}</svg>")).unwrap()
    }
    #[test]
    fn equal_radii_cluster_is_jointly_fitted() {
        let d=doc("<circle cx='20' cy='20' r='10'/><circle cx='60' cy='20' r='10.1'/><circle cx='100' cy='20' r='9.9'/>");
        let c = shared_measurement_candidates(
            &d,
            StructureConfig {
                enabled: true,
                symmetry: true,
                shared_geometry: true,
                alignment: true,
                min_confidence: 0.9,
                max_reflection_rms_px: 0.5,
                max_adjustment_px: 0.6,
                max_relative_dimension_variance: 0.03,
                max_global_fidelity_loss: 0.1,
                min_group_members: 2,
            },
        );
        assert!(c
            .iter()
            .any(|x| x.kind == "equalRadius" && x.members.len() == 3));
    }
    #[test]
    fn intentionally_unequal_radii_are_rejected() {
        let d=doc("<circle cx='20' cy='20' r='10'/><circle cx='60' cy='20' r='13'/><circle cx='100' cy='20' r='10'/>");
        let c = shared_measurement_candidates(
            &d,
            StructureConfig {
                enabled: true,
                symmetry: true,
                shared_geometry: true,
                alignment: true,
                min_confidence: 0.9,
                max_reflection_rms_px: 0.5,
                max_adjustment_px: 0.6,
                max_relative_dimension_variance: 0.03,
                max_global_fidelity_loss: 0.1,
                min_group_members: 2,
            },
        );
        assert!(!c
            .iter()
            .any(|x| x.kind == "equalRadius" && x.members.len() == 3));
    }
    #[test]
    fn detects_equal_spacing() {
        let d=doc("<circle cx='20' cy='30' r='5'/><circle cx='50.2' cy='30.1' r='5'/><circle cx='80' cy='29.9' r='5'/>");
        let c = alignment_and_spacing_candidates(
            &d,
            StructureConfig {
                enabled: true,
                symmetry: true,
                shared_geometry: true,
                alignment: true,
                min_confidence: 0.9,
                max_reflection_rms_px: 0.5,
                max_adjustment_px: 0.6,
                max_relative_dimension_variance: 0.03,
                max_global_fidelity_loss: 0.1,
                min_group_members: 2,
            },
        );
        assert!(c.iter().any(|x| x.kind == "equalSpacing"));
    }
    #[test]
    fn detects_mirrored_primitive_pair() {
        let d = doc("<circle cx='30' cy='64.1' r='10'/><circle cx='98' cy='63.9' r='10.1'/>");
        let c = mirror_candidates(
            &d,
            StructureConfig {
                enabled: true,
                symmetry: true,
                shared_geometry: true,
                alignment: true,
                min_confidence: 0.9,
                max_reflection_rms_px: 0.5,
                max_adjustment_px: 0.6,
                max_relative_dimension_variance: 0.03,
                max_global_fidelity_loss: 0.1,
                min_group_members: 2,
            },
        );
        assert!(c.iter().any(|x| x.kind == "verticalMirror"));
    }
    #[test]
    fn large_asymmetry_is_not_mirrored() {
        let d = doc("<circle cx='30' cy='60' r='10'/><circle cx='98' cy='68' r='13'/>");
        let c = mirror_candidates(
            &d,
            StructureConfig {
                enabled: true,
                symmetry: true,
                shared_geometry: true,
                alignment: true,
                min_confidence: 0.9,
                max_reflection_rms_px: 0.5,
                max_adjustment_px: 0.6,
                max_relative_dimension_variance: 0.03,
                max_global_fidelity_loss: 0.1,
                min_group_members: 2,
            },
        );
        assert!(c.is_empty());
    }
    #[test]
    fn mode_thresholds_are_stricter_at_max_precision() {
        let controls = StructureSelection::default();
        let b = StructureConfig::for_options(&Preset::Logo, &ProcessingMode::Balanced, &controls);
        let m =
            StructureConfig::for_options(&Preset::Logo, &ProcessingMode::MaxPrecision, &controls);
        assert!(m.min_confidence > b.min_confidence && m.max_adjustment_px < b.max_adjustment_px);
    }
}
