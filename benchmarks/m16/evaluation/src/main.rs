use std::{collections::BTreeMap, fs, path::{Path, PathBuf}, time::Instant};
use image::{codecs::{jpeg::JpegEncoder, png::PngEncoder}, imageops::FilterType, ExtendedColorType, ImageEncoder, Rgba, RgbaImage};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use vectorlab::{
    svg::scene::VectorDocument,
    validation::{compare_rgba, render_svg, FidelityWeights},
    vectorization::{vectorize, vectorize_without_semantics, Preset, ProcessingMode, VectorizationOptions, VectorizationRequest},
};

const A_REFS: &[(&str, &str)] = &[
    ("circle-128.svg", "primitive"), ("semantic-ellipse.svg", "primitive"),
    ("rectangle-128.svg", "primitive"), ("semantic-rounded-rectangle.svg", "primitive"),
    ("semantic-triangle.svg", "polygon"), ("curve-compound-ring.svg", "compound-hole"),
    ("curve-heart-cusp.svg", "freeform"), ("curve-organic-blob.svg", "freeform"),
    ("curve-smooth-s.svg", "freeform"), ("curve-thin-cutout-logo.svg", "compound-hole"),
    ("structure-flagship.svg", "symmetric"), ("multi-shape-icon-128.svg", "mixed-logo"),
    ("stroke-circle.svg", "stroke"), ("stroke-line-round.svg", "stroke"),
    ("stroke-rounded-rect.svg", "stroke"), ("alpha-translucent-icon.svg", "transparent"),
    ("alpha-overlap-circles.svg", "compositing"), ("composite-rectangles-30-70.svg", "compositing"),
    ("composite-colored-background.svg", "compositing"), ("pretrace-circle-rect.svg", "transparent"),
    ("pretrace-ellipses.svg", "transparent"), ("known-bg-circles-white.svg", "opaque-background"),
    ("lowres-freeform-leaf.svg", "low-resolution"), ("lowres-freeform-flagship.svg", "low-resolution"),
    ("two-color-128.svg", "flat-logo"),
];

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Case {
    id: String, dataset: String, category: String, source_type: String,
    license_source_note: String, width: u32, height: u32, apparent_resolution: u32,
    alpha_present: bool, background_type: String, degradation: String,
    reference_svg_available: bool, expected_scope: String, notes: String,
    input: String, reference_svg: Option<String>, sha256: String, excluded: bool,
    exclusion_reason: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ResultRow {
    case_id: String, dataset: String, category: String, system: String, available: bool,
    valid: bool, error: Option<String>, raster_fidelity: Option<f64>, perceptual_error: Option<f64>,
    alpha_error: Option<f64>, edge_error: Option<f64>, reference_1x_fidelity: Option<f64>, reference_4x_fidelity: Option<f64>,
    reference_16x_fidelity: Option<f64>, shape_count: Option<usize>, node_count: Option<usize>,
    path_commands: Option<usize>, primitive_count: Option<usize>, svg_bytes: Option<usize>,
    processing_ms: Option<f64>, topology_signature: Option<String>, feature_inventory: BTreeMap<String, usize>,
    tracing_ms: Option<f64>, semantic_ms: Option<f64>, simplification_ms: Option<f64>,
    appearance_ms: Option<f64>, structural_ms: Option<f64>, low_resolution_ms: Option<f64>,
    adaptive_refinement_ms: Option<f64>, engine_reported_ms: Option<f64>, evaluation_render_ms: Option<f64>,
}

fn main() -> Result<(), String> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
    let workspace = root.parent().unwrap().parent().unwrap().to_path_buf();
    for generated in ["inputs", "outputs", "contact-sheets", "difference-maps", "outliers", "charts"] {
        let path = root.join(generated);
        if path.exists() { fs::remove_dir_all(path).map_err(err)?; }
    }
    let mut manifest = prepare_dataset(&root, &workspace)?;
    manifest.sort_by(|a, b| a.id.cmp(&b.id));
    let manifest_bytes = serde_json::to_vec_pretty(&manifest).unwrap();
    fs::write(root.join("manifest.json"), &manifest_bytes).map_err(err)?;
    fs::write(root.join("manifest.csv"), manifest_csv(&manifest)).map_err(err)?;
    let manifest_hash = sha256(&manifest_bytes);
    fs::write(root.join("MANIFEST.sha256"), format!("{manifest_hash}  manifest.json\n")).map_err(err)?;

    for dir in ["outputs/system-a", "outputs/system-b", "outputs/system-c", "contact-sheets", "difference-maps", "outliers", "charts"] {
        fs::create_dir_all(root.join(dir)).map_err(err)?;
    }
    let mut rows = Vec::new();
    for (n, case) in manifest.iter().enumerate() {
        eprintln!("[{}/{}] {}", n + 1, manifest.len(), case.id);
        if case.excluded { continue; }
        let bytes = fs::read(root.join(&case.input)).map_err(err)?;
        for (system, mode, semantic) in [
            ("system-a", ProcessingMode::Balanced, true),
            ("system-b", ProcessingMode::MaxPrecision, true),
            ("system-c", ProcessingMode::Balanced, false),
        ] {
            let started = Instant::now();
            let request = request(&case.id, bytes.clone(), mode);
            let result = if semantic { vectorize(request) } else { vectorize_without_semantics(request) };
            match result {
                Ok(result) => {
                    let output = root.join("outputs").join(system).join(format!("{}.svg", case.id));
                    fs::write(&output, &result.svg).map_err(err)?;
                    let mut row = score(case, system, &result.svg, started.elapsed().as_secs_f64() * 1000.0, &root)?;
                    row.tracing_ms = Some(result.tracing_time_ms as f64);
                    row.engine_reported_ms = Some(result.processing_time_ms as f64);
                    row.semantic_ms = result.semantic.as_ref().map(|x| x.analysis_time_ms + x.candidate_validation_time_ms);
                    row.simplification_ms = result.simplification.as_ref().map(|x| x.topology_analysis_time_ms + x.fitting_time_ms + x.geometric_checks_time_ms + x.raster_validation_time_ms);
                    row.appearance_ms = result.appearance.as_ref().map(|x| x.alpha_analysis_time_ms + x.stroke_geometry_analysis_time_ms + x.centerline_fitting_time_ms + x.raster_validation_time_ms);
                    row.structural_ms = result.structure.as_ref().map(|x| x.discovery_time_ms + x.geometry_matching_time_ms + x.joint_fitting_time_ms + x.raster_validation_time_ms);
                    row.low_resolution_ms = result.low_resolution.as_ref().map(|x| x.classification_time_ms + x.source_grid_time_ms + x.edge_extraction_time_ms + x.primitive_fitting_time_ms + x.mask_tracing_time_ms + x.validation_time_ms);
                    row.adaptive_refinement_ms = result.adaptive_refinement.as_ref().map(|x| x.total_time_ms);
                    rows.push(row);
                }
                Err(error) => rows.push(failed(case, system, error)),
            }
        }
        let external = root.join("external/vectorizer-ai").join(format!("{}.svg", case.id));
        if external.exists() {
            match fs::read_to_string(&external) {
                Ok(svg) => rows.push(score(case, "system-d", &svg, 0.0, &root)?),
                Err(error) => rows.push(failed(case, "system-d", error.to_string())),
            }
        } else {
            rows.push(missing(case, "system-d"));
        }
        if case.dataset == "B" { make_contact_sheet(case, &root)?; }
    }
    fs::write(root.join("results.json"), serde_json::to_vec_pretty(&rows).unwrap()).map_err(err)?;
    fs::write(root.join("results.csv"), results_csv(&rows)).map_err(err)?;
    write_summaries(&manifest, &rows, &root, &manifest_hash)?;
    Ok(())
}

