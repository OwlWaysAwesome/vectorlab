use crate::{
    semantic::shape_bounds,
    svg::scene::{
        GradientStop, LinearGradientPaint, Paint, RadialGradientPaint, SvgSerializationOptions,
        VectorDocument, VectorShape,
    },
    validation::{compare_rgba, render_svg, FidelityWeights},
    vectorization::ProcessingMode,
};

const MIN_GRADIENT_PIXELS: usize = 64;
const MIN_CHANNEL_RANGE: f64 = 18.0;
const MIN_RGB_STD: f64 = 6.0;
const MIN_EXPLAINED_R2: f64 = 0.65;
const MIN_FIDELITY_GAIN: f64 = 0.15;

#[derive(Clone, Debug, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GradientRecoverySummary {
    pub shapes_evaluated: usize,
    pub gradients_reconstructed: usize,
    pub linear_gradients: usize,
    pub radial_gradients: usize,
}

fn rgb_to_hex(rgb: [f64; 3]) -> String {
    format!(
        "#{:02x}{:02x}{:02x}",
        rgb[0].clamp(0.0, 255.0).round() as u8,
        rgb[1].clamp(0.0, 255.0).round() as u8,
        rgb[2].clamp(0.0, 255.0).round() as u8,
    )
}

fn render_shape_mask(
    shape: &VectorShape,
    document: &VectorDocument,
    width: u32,
    height: u32,
) -> Option<Vec<u8>> {
    let mut isolated = shape.clone();
    isolated.z_index = 0;
    isolated.opacity = 1.0;
    isolated.fill.opacity = 1.0;
    isolated.fill.paint = Paint::Color("#ffffff".into());
    isolated.stroke = None;
    let doc = VectorDocument {
        width: document.width,
        height: document.height,
        view_box: document.view_box,
        shapes: vec![isolated],
    };
    let svg = doc.to_svg(SvgSerializationOptions {
        precision: 3,
        pretty: false,
    });
    let rendered = render_svg(&svg, width, height).ok()?;
    Some(
        rendered
            .pixels
            .chunks_exact(4)
            .map(|px| if px[3] >= 240 { 1 } else { 0 })
            .collect(),
    )
}

fn solve_3x3(mut a: [[f64; 3]; 3], mut b: [f64; 3]) -> Option<[f64; 3]> {
    for col in 0..3 {
        let mut pivot = col;
        for row in (col + 1)..3 {
            if a[row][col].abs() > a[pivot][col].abs() {
                pivot = row;
            }
        }
        if a[pivot][col].abs() < 1e-10 {
            return None;
        }
        a.swap(col, pivot);
        b.swap(col, pivot);
        let div = a[col][col];
        for j in col..3 {
            a[col][j] /= div;
        }
        b[col] /= div;
        for row in 0..3 {
            if row == col {
                continue;
            }
            let factor = a[row][col];
            for j in col..3 {
                a[row][j] -= factor * a[col][j];
            }
            b[row] -= factor * b[col];
        }
    }
    Some(b)
}

struct SamplePixel {
    x: f64,
    y: f64,
    rgb: [f64; 3],
}

