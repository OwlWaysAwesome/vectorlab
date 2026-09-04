use vectorlab_lib::{
    adaptive::{analyze_error_regions, AdaptiveContext, ErrorCause},
    appearance::compositing::{CompositeDiagnostic, CompositingSummary},
    structure::{StructuralRelation, StructureSummary},
    svg::scene::VectorDocument,
    validation::render_svg,
    vectorization::Preset,
};

struct Case {
    name: String,
    expected: ErrorCause,
    reference: String,
    candidate: String,
}

fn main() -> Result<(), String> {
    let mut cases = Vec::new();
    let circle = |cx: f64, cy: f64, r: f64, fill: &str, opacity: f64| {
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><circle cx="{cx}" cy="{cy}" r="{r}" fill="{fill}" fill-opacity="{opacity}"/></svg>"##
        )
    };
    for (name, expected, candidate) in [
        (
            "circle-radius-small",
            ErrorCause::Size,
            circle(32.0, 32.0, 17.5, "#3366cc", 1.0),
        ),
        (
            "circle-radius-large",
            ErrorCause::Size,
            circle(32.0, 32.0, 18.5, "#3366cc", 1.0),
        ),
        (
            "circle-center-x-left",
            ErrorCause::Position,
            circle(31.5, 32.0, 18.0, "#3366cc", 1.0),
        ),
        (
            "circle-center-x-right",
            ErrorCause::Position,
            circle(32.5, 32.0, 18.0, "#3366cc", 1.0),
        ),
        (
            "circle-center-y",
            ErrorCause::Position,
            circle(32.0, 32.5, 18.0, "#3366cc", 1.0),
        ),
    ] {
        cases.push(Case {
            name: name.into(),
            expected,
            reference: circle(32.0, 32.0, 18.0, "#3366cc", 1.0),
            candidate,
        });
    }
    let ellipse_ref = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><ellipse cx="32" cy="32" rx="22" ry="13" fill="#3366cc"/></svg>"##;
    for (name, candidate) in [
        (
            "ellipse-rx",
            ellipse_ref.replace("rx=\"22\"", "rx=\"21.5\""),
        ),
        (
            "ellipse-ry",
            ellipse_ref.replace("ry=\"13\"", "ry=\"13.5\""),
        ),
    ] {
        cases.push(Case {
            name: name.into(),
            expected: ErrorCause::Size,
            reference: ellipse_ref.into(),
            candidate,
        });
    }
    let rect_ref = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><rect x="12" y="14" width="40" height="34" rx="7" fill="#3366cc"/></svg>"##;
    for (name, candidate) in [
        (
            "rect-width",
            rect_ref.replace("width=\"40\"", "width=\"39.5\""),
        ),
        (
            "rect-height",
            rect_ref.replace("height=\"34\"", "height=\"33.5\""),
        ),
        ("rounded-radius", rect_ref.replace("rx=\"7\"", "rx=\"5\"")),
        (
            "primitive-position",
            rect_ref.replace("x=\"12\"", "x=\"12.5\""),
        ),
    ] {
        cases.push(Case {
            name: name.into(),
            expected: if name == "primitive-position" {
                ErrorCause::Position
            } else {
                ErrorCause::Size
            },
            reference: rect_ref.into(),
            candidate,
        });
    }

    let path_ref = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><path d="M8 45 C18 8 45 8 56 45 C43 54 20 54 8 45 Z" fill="#e85d45"/></svg>"##;
    for (name, from, to) in [
        ("cubic-control-1", "C18 8", "C20 8"),
        ("cubic-control-2", "45 8", "43 8"),
        ("cubic-underfit", "C18 8 45 8", "C22 14 41 14"),
        ("local-contour-shift", "56 45", "55 45"),
        ("cusp-adjacent", "43 54", "42 53"),
        ("long-path-one-segment", "20 54", "21 52"),
    ] {
        cases.push(Case {
            name: name.into(),
            expected: ErrorCause::CurveFit,
            reference: path_ref.into(),
            candidate: path_ref.replace(from, to),
        });
    }
    let line_ref = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><path d="M8 32 C24 25 40 25 56 32" fill="none" stroke="#14213d" stroke-width="3"/></svg>"##;
    cases.push(Case {
        name: "line-versus-curve".into(),
        expected: ErrorCause::StrokeGeometry,
        reference: line_ref.into(),
        candidate: line_ref.replace("C24 25 40 25 56 32", "L56 32"),
    });
    cases.push(Case {
        name: "curve-overfit".into(),
        expected: ErrorCause::StrokeGeometry,
        reference: line_ref.into(),
        candidate: line_ref.replace("C24 25 40 25", "C18 19 46 19"),
    });

    for (i, color) in ["#5566cc", "#337fcc", "#5968b0", "#2160e8"]
        .into_iter()
        .enumerate()
    {
        cases.push(Case {
            name: format!("fill-rgb-{i}"),
            expected: ErrorCause::FillColor,
            reference: circle(32.0, 32.0, 18.0, "#3366cc", 1.0),
            candidate: circle(32.0, 32.0, 18.0, color, 1.0),
        });
    }
    for (i, opacity) in [0.50, 0.82, 0.90].into_iter().enumerate() {
        cases.push(Case {
            name: format!("fill-opacity-{i}"),
            expected: ErrorCause::Opacity,
            reference: circle(32.0, 32.0, 18.0, "#3366cc", 0.7),
            candidate: circle(32.0, 32.0, 18.0, "#3366cc", opacity),
        });
    }
    let stroke_ref = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><path d="M10 32 L54 32" fill="none" stroke="#14213d" stroke-width="4" stroke-linecap="round"/></svg>"##;
    for (name, expected, candidate) in [
        (
            "stroke-width-thin",
            ErrorCause::StrokeWidth,
            stroke_ref.replace("stroke-width=\"4\"", "stroke-width=\"3\""),
        ),
        (
            "stroke-width-thick",
            ErrorCause::StrokeWidth,
            stroke_ref.replace("stroke-width=\"4\"", "stroke-width=\"5\""),
        ),
        (
            "stroke-cap",
            ErrorCause::StrokeGeometry,
            stroke_ref.replace("linecap=\"round\"", "linecap=\"butt\""),
        ),
    ] {
        cases.push(Case {
            name: name.into(),
            expected,
            reference: stroke_ref.into(),
            candidate,
        });
    }

    let clean = circle(32.0, 32.0, 18.0, "#3366cc", 1.0);
    for i in 0..4 {
        cases.push(Case {
            name: format!("isolated-noise-{i}"),
            expected: ErrorCause::Unknown,
            reference: clean.clone(),
            candidate: clean.clone(),
        });
    }

    let mut exact = 0;
    let mut routing = 0;
    let mut unknown = 0;
    let mut incorrect = 0;
    let mut confusion = std::collections::BTreeMap::<String, usize>::new();
    let mut record = |name: &str, expected: ErrorCause, predicted: ErrorCause| {
        if predicted == expected {
            exact += 1;
        } else if predicted == ErrorCause::Unknown {
            unknown += 1;
        } else if route(predicted) == route(expected) {
            routing += 1;
        } else {
            incorrect += 1;
        }
        *confusion
            .entry(format!("{:?}->{:?}", expected, predicted))
            .or_default() += 1;
        println!("{name} expected={expected:?} predicted={predicted:?}");
    };
    for case in &cases {
        let source = render_svg(&case.reference, 64, 64)?.pixels;
        let document = VectorDocument::from_svg(&case.candidate)?;
        let predicted = analyze_error_regions(
            &document,
            &source,
            64,
            64,
            &Preset::Logo,
            AdaptiveContext::default(),
        )?
        .first()
        .map_or(ErrorCause::Unknown, |r| r.cause);
        record(&case.name, case.expected, predicted);
    }
    let structural_reference = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><circle cx="25" cy="32" r="14" fill="#3366cc"/><circle cx="39" cy="32" r="14" fill="#3366cc"/></svg>"##;
    let structural_candidate = structural_reference.replace("r=\"14\"", "r=\"13\"");
    let source = render_svg(structural_reference, 64, 64)?.pixels;
    let document = VectorDocument::from_svg(&structural_candidate)?;
    let members = document
        .shapes
        .iter()
        .map(|s| s.id.clone())
        .collect::<Vec<_>>();
    let structure = StructureSummary {
        relations: vec![StructuralRelation {
            kind: "shared-radius".into(),
            member_shapes: members,
            confidence: 0.99,
            geometric_error: 0.1,
            raster_delta: 0.0,
            complexity_delta: 0.0,
            accepted: true,
            axis: None,
            canonical_value: Some(14.0),
            before_values: vec![13.0, 13.0],
            reason: "controlled established relation".into(),
        }],
        ..Default::default()
    };
    let predicted = analyze_error_regions(
        &document,
        &source,
        64,
        64,
        &Preset::Logo,
        AdaptiveContext {
            structure: Some(&structure),
            ..Default::default()
        },
    )?
    .first()
    .map_or(ErrorCause::Unknown, |r| r.cause);
    record(
        "structural-shared-radius",
        ErrorCause::StructuralRelationship,
        predicted,
    );

    let composite_reference = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><circle cx="25" cy="32" r="18" fill="#ef334f" fill-opacity=".6"/><circle cx="39" cy="32" r="18" fill="#2767d8" fill-opacity=".6"/></svg>"##;
    let composite_candidate = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><circle cx="39" cy="32" r="18" fill="#2767d8" fill-opacity=".6"/><circle cx="25" cy="32" r="18" fill="#ef334f" fill-opacity=".6"/></svg>"##.to_string();
    let source = render_svg(composite_reference, 64, 64)?.pixels;
    let document = VectorDocument::from_svg(&composite_candidate)?;
    let shape_ids = document
        .shapes
        .iter()
        .map(|s| s.id.clone())
        .collect::<Vec<_>>();
    let composite = CompositingSummary {
        overlap_graph_time_ms: 0.0,
        evidence_analysis_time_ms: 0.0,
        candidate_solving_time_ms: 0.0,
        raster_validation_time_ms: 0.0,
        cache_hits: 0,
        groups_evaluated: 1,
        groups_reconstructed: 1,
        skip_reason: None,
        diagnostics: vec![CompositeDiagnostic {
            group_id: 1,
            shape_ids: shape_ids.clone(),
            overlap_pixels: 400,
            layers: vec![],
            original_order: shape_ids.clone(),
            final_order: shape_ids,
            overlap_agreement: 0.99,
            overlap_perceptual_before: 0.0,
            overlap_perceptual_after: 0.0,
            overlap_alpha_before: 0.1,
            overlap_alpha_after: 0.0,
            local_fidelity_before: 90.0,
            local_fidelity_after: 99.0,
            global_fidelity_before: 90.0,
            global_fidelity_after: 99.0,
            accepted: true,
            reason: "controlled established pair".into(),
        }],
    };
    let predicted = analyze_error_regions(
        &document,
        &source,
        64,
        64,
        &Preset::Logo,
        AdaptiveContext {
            compositing: Some(&composite),
            ..Default::default()
        },
    )?
    .first()
    .map_or(ErrorCause::Unknown, |r| r.cause);
    record("compositing-order", ErrorCause::LayerCompositing, predicted);

    let topology_reference = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><path d="M10 10 L54 10 L54 54 L10 54 Z M22 22 L22 42 L42 42 L42 22 Z" fill="#3366cc" fill-rule="evenodd"/></svg>"##;
    let topology_candidate = topology_reference.replace("L22 42 L42 42", "L44 44 L20 44");
    let source = render_svg(topology_reference, 64, 64)?.pixels;
    let document = VectorDocument::from_svg(&topology_candidate)?;
    let predicted = analyze_error_regions(
        &document,
        &source,
        64,
        64,
        &Preset::Logo,
        AdaptiveContext::default(),
    )?
    .first()
    .map_or(ErrorCause::Unknown, |r| r.cause);
    record("unsupported-topology", ErrorCause::TopologyRisk, predicted);

    let lowres_reference = path_ref;
    let source = render_svg(lowres_reference, 64, 64)?.pixels;
    let mut document = VectorDocument::from_svg(&lowres_reference.replace("C18 8", "C21 10"))?;
    document.shapes[0].metadata.source = "lowres-stabilized-mask".into();
    let predicted = analyze_error_regions(
        &document,
        &source,
        64,
        64,
        &Preset::Logo,
        AdaptiveContext::default(),
    )?
    .first()
    .map_or(ErrorCause::Unknown, |r| r.cause);
    record(
        "lowres-local-boundary",
        ErrorCause::LowResolutionGeometry,
        predicted,
    );

    let total = cases.len() + 4;
    println!(
        "Attribution corpus: cases={} exact={} routing_parent={} unknown={} incorrect_confident={}",
        total, exact, routing, unknown, incorrect
    );
    for (pair, count) in confusion {
        println!("  {pair}: {count}");
    }
    Ok(())
}

fn route(cause: ErrorCause) -> &'static str {
    match cause {
        ErrorCause::PrimitiveMismatch | ErrorCause::Position | ErrorCause::Size => "primitive",
        ErrorCause::CurveFit | ErrorCause::GeometryBoundary => "path",
        ErrorCause::StructuralRelationship => "structure",
        ErrorCause::FillColor | ErrorCause::Opacity => "paint",
        ErrorCause::StrokeWidth | ErrorCause::StrokeGeometry => "stroke",
        ErrorCause::LayerCompositing => "compositing",
        ErrorCause::LowResolutionGeometry => "lowres",
        ErrorCause::TopologyRisk => "topology",
        ErrorCause::Unknown => "unknown",
    }
}