fn prepare_dataset(root: &Path, workspace: &Path) -> Result<Vec<Case>, String> {
    let mut cases = Vec::new();
    let input_dir = root.join("inputs");
    fs::create_dir_all(&input_dir).map_err(err)?;
    for (asset_index, (file, category)) in A_REFS.iter().enumerate() {
        let reference_path = workspace.join("fixtures/references").join(file);
        let svg = fs::read_to_string(&reference_path).map_err(err)?;
        for variant in 0..3 {
            let (suffix, bytes, width, apparent, alpha, bg, degradation, kind) = match variant {
                0 => {
                    let size = [64, 128, 256][asset_index % 3];
                    let rgba = render_svg(&svg, size, size)?.pixels;
                    if asset_index % 4 == 3 {
                        let opaque = flatten_rgba(&rgba, [32, 55, 82]);
                        (format!("clean-opaque-{size}"), png(&opaque, size, size)?, size, size, false, "colored", "native-resvg".to_string(), "png")
                    } else {
                        (format!("clean-transparent-{size}"), png(&rgba, size, size)?, size, size, true, "transparent", "native-resvg".to_string(), "png")
                    }
                }
                1 => {
                    let small_size = [16, 24, 32][asset_index % 3];
                    let filter = [FilterType::Nearest, FilterType::Triangle, FilterType::CatmullRom][asset_index % 3];
                    let method = ["nearest", "bilinear", "bicubic"][asset_index % 3];
                    let small = render_svg(&svg, small_size, small_size)?.pixels;
                    let image = RgbaImage::from_raw(small_size, small_size, small).unwrap();
                    let up = image::imageops::resize(&image, 128, 128, filter);
                    (format!("{method}-{small_size}-to-128"), png(up.as_raw(), 128, 128)?, 128, small_size, true, "transparent", format!("{method}-enlargement"), "png")
                }
                _ => {
                    let size = if asset_index % 2 == 0 { 64 } else { 128 };
                    let quality = if asset_index % 3 == 0 { 45 } else { 72 };
                    let backgrounds = [[255, 255, 255], [0, 0, 0], [224, 238, 210]];
                    let bg_names = ["white", "black", "colored"];
                    let bg_index = asset_index % 3;
                    let rgba = render_svg(&svg, size, size)?.pixels;
                    let flat = flatten(&rgba, backgrounds[bg_index]);
                    (format!("jpeg-{size}-q{quality}-{}", bg_names[bg_index]), jpeg(&flat, size, size, quality)?, size, size, false, bg_names[bg_index], format!("jpeg-quality-{quality}"), "jpeg")
                }
            };
            let id = format!("A-{:03}-{suffix}", asset_index + 1);
            let ext = if kind == "jpeg" { "jpg" } else { "png" };
            let rel = format!("inputs/{id}.{ext}");
            fs::write(root.join(&rel), &bytes).map_err(err)?;
            cases.push(Case { id, dataset: "A".into(), category: (*category).into(), source_type: kind.into(), license_source_note: "Project-owned reference fixture".into(), width, height: width, apparent_resolution: apparent, alpha_present: alpha, background_type: bg.into(), degradation: degradation.into(), reference_svg_available: true, expected_scope: "target".into(), notes: (*file).into(), input: rel, reference_svg: Some(reference_path.to_string_lossy().into()), sha256: sha256(&bytes), excluded: false, exclusion_reason: None });
        }
    }
    let mut b_files = fs::read_dir(root.join("sources/b")).map_err(err)?.filter_map(Result::ok).map(|x| x.path()).filter(|p| p.extension().is_some_and(|e| e == "png")).collect::<Vec<_>>();
    b_files.sort();
    for (i, path) in b_files.iter().enumerate() {
        let bytes = fs::read(path).map_err(err)?;
        let image = image::load_from_memory(&bytes).map_err(err)?;
        let (w, h) = (image.width(), image.height());
        let source = path.file_name().unwrap().to_string_lossy();
        let (collection, license, category) = if source.starts_with("open-iconic") { ("Open Iconic", "MIT", "monochrome-icon") } else if source.starts_with("twemoji") { ("Twemoji", "CC-BY-4.0", "flat-illustration") } else { ("OpenMoji", "CC-BY-SA-4.0", "detailed-flat-illustration") };
        let id = format!("B-{:03}", i + 1);
        let rel = format!("inputs/{id}.png");
        fs::write(root.join(&rel), &bytes).map_err(err)?;
        cases.push(Case { id, dataset: "B".into(), category: category.into(), source_type: "png".into(), license_source_note: format!("{collection}; {license}; {source}"), width: w, height: h, apparent_resolution: w.max(h), alpha_present: image.color().has_alpha(), background_type: "transparent".into(), degradation: "production-raster-export".into(), reference_svg_available: false, expected_scope: if source.starts_with("open-iconic") { "target".into() } else { "mixed".into() }, notes: collection.into(), input: rel, reference_svg: None, sha256: sha256(&bytes), excluded: false, exclusion_reason: None });
    }
    for i in 0..25 {
        let category = ["gradient", "shadow-blur", "variable-width", "texture", "photo-like"][i % 5];
        let svg = boundary_svg(category, i);
        let rgba = render_svg(&svg, 128, 128)?.pixels;
        let bytes = if i % 4 == 3 { jpeg(&flatten(&rgba, [240, 240, 240]), 128, 128, 45)? } else { png(&rgba, 128, 128)? };
        let ext = if i % 4 == 3 { "jpg" } else { "png" };
        let id = format!("C-{:03}", i + 1);
        let rel = format!("inputs/{id}.{ext}");
        fs::write(root.join(&rel), &bytes).map_err(err)?;
        cases.push(Case { id, dataset: "C".into(), category: category.into(), source_type: ext.into(), license_source_note: "Project-generated boundary fixture".into(), width: 128, height: 128, apparent_resolution: 128, alpha_present: ext == "png", background_type: if ext == "png" { "transparent" } else { "opaque" }.into(), degradation: if ext == "jpg" { "jpeg-quality-45" } else { "native-resvg" }.into(), reference_svg_available: true, expected_scope: "out-of-scope".into(), notes: category.into(), input: rel, reference_svg: None, sha256: sha256(&bytes), excluded: false, exclusion_reason: None });
    }
    Ok(cases)
}