fn fit_linear_gradient(samples: &[SamplePixel]) -> Option<(LinearGradientPaint, f64)> {
    let n = samples.len() as f64;
    if samples.len() < MIN_GRADIENT_PIXELS {
        return None;
    }
    let mean_x = samples.iter().map(|s| s.x).sum::<f64>() / n;
    let mean_y = samples.iter().map(|s| s.y).sum::<f64>() / n;
    let mut ata = [[0.0_f64; 3]; 3];
    let mut atb = [[0.0_f64; 3]; 3];
    for s in samples {
        let dx = s.x - mean_x;
        let dy = s.y - mean_y;
        let row = [dx, dy, 1.0];
        for r in 0..3 {
            for c in 0..3 {
                ata[r][c] += row[r] * row[c];
            }
            for ch in 0..3 {
                atb[ch][r] += row[r] * s.rgb[ch];
            }
        }
    }
    let coeffs = [
        solve_3x3(ata, atb[0])?,
        solve_3x3(ata, atb[1])?,
        solve_3x3(ata, atb[2])?,
    ];

    // Principal direction of the 3x2 color Jacobian J = [gx, gy]
    let jxx: f64 = coeffs.iter().map(|c| c[0] * c[0]).sum();
    let jxy: f64 = coeffs.iter().map(|c| c[0] * c[1]).sum();
    let jyy: f64 = coeffs.iter().map(|c| c[1] * c[1]).sum();
    let angle = 0.5 * (2.0 * jxy).atan2(jxx - jyy);
    let ux = angle.cos();
    let uy = angle.sin();

    let mut t_min = f64::INFINITY;
    let mut t_max = f64::NEG_INFINITY;
    for s in samples {
        let t = (s.x - mean_x) * ux + (s.y - mean_y) * uy;
        t_min = t_min.min(t);
        t_max = t_max.max(t);
    }
    let span = t_max - t_min;
    if span < 2.0 {
        return None;
    }

    let x1 = mean_x + t_min * ux;
    let y1 = mean_y + t_min * uy;
    let x2 = mean_x + t_max * ux;
    let y2 = mean_y + t_max * uy;

    let mut mean_rgb = [0.0; 3];
    for s in samples {
        for ch in 0..3 {
            mean_rgb[ch] += s.rgb[ch] / n;
        }
    }
    let mut sst = 0.0;
    let mut sse = 0.0;
    for s in samples {
        let dx = s.x - mean_x;
        let dy = s.y - mean_y;
        for ch in 0..3 {
            let pred = coeffs[ch][0] * dx + coeffs[ch][1] * dy + coeffs[ch][2];
            let err = s.rgb[ch] - pred;
            let dev = s.rgb[ch] - mean_rgb[ch];
            sse += err * err;
            sst += dev * dev;
        }
    }
    if sst < 1e-6 {
        return None;
    }
    let r2 = 1.0 - (sse / sst);
    if r2 < MIN_EXPLAINED_R2 {
        return None;
    }

    let eval_at = |frac: f64| -> [f64; 3] {
        let t = t_min + frac * span;
        let dx = t * ux;
        let dy = t * uy;
        [
            coeffs[0][0] * dx + coeffs[0][1] * dy + coeffs[0][2],
            coeffs[1][0] * dx + coeffs[1][1] * dy + coeffs[1][2],
            coeffs[2][0] * dx + coeffs[2][1] * dy + coeffs[2][2],
        ]
    };

    let stops = vec![
        GradientStop::new(0.0, rgb_to_hex(eval_at(0.0)), 1.0),
        GradientStop::new(0.5, rgb_to_hex(eval_at(0.5)), 1.0),
        GradientStop::new(1.0, rgb_to_hex(eval_at(1.0)), 1.0),
    ];
    Some((LinearGradientPaint::new(x1, y1, x2, y2, stops), r2))
}

fn fit_radial_gradient(samples: &[SamplePixel]) -> Option<(RadialGradientPaint, f64)> {
    let n = samples.len() as f64;
    if samples.len() < MIN_GRADIENT_PIXELS {
        return None;
    }
    let cx = samples.iter().map(|s| s.x).sum::<f64>() / n;
    let cy = samples.iter().map(|s| s.y).sum::<f64>() / n;
    let max_r = samples
        .iter()
        .map(|s| (s.x - cx).hypot(s.y - cy))
        .fold(0.0_f64, f64::max);
    if max_r < 4.0 {
        return None;
    }

    // Fit RGB as linear function of normalized radius u = r / max_r
    let mut sum_u = 0.0;
    let mut sum_uu = 0.0;
    let mut sum_rgb = [0.0; 3];
    let mut sum_u_rgb = [0.0; 3];
    for s in samples {
        let u = ((s.x - cx).hypot(s.y - cy) / max_r).clamp(0.0, 1.0);
        sum_u += u;
        sum_uu += u * u;
        for ch in 0..3 {
            sum_rgb[ch] += s.rgb[ch];
            sum_u_rgb[ch] += u * s.rgb[ch];
        }
    }
    let denom = n * sum_uu - sum_u * sum_u;
    if denom.abs() < 1e-8 {
        return None;
    }
    let mut slope = [0.0; 3];
    let mut intercept = [0.0; 3];
    for ch in 0..3 {
        slope[ch] = (n * sum_u_rgb[ch] - sum_u * sum_rgb[ch]) / denom;
        intercept[ch] = (sum_rgb[ch] - slope[ch] * sum_u) / n;
    }

    let mean_rgb = [sum_rgb[0] / n, sum_rgb[1] / n, sum_rgb[2] / n];
    let mut sst = 0.0;
    let mut sse = 0.0;
    for s in samples {
        let u = ((s.x - cx).hypot(s.y - cy) / max_r).clamp(0.0, 1.0);
        for ch in 0..3 {
            let pred = intercept[ch] + slope[ch] * u;
            let err = s.rgb[ch] - pred;
            let dev = s.rgb[ch] - mean_rgb[ch];
            sse += err * err;
            sst += dev * dev;
        }
    }
    if sst < 1e-6 {
        return None;
    }
    let r2 = 1.0 - (sse / sst);
    if r2 < MIN_EXPLAINED_R2 {
        return None;
    }

    let eval_u = |u: f64| -> [f64; 3] {
        [
            intercept[0] + slope[0] * u,
            intercept[1] + slope[1] * u,
            intercept[2] + slope[2] * u,
        ]
    };
    let stops = vec![
        GradientStop::new(0.0, rgb_to_hex(eval_u(0.0)), 1.0),
        GradientStop::new(0.5, rgb_to_hex(eval_u(0.5)), 1.0),
        GradientStop::new(1.0, rgb_to_hex(eval_u(1.0)), 1.0),
    ];
    Some((RadialGradientPaint::new(cx, cy, max_r, stops), r2))
}

