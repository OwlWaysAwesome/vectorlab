use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::Instant,
};

use serde::{Deserialize, Serialize};
use vectorlab_lib::{
    svg::scene::VectorDocument,
    validation::{compare_rgba, render_svg, FidelityWeights},
    vectorization::{
        vectorize, vectorize_without_semantics, Preset, ProcessingMode, VectorizationOptions,
        VectorizationRequest,
    },
};

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Case {
    id: String,
    dataset: String,
    category: String,
    source_type: String,
    license_source_note: String,
    width: u32,
    height: u32,
    apparent_resolution: u32,
    alpha_present: bool,
    background_type: String,
    degradation: String,
    reference_svg_available: bool,
    expected_scope: String,
    notes: String,
    input: String,
    reference_svg: Option<String>,
    sha256: String,
    excluded: bool,
    exclusion_reason: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ResultRow {
    case_id: String,
    dataset: String,
    category: String,
    system: String,
    available: bool,
    valid: bool,
    error: Option<String>,
    raster_fidelity: Option<f64>,
    perceptual_error: Option<f64>,
    alpha_error: Option<f64>,
    edge_error: Option<f64>,
    reference_1x_fidelity: Option<f64>,
    reference_4x_fidelity: Option<f64>,
    reference_16x_fidelity: Option<f64>,
    shape_count: Option<usize>,
    node_count: Option<usize>,
    path_commands: Option<usize>,
    primitive_count: Option<usize>,
    svg_bytes: Option<usize>,
    processing_ms: Option<f64>,
    topology_signature: Option<String>,
    feature_inventory: BTreeMap<String, usize>,
    tracing_ms: Option<f64>,
    semantic_ms: Option<f64>,
    simplification_ms: Option<f64>,
    appearance_ms: Option<f64>,
    structural_ms: Option<f64>,
    low_resolution_ms: Option<f64>,
    adaptive_refinement_ms: Option<f64>,
    engine_reported_ms: Option<f64>,
    evaluation_render_ms: Option<f64>,
}

fn main() -> Result<(), String> {
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf();
    let m16_dir = workspace.join("benchmarks/m16");
    let m18_dir = workspace.join("benchmarks/m18");
    let final_dir = m18_dir.join("final");

    for dir in ["outputs/system-a", "outputs/system-b", "outputs/system-c"] {
        fs::create_dir_all(final_dir.join(dir)).map_err(err)?;
    }

    let manifest_bytes = fs::read(m16_dir.join("manifest.json")).map_err(err)?;
    let mut manifest: Vec<Case> = serde_json::from_slice(&manifest_bytes).map_err(err)?;
    manifest.sort_by(|a, b| a.id.cmp(&b.id));

    let mut rows = Vec::new();
    for (n, case) in manifest.iter().enumerate() {
        if case.excluded {
            continue;
        }
        let input_path = m16_dir.join(&case.input);
        let bytes = fs::read(&input_path)
            .map_err(|e| format!("Failed to read {}: {e}", input_path.display()))?;

        for (system, mode, semantic) in [
            ("system-a", ProcessingMode::Balanced, true),
            ("system-b", ProcessingMode::MaxPrecision, true),
            ("system-c", ProcessingMode::Balanced, false),
        ] {
            let started = Instant::now();
            let request = request(&case.id, bytes.clone(), mode);
            let result = if semantic {
                vectorize(request)
            } else {
                vectorize_without_semantics(request)
            };
            match result {
                Ok(result) => {
                    let output = final_dir
                        .join("outputs")
                        .join(system)
                        .join(format!("{}.svg", case.id));
                    fs::write(&output, &result.svg).map_err(err)?;
                    let mut row = score(
                        case,
                        system,
                        &result.svg,
                        started.elapsed().as_secs_f64() * 1000.0,
                        &m16_dir,
                    )?;
                    row.tracing_ms = Some(result.tracing_time_ms as f64);
                    row.engine_reported_ms = Some(result.processing_time_ms as f64);
                    row.semantic_ms = result
                        .semantic
                        .as_ref()
                        .map(|x| x.analysis_time_ms + x.candidate_validation_time_ms);
                    row.simplification_ms = result.simplification.as_ref().map(|x| {
                        x.topology_analysis_time_ms
                            + x.fitting_time_ms
                            + x.geometric_checks_time_ms
                            + x.raster_validation_time_ms
                    });
                    row.appearance_ms = result.appearance.as_ref().map(|x| {
                        x.alpha_analysis_time_ms
                            + x.stroke_geometry_analysis_time_ms
                            + x.centerline_fitting_time_ms
                            + x.raster_validation_time_ms
                    });
                    row.structural_ms = result.structure.as_ref().map(|x| {
                        x.discovery_time_ms
                            + x.geometry_matching_time_ms
                            + x.joint_fitting_time_ms
                            + x.raster_validation_time_ms
                    });
                    row.low_resolution_ms = result.low_resolution.as_ref().map(|x| {
                        x.classification_time_ms
                            + x.source_grid_time_ms
                            + x.edge_extraction_time_ms
                            + x.primitive_fitting_time_ms
                            + x.mask_tracing_time_ms
                            + x.validation_time_ms
                    });
                    row.adaptive_refinement_ms =
                        result.adaptive_refinement.as_ref().map(|x| x.total_time_ms);
                    rows.push(row);
                }
                Err(error) => rows.push(failed(case, system, error)),
            }
        }

        let external = m16_dir
            .join("external/vectorizer-ai")
            .join(format!("{}.svg", case.id));
        if external.exists() {
            match fs::read_to_string(&external) {
                Ok(svg) => rows.push(score(case, "system-d", &svg, 0.0, &m16_dir)?),
                Err(error) => rows.push(failed(case, "system-d", error.to_string())),
            }
        } else {
            rows.push(missing(case, "system-d"));
        }

        if (n + 1) % 10 == 0 || n + 1 == manifest.len() {
            eprintln!("[{}/{}] completed {}", n + 1, manifest.len(), case.id);
        }
    }

    fs::write(
        final_dir.join("results.json"),
        serde_json::to_vec_pretty(&rows).unwrap(),
    )
    .map_err(err)?;
    fs::write(final_dir.join("results.csv"), results_csv(&rows)).map_err(err)?;

    eprintln!(
        "Completed 170-case evaluation: {} rows written to {}",
        rows.len(),
        final_dir.join("results.json").display()
    );
    Ok(())
}

fn request(id: &str, bytes: Vec<u8>, mode: ProcessingMode) -> VectorizationRequest {
    VectorizationRequest {
        filename: id.into(),
        bytes,
        options: VectorizationOptions {
            mode,
            preset: Preset::Auto,
            color_precision: 8,
            filter_speckle: 1,
            path_precision: 3,
            corner_threshold: 60,
            length_threshold: 2.0,
            splice_threshold: 45,
            hierarchical: true,
            background: Default::default(),
            structure: Default::default(),
        },
    }
}

fn score(
    case: &Case,
    system: &str,
    svg: &str,
    processing_ms: f64,
    root: &Path,
) -> Result<ResultRow, String> {
    if svg.contains("<image") || svg.contains("data:image") {
        return Ok(failed(case, system, "embedded raster image".into()));
    }
    let input = image::open(root.join(&case.input)).map_err(err)?.to_rgba8();
    let render_started = Instant::now();
    let rendered = match render_svg(svg, case.width, case.height) {
        Ok(x) => x,
        Err(e) => return Ok(failed(case, system, e)),
    };
    let evaluation_render_ms = render_started.elapsed().as_secs_f64() * 1000.0;
    let metrics = compare_rgba(
        input.as_raw(),
        &rendered.pixels,
        case.width,
        case.height,
        FidelityWeights::default(),
    )?;
    let scene = VectorDocument::from_svg(svg).ok();
    let stats = scene.as_ref().map(VectorDocument::statistics);
    let (r1, r4, r16) = if case.dataset == "A" {
        let reference = fs::read_to_string(case.reference_svg.as_ref().unwrap()).map_err(err)?;
        (
            Some(reference_fidelity(&reference, svg, case.width)?),
            Some(reference_fidelity(
                &reference,
                svg,
                case.width.saturating_mul(4).min(1024),
            )?),
            Some(reference_fidelity(
                &reference,
                svg,
                case.width.saturating_mul(16).min(2048),
            )?),
        )
    } else {
        (None, None, None)
    };
    let inventory = inventory(svg);
    let primitives = ["circle", "ellipse", "rect", "line", "polygon", "polyline"]
        .iter()
        .map(|k| inventory.get(*k).copied().unwrap_or(0))
        .sum();
    Ok(ResultRow {
        case_id: case.id.clone(),
        dataset: case.dataset.clone(),
        category: case.category.clone(),
        system: system.into(),
        available: true,
        valid: true,
        error: None,
        raster_fidelity: Some(metrics.raster_fidelity),
        perceptual_error: Some(metrics.perceptual_color_error),
        alpha_error: Some(metrics.alpha_error),
        edge_error: Some(metrics.edge_error),
        reference_1x_fidelity: r1,
        reference_4x_fidelity: r4,
        reference_16x_fidelity: r16,
        shape_count: stats.as_ref().map(|s| s.shape_count),
        node_count: stats.as_ref().map(|s| s.node_count),
        path_commands: stats.as_ref().map(|s| s.path_command_count),
        primitive_count: Some(primitives),
        svg_bytes: Some(svg.len()),
        processing_ms: Some(processing_ms),
        topology_signature: scene.map(|d| topology_label(&d)),
        feature_inventory: inventory,
        tracing_ms: None,
        semantic_ms: None,
        simplification_ms: None,
        appearance_ms: None,
        structural_ms: None,
        low_resolution_ms: None,
        adaptive_refinement_ms: None,
        engine_reported_ms: None,
        evaluation_render_ms: Some(evaluation_render_ms),
    })
}

fn reference_fidelity(reference: &str, candidate: &str, size: u32) -> Result<f64, String> {
    let a = render_svg(reference, size, size)?.pixels;
    let b = render_svg(candidate, size, size)?.pixels;
    Ok(compare_rgba(&a, &b, size, size, FidelityWeights::default())?.raster_fidelity)
}

fn topology_label(document: &VectorDocument) -> String {
    format!(
        "shapes:{};paths:{};nodes:{}",
        document.statistics().shape_count,
        document
            .statistics()
            .primitive_types
            .get("Path")
            .copied()
            .unwrap_or(0),
        document.statistics().node_count
    )
}

fn inventory(svg: &str) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    for key in [
        "path",
        "circle",
        "ellipse",
        "rect",
        "polygon",
        "polyline",
        "line",
        "stroke",
        "opacity",
        "transform",
        "g",
        "use",
        "linearGradient",
        "radialGradient",
        "mask",
        "clipPath",
        "filter",
    ] {
        let needle = if ["stroke", "opacity", "transform"].contains(&key) {
            format!("{key}=")
        } else {
            format!("<{key}")
        };
        out.insert(key.into(), svg.matches(&needle).count());
    }
    out
}

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