fn request(id: &str, bytes: Vec<u8>, mode: ProcessingMode) -> VectorizationRequest {
    VectorizationRequest { filename: id.into(), bytes, options: VectorizationOptions { mode, preset: Preset::Auto, color_precision: 8, filter_speckle: 1, path_precision: 3, corner_threshold: 60, length_threshold: 2.0, splice_threshold: 45, hierarchical: true, background: Default::default(), structure: Default::default() } }
}

fn score(case: &Case, system: &str, svg: &str, processing_ms: f64, root: &Path) -> Result<ResultRow, String> {
    if svg.contains("<image") || svg.contains("data:image") { return Ok(failed(case, system, "embedded raster image".into())); }
    let input = image::open(root.join(&case.input)).map_err(err)?.to_rgba8();
    let render_started = Instant::now();
    let rendered = match render_svg(svg, case.width, case.height) { Ok(x) => x, Err(e) => return Ok(failed(case, system, e)) };
    let evaluation_render_ms = render_started.elapsed().as_secs_f64() * 1000.0;
    let mut difference = RgbaImage::new(case.width, case.height);
    for (index, pixel) in difference.pixels_mut().enumerate() {
        let offset = index * 4;
        *pixel = Rgba([
            input.as_raw()[offset].abs_diff(rendered.pixels[offset]),
            input.as_raw()[offset + 1].abs_diff(rendered.pixels[offset + 1]),
            input.as_raw()[offset + 2].abs_diff(rendered.pixels[offset + 2]),
            255,
        ]);
    }
    difference.save(root.join("difference-maps").join(format!("{}-{}.png", case.id, system))).map_err(err)?;
    let metrics = compare_rgba(input.as_raw(), &rendered.pixels, case.width, case.height, FidelityWeights::default())?;
    let scene = VectorDocument::from_svg(svg).ok();
    let stats = scene.as_ref().map(VectorDocument::statistics);
    let (r1, r4, r16) = if case.dataset == "A" {
        let reference = fs::read_to_string(case.reference_svg.as_ref().unwrap()).map_err(err)?;
        (Some(reference_fidelity(&reference, svg, case.width)?), Some(reference_fidelity(&reference, svg, case.width.saturating_mul(4).min(1024))?), Some(reference_fidelity(&reference, svg, case.width.saturating_mul(16).min(2048))?))
    } else { (None, None, None) };
    let inventory = inventory(svg);
    let primitives = ["circle", "ellipse", "rect", "line", "polygon", "polyline"].iter().map(|k| inventory.get(*k).copied().unwrap_or(0)).sum();
    Ok(ResultRow { case_id: case.id.clone(), dataset: case.dataset.clone(), category: case.category.clone(), system: system.into(), available: true, valid: true, error: None, raster_fidelity: Some(metrics.raster_fidelity), perceptual_error: Some(metrics.perceptual_color_error), alpha_error: Some(metrics.alpha_error), edge_error: Some(metrics.edge_error), reference_1x_fidelity: r1, reference_4x_fidelity: r4, reference_16x_fidelity: r16, shape_count: stats.as_ref().map(|s| s.shape_count), node_count: stats.as_ref().map(|s| s.node_count), path_commands: stats.as_ref().map(|s| s.path_command_count), primitive_count: Some(primitives), svg_bytes: Some(svg.len()), processing_ms: Some(processing_ms), topology_signature: scene.map(|d| topology_label(&d)), feature_inventory: inventory, tracing_ms: None, semantic_ms: None, simplification_ms: None, appearance_ms: None, structural_ms: None, low_resolution_ms: None, adaptive_refinement_ms: None, engine_reported_ms: None, evaluation_render_ms: Some(evaluation_render_ms) })
}

