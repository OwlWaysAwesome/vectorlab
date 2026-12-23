use std::{fmt::Write as _, fs, path::Path};

use image::{ImageBuffer, Rgba};
use vectorlab_lib::{
    svg::export::{export_vector_bytes, ExportFormat},
    vectorization::{
        vectorize, vectorize_without_semantics, BackgroundSelection, Preset, ProcessingMode,
        StructureSelection, VectorizationOptions, VectorizationRequest,
    },
};

fn balanced_options() -> VectorizationOptions {
    VectorizationOptions {
        mode: ProcessingMode::Balanced,
        preset: Preset::Auto,
        color_precision: 7,
        filter_speckle: 4,
        path_precision: 2,
        corner_threshold: 60,
        length_threshold: 4.0,
        splice_threshold: 45,
        hierarchical: true,
        background: BackgroundSelection::default(),
        structure: StructureSelection::default(),
    }
}

fn generate_gradient_sample(path: &Path) {
    let mut img = ImageBuffer::from_pixel(96, 96, Rgba([255_u8, 255, 255, 0]));
    for y in 12..84 {
        for x in 12..84 {
            let t = (x - 12) as f64 / 71.0;
            let r = (36.0 + t * 194.0).round() as u8;
            let g = (99.0 + t * 72.0).round() as u8;
            let b = (235.0 - t * 140.0).round() as u8;
            img.put_pixel(x, y, Rgba([r, g, b, 255]));
        }
    }
    img.save(path).expect("failed to write gradient sample");
}

fn main() {
    let out_dir = Path::new("docs/showcase");
    fs::create_dir_all(out_dir).expect("create docs/showcase");

    let gradient_png = out_dir.join("gradient-card.png");
    generate_gradient_sample(&gradient_png);

    let cases: Vec<(&str, &Path)> = vec![
        ("circle-mark", Path::new("samples/circle-mark.png")),
        ("lowres-diamond", Path::new("samples/lowres-diamond.png")),
        (
            "transparent-glyph",
            Path::new("samples/transparent-glyph.png"),
        ),
        ("gradient-card", gradient_png.as_path()),
    ];

    let mut md = String::new();
    let _ = writeln!(md, "# VectorLab — Visual & Metric Showcase\n");
    let _ = writeln!(
        md,
        "Reproducible side-by-side comparison generated directly by `cargo run --release --manifest-path src-tauri/Cargo.toml --bin vectorlab-showcase`.\n"
    );
    let _ = writeln!(
        md,
        "| Asset | Resolution | Raw VTracer Fidelity | VectorLab Fidelity | Raw Nodes → VectorLab Nodes | SVG Bytes (Raw → VectorLab) | PDF / EPS / DXF |"
    );
    let _ = writeln!(md, "|---|---:|---:|---:|---:|---:|---:|");

    for (name, input_path) in cases {
        let bytes = fs::read(input_path).expect("read showcase input");
        let filename = input_path
            .file_name()
            .and_then(|v| v.to_str())
            .unwrap_or("sample.png")
            .to_string();

        let raw = vectorize_without_semantics(VectorizationRequest {
            filename: filename.clone(),
            bytes: bytes.clone(),
            options: balanced_options(),
        })
        .expect("raw vtracer baseline");

        let vl = vectorize(VectorizationRequest {
            filename,
            bytes,
            options: balanced_options(),
        })
        .expect("vectorlab balanced");

        let pdf = export_vector_bytes(&vl.svg, ExportFormat::Pdf).expect("pdf export");
        let eps = export_vector_bytes(&vl.svg, ExportFormat::Eps).expect("eps export");
        let dxf = export_vector_bytes(&vl.svg, ExportFormat::Dxf).expect("dxf export");

        fs::write(out_dir.join(format!("{name}-vtracer.svg")), &raw.svg).expect("write raw svg");
        fs::write(out_dir.join(format!("{name}-vectorlab.svg")), &vl.svg).expect("write vl svg");

        let _ = writeln!(
            md,
            "| `{name}` | {}×{} | {:.2}% | **{:.2}%** | {} → **{}** | {} B → **{} B** | {} B / {} B / {} B |",
            vl.width,
            vl.height,
            raw.validation.raster_fidelity,
            vl.validation.raster_fidelity,
            raw.node_count,
            vl.node_count,
            raw.svg_bytes,
            vl.svg_bytes,
            pdf.len(),
            eps.len(),
            dxf.len()
        );
    }

    let _ = writeln!(md, "\n## Generated Artifacts\n");
    let _ = writeln!(
        md,
        "Each showcase case writes both `docs/showcase/<name>-vtracer.svg` (baseline) and `docs/showcase/<name>-vectorlab.svg` (VectorLab Balanced) for direct inspection in Figma, Illustrator, or any browser."
    );

    fs::write("docs/SHOWCASE.md", md).expect("write docs/SHOWCASE.md");
    println!("Generated docs/SHOWCASE.md and docs/showcase/*");
}