pub fn reconstruct_gradients(
    document: &mut VectorDocument,
    source_rgba: &[u8],
    width: u32,
    height: u32,
    mode: &ProcessingMode,
) -> Result<GradientRecoverySummary, String> {
    let mut summary = GradientRecoverySummary::default();
    if matches!(mode, ProcessingMode::Fast) || width < 16 || height < 16 {
        return Ok(summary);
    }

    let mut baseline_fidelity: Option<f64> = None;
    let weights = FidelityWeights::default();
    let max_candidates = match mode {
        ProcessingMode::MaxPrecision => 16,
        _ => 8,
    };

    for idx in 0..document.shapes.len() {
        if summary.shapes_evaluated >= max_candidates {
            break;
        }
        if !matches!(document.shapes[idx].fill.paint, Paint::Color(_)) {
            continue;
        }
        let Some(bounds) = shape_bounds(&document.shapes[idx]) else {
            continue;
        };
        if bounds.width < 12.0 || bounds.height < 12.0 {
            continue;
        }
        let Some(mask) = render_shape_mask(&document.shapes[idx], document, width, height) else {
            continue;
        };

        let x0 = (bounds.x.floor() as i32).max(1) as u32;
        let y0 = (bounds.y.floor() as i32).max(1) as u32;
        let x1 = ((bounds.x + bounds.width).ceil() as u32).min(width.saturating_sub(1));
        let y1 = ((bounds.y + bounds.height).ceil() as u32).min(height.saturating_sub(1));

        let mut samples = Vec::new();
        let mut min_c = [255.0_f64; 3];
        let mut max_c = [0.0_f64; 3];
        let w = width as usize;
        for y in y0..y1 {
            for x in x0..x1 {
                let p = y as usize * w + x as usize;
                // Erode by 1px to avoid AA edge fringes
                if mask[p] == 0
                    || mask[p - 1] == 0
                    || mask[p + 1] == 0
                    || mask[p - w] == 0
                    || mask[p + w] == 0
                {
                    continue;
                }
                let off = p * 4;
                if source_rgba[off + 3] < 220 {
                    continue;
                }
                let rgb = [
                    f64::from(source_rgba[off]),
                    f64::from(source_rgba[off + 1]),
                    f64::from(source_rgba[off + 2]),
                ];
                for ch in 0..3 {
                    min_c[ch] = min_c[ch].min(rgb[ch]);
                    max_c[ch] = max_c[ch].max(rgb[ch]);
                }
                samples.push(SamplePixel {
                    x: f64::from(x) + 0.5,
                    y: f64::from(y) + 0.5,
                    rgb,
                });
            }
        }
        if samples.len() < MIN_GRADIENT_PIXELS {
            continue;
        }
        let max_range = (0..3)
            .map(|ch| max_c[ch] - min_c[ch])
            .fold(0.0_f64, f64::max);
        if max_range < MIN_CHANNEL_RANGE {
            continue;
        }
        let n = samples.len() as f64;
        let mean_rgb = [
            samples.iter().map(|s| s.rgb[0]).sum::<f64>() / n,
            samples.iter().map(|s| s.rgb[1]).sum::<f64>() / n,
            samples.iter().map(|s| s.rgb[2]).sum::<f64>() / n,
        ];
        let var = samples
            .iter()
            .map(|s| {
                let dr = s.rgb[0] - mean_rgb[0];
                let dg = s.rgb[1] - mean_rgb[1];
                let db = s.rgb[2] - mean_rgb[2];
                (dr * dr + dg * dg + db * db) / 3.0
            })
            .sum::<f64>()
            / n;
        if var.sqrt() < MIN_RGB_STD {
            continue;
        }

        summary.shapes_evaluated += 1;
        let linear = fit_linear_gradient(&samples);
        let radial = fit_radial_gradient(&samples);
        let best_paint = match (linear, radial) {
            (Some((lin, r2_l)), Some((rad, r2_r))) => {
                if r2_r > r2_l + 0.04 {
                    Some((Paint::RadialGradient(rad), true))
                } else {
                    Some((Paint::LinearGradient(lin), false))
                }
            }
            (Some((lin, _)), None) => Some((Paint::LinearGradient(lin), false)),
            (None, Some((rad, _))) => Some((Paint::RadialGradient(rad), true)),
            (None, None) => None,
        };
        let Some((candidate_paint, is_radial)) = best_paint else {
            continue;
        };

        let base_fid = match baseline_fidelity {
            Some(f) => f,
            None => {
                let base_svg = document.to_svg(SvgSerializationOptions {
                    precision: 3,
                    pretty: false,
                });
                let rendered = render_svg(&base_svg, width, height)?;
                let fid = compare_rgba(source_rgba, &rendered.pixels, width, height, weights)?
                    .raster_fidelity;
                baseline_fidelity = Some(fid);
                fid
            }
        };

        let previous_paint = document.shapes[idx].fill.paint.clone();
        document.shapes[idx].fill.paint = candidate_paint;
        let cand_svg = document.to_svg(SvgSerializationOptions {
            precision: 3,
            pretty: false,
        });
        let cand_rendered = render_svg(&cand_svg, width, height)?;
        let cand_fid = compare_rgba(source_rgba, &cand_rendered.pixels, width, height, weights)?
            .raster_fidelity;

        if cand_fid > base_fid + MIN_FIDELITY_GAIN {
            baseline_fidelity = Some(cand_fid);
            summary.gradients_reconstructed += 1;
            if is_radial {
                summary.radial_gradients += 1;
            } else {
                summary.linear_gradients += 1;
            }
        } else {
            document.shapes[idx].fill.paint = previous_paint;
        }
    }

    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::reconstruct_gradients;
    use crate::{
        svg::scene::{Paint, SvgSerializationOptions, VectorDocument},
        vectorization::ProcessingMode,
    };

    #[test]
    fn recovers_linear_gradient_and_round_trips_svg_defs() {
        let width = 64u32;
        let height = 64u32;
        let mut rgba = vec![255u8; (width * height * 4) as usize];
        for y in 8..56 {
            for x in 8..56 {
                let t = (x - 8) as f64 / 47.0;
                let off = (y * width + x) as usize * 4;
                rgba[off] = (30.0 + t * 200.0).round() as u8;
                rgba[off + 1] = (90.0 + t * 80.0).round() as u8;
                rgba[off + 2] = (230.0 - t * 180.0).round() as u8;
                rgba[off + 3] = 255;
            }
        }

        let mut doc = VectorDocument::from_svg(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 64 64">
                <rect id="bg" x="0" y="0" width="64" height="64" fill="#ffffff"/>
                <rect id="card" x="8" y="8" width="48" height="48" fill="#808080"/>
            </svg>"##,
        )
        .unwrap();

        let summary =
            reconstruct_gradients(&mut doc, &rgba, width, height, &ProcessingMode::Balanced)
                .unwrap();
        assert_eq!(summary.linear_gradients, 1);
        assert!(matches!(doc.shapes[1].fill.paint, Paint::LinearGradient(_)));

        let svg = doc.to_svg(SvgSerializationOptions::default());
        assert!(svg.contains("<linearGradient"));
        assert!(svg.contains("url(#grad-1)"));
        let reparsed = VectorDocument::from_svg(&svg).unwrap();
        assert_eq!(reparsed.shapes[1].fill.paint, doc.shapes[1].fill.paint);
    }

    #[test]
    fn leaves_solid_color_shapes_untouched() {
        let width = 48u32;
        let height = 48u32;
        let mut rgba = vec![255u8; (width * height * 4) as usize];
        for y in 8..40 {
            for x in 8..40 {
                let off = (y * width + x) as usize * 4;
                rgba[off] = 40;
                rgba[off + 1] = 120;
                rgba[off + 2] = 220;
                rgba[off + 3] = 255;
            }
        }
        let mut doc = VectorDocument::from_svg(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48" viewBox="0 0 48 48">
                <rect id="r1" x="8" y="8" width="32" height="32" fill="#2878dc"/>
            </svg>"##,
        )
        .unwrap();
        let summary =
            reconstruct_gradients(&mut doc, &rgba, width, height, &ProcessingMode::Balanced)
                .unwrap();
        assert_eq!(summary.gradients_reconstructed, 0);
        assert!(matches!(doc.shapes[0].fill.paint, Paint::Color(_)));
    }
}