fn reference_fidelity(reference: &str, candidate: &str, size: u32) -> Result<f64, String> {
    let a = render_svg(reference, size, size)?.pixels;
    let b = render_svg(candidate, size, size)?.pixels;
    Ok(compare_rgba(&a, &b, size, size, FidelityWeights::default())?.raster_fidelity)
}

fn topology_label(document: &VectorDocument) -> String {
    format!("shapes:{};paths:{};nodes:{}", document.statistics().shape_count, document.statistics().primitive_types.get("Path").copied().unwrap_or(0), document.statistics().node_count)
}

fn inventory(svg: &str) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    for key in ["path", "circle", "ellipse", "rect", "polygon", "polyline", "line", "stroke", "opacity", "transform", "g", "use", "linearGradient", "radialGradient", "mask", "clipPath", "filter"] {
        let needle = if ["stroke", "opacity", "transform"].contains(&key) { format!("{key}=") } else { format!("<{key}") };
        out.insert(key.into(), svg.matches(&needle).count());
    }
    out
}

fn make_contact_sheet(case: &Case, root: &Path) -> Result<(), String> {
    let source = image::open(root.join(&case.input)).map_err(err)?.to_rgba8();
    let mut panels = Vec::new();
    for system in ["system-a", "system-b", "system-c"] {
        let output = root.join("outputs").join(system).join(format!("{}.svg", case.id));
        let pixels = fs::read_to_string(output)
            .ok()
            .and_then(|svg| render_svg(&svg, 256, 256).ok())
            .map(|rendered| rendered.pixels)
            .unwrap_or_else(|| {
                let mut placeholder = RgbaImage::from_pixel(256, 256, Rgba([248, 238, 238, 255]));
                for n in 32..224 {
                    placeholder.put_pixel(n, n, Rgba([180, 32, 32, 255]));
                    placeholder.put_pixel(255 - n, n, Rgba([180, 32, 32, 255]));
                }
                placeholder.into_raw()
            });
        panels.push((system, pixels));
    }
    let mut order = [0usize, 1, 2];
    let seed = Sha256::digest(case.id.as_bytes());
    if seed[0] % 2 == 1 { order.swap(0, 1); }
    if seed[1] % 2 == 1 { order.swap(1, 2); }
    let mut sheet = RgbaImage::from_pixel(1024, 512, Rgba([245, 245, 245, 255]));
    let src = image::imageops::resize(&source, 256, 256, FilterType::Nearest);
    image::imageops::overlay(&mut sheet, &src, 0, 256);
    let native_source = image::imageops::resize(&source, source.width().min(128), source.height().min(128), FilterType::Nearest);
    image::imageops::overlay(&mut sheet, &native_source, ((256 - native_source.width()) / 2) as i64, ((256 - native_source.height()) / 2) as i64);
    let mut labels = vec!["source".to_string()];
    for (panel, &index) in order.iter().enumerate() {
        let image = RgbaImage::from_raw(256, 256, panels[index].1.clone()).unwrap();
        image::imageops::overlay(&mut sheet, &image, ((panel + 1) * 256) as i64, 256);
        let native_width = case.width.min(128);
        let native_height = case.height.min(128);
        let native = image::imageops::resize(&image, native_width, native_height, FilterType::Lanczos3);
        image::imageops::overlay(&mut sheet, &native, ((panel + 1) * 256 + ((256 - native_width) / 2) as usize) as i64, ((256 - native_height) / 2) as i64);
        labels.push(panels[index].0.to_string());
    }
    sheet.save(root.join("contact-sheets").join(format!("{}.png", case.id))).map_err(err)?;
    fs::write(root.join("contact-sheets").join(format!("{}.order.json", case.id)), serde_json::to_vec(&labels).unwrap()).map_err(err)?;
    Ok(())
}

