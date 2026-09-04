use image::{codecs::png::PngEncoder, ExtendedColorType, ImageEncoder};
use std::{fs, path::PathBuf};
use vectorlab_lib::{
    validation::render_svg,
    vectorization::{
        vectorize, vectorize_without_semantics, Preset, ProcessingMode, VectorizationOptions,
        VectorizationRequest,
    },
};

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Primitive,
    Freeform,
    Compound,
    Structural,
    Negative,
}
const CASES: &[(&str, Kind)] = &[
    ("circle-128.svg", Kind::Primitive),
    ("rectangle-128.svg", Kind::Primitive),
    ("semantic-ellipse.svg", Kind::Primitive),
    ("semantic-rounded-rectangle.svg", Kind::Primitive),
    ("lowres-flagship.svg", Kind::Primitive),
    ("lowres-freeform-leaf.svg", Kind::Freeform),
    ("lowres-freeform-flagship.svg", Kind::Freeform),
    ("curve-teardrop.svg", Kind::Freeform),
    ("curve-smooth-s.svg", Kind::Freeform),
    ("curve-smooth-closed-blob.svg", Kind::Freeform),
    ("curve-heart-cusp.svg", Kind::Freeform),
    ("curve-crescent-narrow-tips.svg", Kind::Freeform),
    ("curve-organic-blob.svg", Kind::Freeform),
    ("curve-compound-ring.svg", Kind::Compound),
    ("curve-thin-cutout-logo.svg", Kind::Compound),
    ("curve-nested-hole-island.svg", Kind::Compound),
    ("structure-flagship.svg", Kind::Structural),
    ("multi-shape-icon-128.svg", Kind::Structural),
    ("lowres-negative-jagged.svg", Kind::Negative),
    ("lowres-negative-pixel.svg", Kind::Negative),
];

fn main() -> Result<(), String> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("fixtures/references");
    let mut eligible = 0;
    let mut accepted = 0;
    let mut false_modifications = 0;
    let mut topology_failures = 0;
    let mut accepted_before = 0usize;
    let mut accepted_after = 0usize;
    let mut fidelity_delta = 0.0;
    let mut edge_delta = 0.0;
    let mut boundary = 0.0;
    let mut boundary_n = 0;
    let mut primitive_total = 0;
    let mut primitive_recovered = 0;
    let mut freeform_eligible = 0;
    let mut freeform_accepted = 0;
    for &(file, kind) in CASES {
        if kind == Kind::Primitive {
            primitive_total += 3;
        }
        for variant in 0..3 {
            let svg = fs::read_to_string(dir.join(file)).map_err(|e| e.to_string())?;
            let pixels = if variant == 0 {
                render_svg(&svg, 32, 32)?.pixels
            } else {
                let small = render_svg(&svg, 16, 16)?.pixels;
                upscale(&small, 16, if variant == 1 { false } else { true })
            };
            let png = encode_png(&pixels, 32, 32)?;
            let request = VectorizationRequest {
                filename: format!("{file}-{variant}.png"),
                bytes: png,
                options: VectorizationOptions {
                    mode: ProcessingMode::Balanced,
                    preset: Preset::Logo,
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
            };
            let before = vectorize_without_semantics(request.clone())?;
            let after = vectorize(request)?;
            if let Some(low) = &after.low_resolution {
                if low.eligible {
                    eligible += 1;
                    if matches!(kind, Kind::Freeform | Kind::Compound) {
                        freeform_eligible += 1
                    }
                }
                if low.accepted {
                    accepted += 1;
                    if matches!(kind, Kind::Freeform | Kind::Compound) {
                        freeform_accepted += 1
                    }
                    accepted_before += before.node_count;
                    accepted_after += after.node_count;
                    fidelity_delta +=
                        after.validation.raster_fidelity - before.validation.raster_fidelity;
                    edge_delta += after.validation.edge_error - before.validation.edge_error;
                    if kind == Kind::Negative {
                        false_modifications += 1
                    }
                }
                for f in &low.freeforms {
                    if f.accepted {
                        boundary += f.boundary_rms_px;
                        boundary_n += 1;
                        if !f.topology_unchanged {
                            topology_failures += 1
                        }
                    }
                }
                if kind == Kind::Primitive
                    && low.accepted
                    && after.primitive_types.get("Path").copied().unwrap_or(0)
                        < before.primitive_types.get("Path").copied().unwrap_or(0)
                {
                    primitive_recovered += 1
                }
            }
        }
    }
    let n = accepted.max(1) as f64;
    println!("VectorLab M13 corpus: references={} raster_cases={} eligible={} accepted={} retained={} false_modifications={}/6 topology_failures={}",CASES.len(),CASES.len()*3,eligible,accepted,eligible-accepted,false_modifications,topology_failures);
    println!(
        "Primitive: references={} cases={} semantic_recoveries={} retained_or_unchanged={}",
        5,
        primitive_total,
        primitive_recovered,
        primitive_total - primitive_recovered
    );
    println!(
        "Freeform/compound: references=11 cases=33 eligible={} accepted={} correct_abstentions={}",
        freeform_eligible,
        freeform_accepted,
        freeform_eligible - freeform_accepted
    );
    println!(
        "Negative: correctly_retained={}/6 incorrectly_modified={}/6",
        6 - false_modifications,
        false_modifications
    );
    println!("Accepted: average_nodes={:.2}->{:.2} average_fidelity_delta={:+.4}pp average_edge_delta={:+.6} average_boundary_rms={:.3}px",accepted_before as f64/n,accepted_after as f64/n,fidelity_delta/n,edge_delta/n,boundary/boundary_n.max(1)as f64);
    Ok(())
}
fn upscale(src: &[u8], size: u32, smooth: bool) -> Vec<u8> {
    let out = size * 2;
    let mut v = Vec::with_capacity((out * out * 4) as usize);
    for y in 0..out {
        for x in 0..out {
            if !smooth {
                let i = (((y / 2) * size + x / 2) * 4) as usize;
                v.extend_from_slice(&src[i..i + 4]);
                continue;
            }
            let sx = x as f64 / 2.0;
            let sy = y as f64 / 2.0;
            let x0 = sx.floor() as u32;
            let y0 = sy.floor() as u32;
            let tx = sx - x0 as f64;
            let ty = sy - y0 as f64;
            for c in 0..4 {
                let get = |xx: u32, yy: u32| {
                    src[((yy.min(size - 1) * size + xx.min(size - 1)) * 4 + c) as usize] as f64
                };
                v.push(
                    (get(x0, y0) * (1.0 - tx) * (1.0 - ty)
                        + get(x0 + 1, y0) * tx * (1.0 - ty)
                        + get(x0, y0 + 1) * (1.0 - tx) * ty
                        + get(x0 + 1, y0 + 1) * tx * ty)
                        .round() as u8,
                )
            }
        }
    }
    v
}
fn encode_png(pixels: &[u8], w: u32, h: u32) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    PngEncoder::new(&mut out)
        .write_image(pixels, w, h, ExtendedColorType::Rgba8)
        .map_err(|e| e.to_string())?;
    Ok(out)
}
