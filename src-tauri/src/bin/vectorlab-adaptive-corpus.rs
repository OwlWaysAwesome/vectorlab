use image::{codecs::png::PngEncoder, ExtendedColorType, ImageEncoder};
use std::{collections::BTreeMap, fs, path::PathBuf};
use vectorlab_lib::{
    validation::render_svg,
    vectorization::{
        vectorize, Preset, ProcessingMode, VectorizationOptions, VectorizationRequest,
    },
};
const LOW: &[&str] = &[
    "circle-128.svg",
    "rectangle-128.svg",
    "semantic-ellipse.svg",
    "semantic-rounded-rectangle.svg",
    "lowres-flagship.svg",
    "lowres-freeform-leaf.svg",
    "lowres-freeform-flagship.svg",
    "curve-teardrop.svg",
    "curve-smooth-s.svg",
    "curve-smooth-closed-blob.svg",
    "curve-heart-cusp.svg",
    "curve-crescent-narrow-tips.svg",
    "curve-organic-blob.svg",
    "curve-compound-ring.svg",
    "curve-thin-cutout-logo.svg",
    "curve-nested-hole-island.svg",
    "structure-flagship.svg",
    "multi-shape-icon-128.svg",
    "lowres-negative-jagged.svg",
    "lowres-negative-pixel.svg",
];
const BROAD: &[&str] = &[
    "circle-128.svg",
    "semantic-rotated-rectangle.svg",
    "semantic-irregular-quadrilateral.svg",
    "curve-small-loop.svg",
    "curve-smooth-s.svg",
    "stroke-line-round.svg",
    "stroke-rect.svg",
    "stroke-circle.svg",
    "alpha-translucent-icon.svg",
    "alpha-overlap-circles.svg",
    "composite-rectangles-30-70.svg",
    "composite-colored-background.svg",
    "pretrace-circle-rect.svg",
    "pretrace-ellipses.svg",
    "known-bg-circles-white.svg",
    "known-bg-blue-rect-beige.svg",
    "structure-flagship.svg",
    "lowres-flagship.svg",
    "multi-shape-icon-128.svg",
    "two-color-128.svg",
];
#[derive(Default)]
struct Stats {
    examined: usize,
    refined: usize,
    improved: usize,
    unchanged: usize,
    regressed: usize,
    candidates: usize,
    lowres: usize,
    bezier: usize,
    bypasses: usize,
    operations: usize,
    false_modifications: usize,
    adapters: BTreeMap<String, (usize, usize, f64, f64)>,
    gains: Vec<f64>,
    times: Vec<f64>,
}
fn main() -> Result<(), String> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("fixtures/references");
    let mut s = Stats::default();
    for file in LOW {
        let svg = fs::read_to_string(dir.join(file)).map_err(|e| e.to_string())?;
        for variant in 0..3 {
            let pixels = if variant == 0 {
                render_svg(&svg, 32, 32)?.pixels
            } else {
                upscale(&render_svg(&svg, 16, 16)?.pixels, 16, variant == 2)
            };
            run(file, pixels, 32, &mut s)?
        }
    }
    for file in BROAD {
        let svg = fs::read_to_string(dir.join(file)).map_err(|e| e.to_string())?;
        run(file, render_svg(&svg, 96, 96)?.pixels, 96, &mut s)?
    }
    s.times.sort_by(f64::total_cmp);
    let median = s.times.get(s.times.len() / 2).copied().unwrap_or(0.0);
    let p95 = s
        .times
        .get((s.times.len() * 95 / 100).min(s.times.len().saturating_sub(1)))
        .copied()
        .unwrap_or(0.0);
    s.gains.sort_by(f64::total_cmp);
    let median_gain = s.gains.get(s.gains.len() / 2).copied().unwrap_or(0.0);
    let avg = if s.gains.is_empty() {
        0.0
    } else {
        s.gains.iter().sum::<f64>() / s.gains.len() as f64
    };
    println!("VectorLab M15 corpus: cases=80 bypasses={} examined={} operations={} refined={} improved={} unchanged={} accepted_regressions={} false_modifications={} average_improved_gain={:+.4}pp median_improved_gain={:+.4}pp median_overhead={:.3}ms p95_overhead={:.3}ms candidates={} lowres_retries={} bezier_retries={}",s.bypasses,s.examined,s.operations,s.refined,s.improved,s.unchanged,s.regressed,s.false_modifications,avg,median_gain,median,p95,s.candidates,s.lowres,s.bezier);
    for (adapter, (attempts, accepts, cost, gain)) in s.adapters {
        let gain_per_100ms = if cost > 0.0 { gain * 100.0 / cost } else { 0.0 };
        println!("  adapter={adapter} attempts={attempts} accepts={accepts} cost={cost:.3}ms gain={gain:+.4}pp gain_per_100ms={gain_per_100ms:.4}");
    }
    Ok(())
}
fn run(name: &str, pixels: Vec<u8>, size: u32, s: &mut Stats) -> Result<(), String> {
    let mut png = Vec::new();
    PngEncoder::new(&mut png)
        .write_image(&pixels, size, size, ExtendedColorType::Rgba8)
        .map_err(|e| e.to_string())?;
    let result = vectorize(VectorizationRequest {
        filename: name.into(),
        bytes: png,
        options: VectorizationOptions {
            mode: ProcessingMode::MaxPrecision,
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
    })?;
    let a = result.adaptive_refinement.unwrap();
    s.examined += usize::from(a.regions_examined > 0);
    s.bypasses += usize::from(a.regions_examined == 0);
    s.refined += usize::from(a.accepted_changes > 0);
    s.candidates += a.candidates_rendered;
    s.lowres += a.additional_lowres_invocations;
    s.bezier += a.additional_bezier_invocations;
    s.operations += a.operations_tried;
    s.false_modifications += usize::from(name.contains("negative") && a.accepted_changes > 0);
    for usage in &a.adapter_usage {
        let entry = s.adapters.entry(usage.adapter.clone()).or_default();
        entry.0 += usage.attempts;
        entry.1 += usage.accepts;
        entry.2 += usage.cost_ms;
        entry.3 += usage.fidelity_gain;
    }
    s.times.push(a.total_time_ms);
    let gain = a.final_fidelity - a.initial_fidelity;
    if gain > 1e-9 {
        s.improved += 1;
        s.gains.push(gain)
    } else {
        s.unchanged += 1
    }
    if gain < -1e-9 {
        s.regressed += 1
    }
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