fn write_summaries(manifest: &[Case], rows: &[ResultRow], root: &Path, manifest_hash: &str) -> Result<(), String> {
    let mut category = String::from("dataset,category,system,n,mean_fidelity,median_fidelity,mean_nodes,median_ms\n");
    let mut groups = BTreeMap::<(String, String, String), Vec<&ResultRow>>::new();
    for row in rows.iter().filter(|r| r.valid) { groups.entry((row.dataset.clone(), row.category.clone(), row.system.clone())).or_default().push(row); }
    for ((dataset, cat, system), group) in groups {
        category.push_str(&format!("{dataset},{cat},{system},{},{:.6},{:.6},{:.3},{:.3}\n", group.len(), mean(group.iter().filter_map(|r| r.raster_fidelity)), median(group.iter().filter_map(|r| r.raster_fidelity)), mean(group.iter().filter_map(|r| r.node_count.map(|x| x as f64))), median(group.iter().filter_map(|r| r.processing_ms))));
    }
    fs::write(root.join("category-summary.csv"), category).map_err(err)?;
    let missing_external = rows.iter().filter(|r| r.system == "system-d" && !r.available).count();
    let failures = rows.iter().filter(|r| r.available && !r.valid).cloned().collect::<Vec<_>>();
    fs::write(root.join("failures.json"), serde_json::to_vec_pretty(&failures).unwrap()).map_err(err)?;
    let mut ratings = String::from("case_id,panel_a_visual_1_5,panel_a_curves_1_5,panel_a_geometry_1_5,panel_a_artifacts,panel_b_visual_1_5,panel_b_curves_1_5,panel_b_geometry_1_5,panel_b_artifacts,panel_c_visual_1_5,panel_c_curves_1_5,panel_c_geometry_1_5,panel_c_artifacts,preferred,usability,notes\n");
    for case in manifest.iter().filter(|c| c.dataset == "B") { ratings.push_str(&format!("{},,,,,,,,,,,,,,,\n", case.id)); }
    fs::write(root.join("ratings-template.csv"), ratings).map_err(err)?;
    let report = format!("# Automated evaluation status\n\nManifest SHA-256: `{manifest_hash}`\n\nCases: {} (A {}, B {}, C {}).\n\nVectorizer.AI outputs present: {}. Missing: {missing_external}. Competitive and human-preference verdicts remain pending until legitimate outputs and actual ratings are supplied.\n\nHuman evaluation: **pending**. Blind contact sheets and `ratings-template.csv` are ready.\n", manifest.len(), manifest.iter().filter(|x| x.dataset == "A").count(), manifest.iter().filter(|x| x.dataset == "B").count(), manifest.iter().filter(|x| x.dataset == "C").count(), manifest.len() - missing_external);
    fs::write(root.join("AUTOMATED-STATUS.md"), report).map_err(err)?;
    Ok(())
}

