#[derive(Clone, Copy, Debug)]
pub struct FidelityWeights {
    /// OKLab color disagreement over visible overlap.
    pub perceptual: f64,
    /// Independent mean alpha disagreement.
    pub alpha: f64,
    /// Sobel boundary disagreement.
    pub edge: f64,
}

impl Default for FidelityWeights {
    fn default() -> Self {
        // Color dominates visual identity, alpha is critical for transparent assets,
        // and edge disagreement keeps sparse logos from being over-rewarded by background pixels.
        Self {
            perceptual: 0.55,
            alpha: 0.25,
            edge: 0.20,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ComparisonMetrics {
    pub mean_absolute_pixel_error: f64,
    pub perceptual_color_error: f64,
    pub alpha_error: f64,
    pub edge_error: f64,
    pub raster_fidelity: f64,
    pub edge_differences: Vec<u8>,
}

pub fn compare_rgba(
    source: &[u8],
    rendered: &[u8],
    width: u32,
    height: u32,
    weights: FidelityWeights,
) -> Result<ComparisonMetrics, String> {
    let expected = width as usize * height as usize * 4;
    if source.len() != expected || rendered.len() != expected {
        return Err("RGBA buffers do not match validation dimensions".into());
    }
    let weight_sum = weights.perceptual + weights.alpha + weights.edge;
    if weight_sum <= 0.0 {
        return Err("Fidelity weights must have a positive sum".into());
    }

    let pixel_count = width as usize * height as usize;
    let mut absolute_sum = 0.0;
    let mut alpha_sum = 0.0;
    let mut perceptual_sum = 0.0;
    let mut perceptual_weight = 0.0;
    for index in 0..pixel_count {
        let offset = index * 4;
        let alpha_a = f64::from(source[offset + 3]) / 255.0;
        let alpha_b = f64::from(rendered[offset + 3]) / 255.0;
        let alpha_difference = (alpha_a - alpha_b).abs();
        alpha_sum += alpha_difference;
        absolute_sum += alpha_difference;
        for channel in 0..3 {
            let a = f64::from(source[offset + channel]) / 255.0 * alpha_a;
            let b = f64::from(rendered[offset + channel]) / 255.0 * alpha_b;
            absolute_sum += (a - b).abs();
        }

        let overlap = alpha_a.min(alpha_b);
        if overlap > 0.0 {
            let lab_a = oklab(source[offset], source[offset + 1], source[offset + 2]);
            let lab_b = oklab(rendered[offset], rendered[offset + 1], rendered[offset + 2]);
            let delta = ((lab_a.0 - lab_b.0).powi(2)
                + (lab_a.1 - lab_b.1).powi(2)
                + (lab_a.2 - lab_b.2).powi(2))
            .sqrt()
            .min(1.0);
            perceptual_sum += delta * overlap;
            perceptual_weight += overlap;
        }
    }

    let mut edge_sum = 0.0f64;
    let mut edge_differences = vec![0u8; pixel_count];
    for y in 0..height as usize {
        for x in 0..width as usize {
            let index = y * width as usize + x;
            let a = sobel(source, width as usize, height as usize, x, y);
            let b = sobel(rendered, width as usize, height as usize, x, y);
            let difference = (a - b).abs().min(1.0);
            edge_differences[index] = (difference * 255.0).round() as u8;
            edge_sum += f64::from(difference);
        }
    }

    let count = pixel_count.max(1) as f64;
    let mean_absolute_pixel_error = absolute_sum / (count * 4.0);
    let alpha_error = alpha_sum / count;
    let perceptual_color_error = if perceptual_weight > 0.0 {
        perceptual_sum / perceptual_weight
    } else {
        0.0
    };
    let edge_error = edge_sum / count;
    let combined = (weights.perceptual * perceptual_color_error
        + weights.alpha * alpha_error
        + weights.edge * edge_error)
        / weight_sum;
    let raster_fidelity = (1.0 - combined.clamp(0.0, 1.0)) * 100.0;
    Ok(ComparisonMetrics {
        mean_absolute_pixel_error,
        perceptual_color_error,
        alpha_error,
        edge_error,
        raster_fidelity,
        edge_differences,
    })
}

fn signal(rgba: &[u8], index: usize) -> f32 {
    let offset = index * 4;
    let alpha = f32::from(rgba[offset + 3]) / 255.0;
    let luminance = (0.2126 * f32::from(rgba[offset])
        + 0.7152 * f32::from(rgba[offset + 1])
        + 0.0722 * f32::from(rgba[offset + 2]))
        / 255.0;
    0.5 * alpha + 0.5 * luminance * alpha
}

fn sobel(rgba: &[u8], width: usize, height: usize, x: usize, y: usize) -> f32 {
    let sample = |dx: isize, dy: isize| {
        let sx = x.saturating_add_signed(dx).min(width - 1);
        let sy = y.saturating_add_signed(dy).min(height - 1);
        signal(rgba, sy * width + sx)
    };
    let gx = -sample(-1, -1) + sample(1, -1) - 2.0 * sample(-1, 0) + 2.0 * sample(1, 0)
        - sample(-1, 1)
        + sample(1, 1);
    let gy = -sample(-1, -1) - 2.0 * sample(0, -1) - sample(1, -1)
        + sample(-1, 1)
        + 2.0 * sample(0, 1)
        + sample(1, 1);
    (gx.mul_add(gx, gy * gy).sqrt() / 4.0).clamp(0.0, 1.0)
}

pub(crate) fn sobel_at(rgba: &[u8], width: usize, height: usize, x: usize, y: usize) -> f64 {
    f64::from(sobel(rgba, width, height, x, y))
}

pub(crate) fn pixel_oklab_error(a: &[u8], b: &[u8]) -> f64 {
    let overlap = (f64::from(a[3]) / 255.0).min(f64::from(b[3]) / 255.0);
    if overlap == 0.0 {
        return 0.0;
    }
    let la = oklab(a[0], a[1], a[2]);
    let lb = oklab(b[0], b[1], b[2]);
    ((la.0 - lb.0).powi(2) + (la.1 - lb.1).powi(2) + (la.2 - lb.2).powi(2))
        .sqrt()
        .min(1.0)
        * overlap
}

fn oklab(r: u8, g: u8, b: u8) -> (f64, f64, f64) {
    let linear = |value: u8| {
        let value = f64::from(value) / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    let r = linear(r);
    let g = linear(g);
    let b = linear(b);
    let l = 0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b;
    let m = 0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b;
    let s = 0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b;
    let l = l.cbrt();
    let m = m.cbrt();
    let s = s.cbrt();
    (
        0.210_454_255_3 * l + 0.793_617_785 * m - 0.004_072_046_8 * s,
        1.977_998_495_1 * l - 2.428_592_205 * m + 0.450_593_709_9 * s,
        0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766 * s,
    )
}