fn failed(case: &Case, system: &str, error: String) -> ResultRow {
    ResultRow {
        case_id: case.id.clone(),
        dataset: case.dataset.clone(),
        category: case.category.clone(),
        system: system.into(),
        available: true,
        valid: false,
        error: Some(error),
        raster_fidelity: None,
        perceptual_error: None,
        alpha_error: None,
        edge_error: None,
        reference_1x_fidelity: None,
        reference_4x_fidelity: None,
        reference_16x_fidelity: None,
        shape_count: None,
        node_count: None,
        path_commands: None,
        primitive_count: None,
        svg_bytes: None,
        processing_ms: None,
        topology_signature: None,
        feature_inventory: BTreeMap::new(),
        tracing_ms: None,
        semantic_ms: None,
        simplification_ms: None,
        appearance_ms: None,
        structural_ms: None,
        low_resolution_ms: None,
        adaptive_refinement_ms: None,
        engine_reported_ms: None,
        evaluation_render_ms: None,
    }
}

fn missing(case: &Case, system: &str) -> ResultRow {
    let mut r = failed(case, system, "missing external output".into());
    r.available = false;
    r
}

fn results_csv(rows: &[ResultRow]) -> String {
    let mut s = String::from("case_id,dataset,category,system,available,valid,raster_fidelity,perceptual_error,alpha_error,edge_error,reference_1x_fidelity,reference_4x_fidelity,reference_16x_fidelity,shape_count,node_count,path_commands,primitive_count,svg_bytes,processing_ms,tracing_ms,semantic_ms,simplification_ms,appearance_ms,structural_ms,low_resolution_ms,adaptive_refinement_ms,engine_reported_ms,evaluation_render_ms,error\n");
    for r in rows {
        s.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}\n",
            r.case_id,
            r.dataset,
            r.category,
            r.system,
            r.available,
            r.valid,
            opt(r.raster_fidelity),
            opt(r.perceptual_error),
            opt(r.alpha_error),
            opt(r.edge_error),
            opt(r.reference_1x_fidelity),
            opt(r.reference_4x_fidelity),
            opt(r.reference_16x_fidelity),
            r.shape_count.map_or(String::new(), |x| x.to_string()),
            r.node_count.map_or(String::new(), |x| x.to_string()),
            r.path_commands.map_or(String::new(), |x| x.to_string()),
            r.primitive_count.map_or(String::new(), |x| x.to_string()),
            r.svg_bytes.map_or(String::new(), |x| x.to_string()),
            opt(r.processing_ms),
            opt(r.tracing_ms),
            opt(r.semantic_ms),
            opt(r.simplification_ms),
            opt(r.appearance_ms),
            opt(r.structural_ms),
            opt(r.low_resolution_ms),
            opt(r.adaptive_refinement_ms),
            opt(r.engine_reported_ms),
            opt(r.evaluation_render_ms),
            r.error.as_deref().unwrap_or("").replace(',', ";")
        ));
    }
    s
}

fn opt(v: Option<f64>) -> String {
    v.map_or(String::new(), |x| format!("{x:.8}"))
}