fn boundary_svg(category: &str, i: usize) -> String {
    let hue = 30 + (i * 37) % 220;
    match category {
        "gradient" => format!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128"><defs><linearGradient id="g"><stop stop-color="hsl({hue},80%,45%)"/><stop offset="1" stop-color="#fff"/></linearGradient></defs><circle cx="64" cy="64" r="48" fill="url(#g)"/></svg>"##),
        "shadow-blur" => format!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128"><defs><filter id="f"><feGaussianBlur stdDeviation="5"/></filter></defs><circle cx="68" cy="70" r="38" fill="#000" opacity=".35" filter="url(#f)"/><circle cx="60" cy="58" r="38" fill="hsl({hue},70%,50%)"/></svg>"##),
        "variable-width" => format!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128"><path d="M18 100 C35 15 90 20 110 95 C82 72 49 72 18 100 Z" fill="hsl({hue},70%,40%)"/></svg>"##),
        "texture" => format!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128"><defs><pattern id="p" width="9" height="9" patternUnits="userSpaceOnUse"><rect width="9" height="9" fill="hsl({hue},60%,55%)"/><circle cx="2" cy="2" r="1.5" fill="#fff"/></pattern></defs><rect x="12" y="12" width="104" height="104" rx="18" fill="url(#p)"/></svg>"##),
        _ => format!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128"><defs><radialGradient id="g"><stop stop-color="#fff"/><stop offset=".45" stop-color="hsl({hue},70%,55%)"/><stop offset="1" stop-color="#152238"/></radialGradient></defs><rect width="128" height="128" fill="url(#g)"/><path d="M15 96 C30 40 90 20 116 83 C88 118 43 119 15 96" fill="#fff" opacity=".42"/></svg>"##),
    }
}

fn png(bytes: &[u8], w: u32, h: u32) -> Result<Vec<u8>, String> { let mut out = Vec::new(); PngEncoder::new(&mut out).write_image(bytes, w, h, ExtendedColorType::Rgba8).map_err(err)?; Ok(out) }
fn jpeg(rgb: &[u8], w: u32, h: u32, quality: u8) -> Result<Vec<u8>, String> { let mut out = Vec::new(); JpegEncoder::new_with_quality(&mut out, quality).encode(rgb, w, h, ExtendedColorType::Rgb8).map_err(err)?; Ok(out) }
fn flatten(rgba: &[u8], bg: [u8; 3]) -> Vec<u8> { rgba.chunks_exact(4).flat_map(|p| { let a = p[3] as f64 / 255.0; (0..3).map(move |c| (p[c] as f64 * a + bg[c] as f64 * (1.0-a)).round() as u8) }).collect() }
fn flatten_rgba(rgba: &[u8], bg: [u8; 3]) -> Vec<u8> { rgba.chunks_exact(4).flat_map(|p| { let a = p[3] as f64 / 255.0; [0, 1, 2].into_iter().map(move |c| (p[c] as f64 * a + bg[c] as f64 * (1.0-a)).round() as u8).chain(std::iter::once(255)) }).collect() }
fn sha256(bytes: &[u8]) -> String { Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect() }
fn err<E: std::fmt::Display>(e: E) -> String { e.to_string() }
fn failed(case: &Case, system: &str, error: String) -> ResultRow { ResultRow { case_id: case.id.clone(), dataset: case.dataset.clone(), category: case.category.clone(), system: system.into(), available: true, valid: false, error: Some(error), raster_fidelity: None, perceptual_error: None, alpha_error: None, edge_error: None, reference_1x_fidelity: None, reference_4x_fidelity: None, reference_16x_fidelity: None, shape_count: None, node_count: None, path_commands: None, primitive_count: None, svg_bytes: None, processing_ms: None, topology_signature: None, feature_inventory: BTreeMap::new(), tracing_ms: None, semantic_ms: None, simplification_ms: None, appearance_ms: None, structural_ms: None, low_resolution_ms: None, adaptive_refinement_ms: None, engine_reported_ms: None, evaluation_render_ms: None } }
fn missing(case: &Case, system: &str) -> ResultRow { let mut r = failed(case, system, "missing external output".into()); r.available = false; r }
fn mean(values: impl Iterator<Item=f64>) -> f64 { let v=values.collect::<Vec<_>>(); if v.is_empty(){0.0}else{v.iter().sum::<f64>()/v.len() as f64} }
fn median(values: impl Iterator<Item=f64>) -> f64 { let mut v=values.collect::<Vec<_>>(); v.sort_by(f64::total_cmp); v.get(v.len()/2).copied().unwrap_or(0.0) }
fn manifest_csv(cases: &[Case]) -> String { let mut s=String::from("id,dataset,category,source_type,width,height,apparent_resolution,alpha_present,background_type,degradation,reference_svg_available,expected_scope,sha256\n"); for c in cases{s.push_str(&format!("{},{},{},{},{},{},{},{},{},{},{},{},{}\n",c.id,c.dataset,c.category,c.source_type,c.width,c.height,c.apparent_resolution,c.alpha_present,c.background_type,c.degradation,c.reference_svg_available,c.expected_scope,c.sha256));}s }
fn results_csv(rows: &[ResultRow]) -> String { let mut s=String::from("case_id,dataset,category,system,available,valid,raster_fidelity,perceptual_error,alpha_error,edge_error,reference_1x_fidelity,reference_4x_fidelity,reference_16x_fidelity,shape_count,node_count,path_commands,primitive_count,svg_bytes,processing_ms,tracing_ms,semantic_ms,simplification_ms,appearance_ms,structural_ms,low_resolution_ms,adaptive_refinement_ms,engine_reported_ms,evaluation_render_ms,error\n"); for r in rows{s.push_str(&format!("{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}\n",r.case_id,r.dataset,r.category,r.system,r.available,r.valid,opt(r.raster_fidelity),opt(r.perceptual_error),opt(r.alpha_error),opt(r.edge_error),opt(r.reference_1x_fidelity),opt(r.reference_4x_fidelity),opt(r.reference_16x_fidelity),r.shape_count.map_or(String::new(),|x|x.to_string()),r.node_count.map_or(String::new(),|x|x.to_string()),r.path_commands.map_or(String::new(),|x|x.to_string()),r.primitive_count.map_or(String::new(),|x|x.to_string()),r.svg_bytes.map_or(String::new(),|x|x.to_string()),opt(r.processing_ms),opt(r.tracing_ms),opt(r.semantic_ms),opt(r.simplification_ms),opt(r.appearance_ms),opt(r.structural_ms),opt(r.low_resolution_ms),opt(r.adaptive_refinement_ms),opt(r.engine_reported_ms),opt(r.evaluation_render_ms),r.error.as_deref().unwrap_or("").replace(',', ";")));}s }
fn opt(v: Option<f64>) -> String { v.map_or(String::new(), |x| format!("{x:.8}")) }
