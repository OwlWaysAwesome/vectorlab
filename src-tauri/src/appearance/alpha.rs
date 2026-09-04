use serde::Serialize;

#[derive(Clone, Copy, Debug)]
pub struct AlphaConfig {
    pub minimum_opacity: f64,
    pub maximum_uniform_opacity: f64,
    pub maximum_uniform_mad: f64,
    pub minimum_interior_samples: usize,
    pub minimum_confidence: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct PixelRegion {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AlphaClass {
    Opaque,
    EdgeCoverage,
    UniformOpacity,
    CompositeAmbiguous,
    Uncertain,
}

impl AlphaClass {
    pub fn label(self) -> &'static str {
        match self {
            Self::Opaque => "opaque",
            Self::EdgeCoverage => "edgeCoverage",
            Self::UniformOpacity => "uniformOpacity",
            Self::CompositeAmbiguous => "compositeAmbiguous",
            Self::Uncertain => "uncertain",
        }
    }
}

#[derive(Clone, Debug)]
pub struct AlphaEvidence {
    pub class: AlphaClass,
    pub interior_alpha: f64,
    pub interior_mad: f64,
    pub boundary_alpha: f64,
    pub confidence: f64,
    pub base_rgb: [u8; 3],
    pub interior_samples: usize,
    pub boundary_samples: usize,
    pub matte_rgb: Option<[u8; 3]>,
    pub matte_confidence: f64,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundEvidence {
    pub color: [u8; 3],
    pub alpha: f64,
    pub confidence: f64,
}

pub fn analyze_region(
    source: &[u8],
    source_width: u32,
    source_height: u32,
    region: PixelRegion,
    overlapping_shape: bool,
    config: AlphaConfig,
) -> AlphaEvidence {
    let mut interior = Vec::new();
    let mut boundary = Vec::new();
    let x_end = (region.x + region.width).min(source_width);
    let y_end = (region.y + region.height).min(source_height);
    for y in region.y..y_end {
        for x in region.x..x_end {
            let alpha = pixel(source, source_width, x, y)[3];
            if alpha <= 8 {
                continue;
            }
            let mut surrounded = true;
            let mut locally_stable = true;
            for ny in y.saturating_sub(1)..=(y + 1).min(source_height - 1) {
                for nx in x.saturating_sub(1)..=(x + 1).min(source_width - 1) {
                    let neighbor = pixel(source, source_width, nx, ny)[3];
                    surrounded &= neighbor > 8;
                    locally_stable &= alpha.abs_diff(neighbor) <= 28;
                }
            }
            if surrounded && locally_stable {
                interior.push((x, y, alpha));
            } else {
                boundary.push((x, y, alpha));
            }
        }
    }

    if interior.len() < config.minimum_interior_samples {
        return empty_evidence(interior.len(), boundary.len());
    }
    let mut alpha_values: Vec<f64> = interior
        .iter()
        .map(|(_, _, alpha)| f64::from(*alpha) / 255.0)
        .collect();
    let interior_alpha = median(&mut alpha_values);
    let mut deviations: Vec<f64> = alpha_values
        .iter()
        .map(|value| (value - interior_alpha).abs())
        .collect();
    let interior_mad = median(&mut deviations);
    let low = percentile(&mut alpha_values.clone(), 0.10);
    let high = percentile(&mut alpha_values.clone(), 0.90);
    let boundary_alpha = if boundary.is_empty() {
        interior_alpha
    } else {
        boundary
            .iter()
            .map(|(_, _, alpha)| f64::from(*alpha) / 255.0)
            .sum::<f64>()
            / boundary.len() as f64
    };
    let stable_fraction = alpha_values
        .iter()
        .filter(|value| (**value - interior_alpha).abs() <= config.maximum_uniform_mad * 2.5)
        .count() as f64
        / alpha_values.len() as f64;
    let base_rgb = robust_rgb(source, source_width, &interior, interior_alpha);
    let spread = high - low;
    let partial = interior_alpha >= config.minimum_opacity
        && interior_alpha <= config.maximum_uniform_opacity;
    let multi_level = spread > 0.16 && interior_mad > config.maximum_uniform_mad;
    let (class, confidence) = if overlapping_shape && (partial || multi_level) {
        (AlphaClass::CompositeAmbiguous, 1.0 - spread.min(0.8))
    } else if partial
        && interior_mad <= config.maximum_uniform_mad
        && spread <= config.maximum_uniform_mad * 4.0
        && stable_fraction >= 0.82
    {
        let stability = (1.0 - interior_mad / config.maximum_uniform_mad.max(1e-9)).clamp(0.0, 1.0);
        (
            AlphaClass::UniformOpacity,
            (0.72 + stability * 0.20 + (stable_fraction - 0.82) * 0.44).clamp(0.0, 1.0),
        )
    } else if interior_alpha >= 0.97 && boundary.iter().any(|(_, _, alpha)| *alpha < 245) {
        (
            AlphaClass::EdgeCoverage,
            (0.84 + stable_fraction * 0.14).min(0.99),
        )
    } else if interior_alpha >= 0.985 && spread < 0.025 {
        (AlphaClass::Opaque, 0.98)
    } else if multi_level {
        (AlphaClass::CompositeAmbiguous, 0.75)
    } else {
        (AlphaClass::Uncertain, 0.45)
    };
    let (matte_rgb, matte_confidence) = estimate_matte(
        source,
        source_width,
        &boundary,
        base_rgb,
        class == AlphaClass::EdgeCoverage,
    );
    AlphaEvidence {
        class,
        interior_alpha,
        interior_mad,
        boundary_alpha,
        confidence: if confidence >= config.minimum_confidence {
            confidence
        } else {
            confidence.min(0.59)
        },
        base_rgb,
        interior_samples: interior.len(),
        boundary_samples: boundary.len(),
        matte_rgb,
        matte_confidence,
    }
}

pub fn estimate_background(source: &[u8], width: u32, height: u32) -> BackgroundEvidence {
    let mut samples = Vec::new();
    if width == 0 || height == 0 {
        return BackgroundEvidence {
            color: [0; 3],
            alpha: 0.0,
            confidence: 0.0,
        };
    }
    for x in 0..width {
        samples.push(pixel(source, width, x, 0));
        if height > 1 {
            samples.push(pixel(source, width, x, height - 1));
        }
    }
    for y in 1..height.saturating_sub(1) {
        samples.push(pixel(source, width, 0, y));
        if width > 1 {
            samples.push(pixel(source, width, width - 1, y));
        }
    }
    let med = channel_medians(&samples);
    let near = samples
        .iter()
        .filter(|sample| {
            sample
                .iter()
                .zip(med)
                .map(|(a, b)| u16::from(a.abs_diff(b)))
                .sum::<u16>()
                <= 24
        })
        .count() as f64
        / samples.len().max(1) as f64;
    BackgroundEvidence {
        color: [med[0], med[1], med[2]],
        alpha: f64::from(med[3]) / 255.0,
        confidence: near,
    }
}

#[allow(dead_code)] // Used by the conservative compositing solver tests; opaque inputs remain underdetermined.
pub fn invert_composite(observed: [u8; 3], background: [u8; 3], alpha: f64) -> Option<[u8; 3]> {
    if !(0.08..=0.98).contains(&alpha) {
        return None;
    }
    let mut output = [0; 3];
    for channel in 0..3 {
        let value =
            (f64::from(observed[channel]) - (1.0 - alpha) * f64::from(background[channel])) / alpha;
        if !(-2.0..=257.0).contains(&value) || !value.is_finite() {
            return None;
        }
        output[channel] = value.clamp(0.0, 255.0).round() as u8;
    }
    Some(output)
}

fn estimate_matte(
    source: &[u8],
    width: u32,
    boundary: &[(u32, u32, u8)],
    foreground: [u8; 3],
    eligible: bool,
) -> (Option<[u8; 3]>, f64) {
    if !eligible {
        return (None, 0.0);
    }
    let mut estimates = Vec::new();
    for (x, y, a8) in boundary {
        let alpha = f64::from(*a8) / 255.0;
        if !(0.08..=0.92).contains(&alpha) {
            continue;
        }
        let p = pixel(source, width, *x, *y);
        let distance = p[..3]
            .iter()
            .zip(foreground)
            .map(|(a, b)| u16::from(a.abs_diff(b)))
            .sum::<u16>();
        if distance < 18 {
            continue;
        }
        let mut matte = [0; 3];
        let mut valid = true;
        for c in 0..3 {
            let value = (f64::from(p[c]) - alpha * f64::from(foreground[c])) / (1.0 - alpha);
            valid &= (-4.0..=259.0).contains(&value);
            matte[c] = value.clamp(0.0, 255.0).round() as u8;
        }
        if valid {
            estimates.push(matte);
        }
    }
    if estimates.len() < 6 {
        return (None, 0.0);
    }
    let med = channel_medians(&estimates);
    let color = [med[0], med[1], med[2]];
    let near = estimates
        .iter()
        .filter(|sample| {
            sample
                .iter()
                .zip(color)
                .map(|(a, b)| a.abs_diff(b) as u16)
                .sum::<u16>()
                <= 30
        })
        .count() as f64
        / estimates.len() as f64;
    (near.ge(&0.72).then_some(color), near)
}

fn robust_rgb(source: &[u8], width: u32, points: &[(u32, u32, u8)], target_alpha: f64) -> [u8; 3] {
    let selected: Vec<[u8; 4]> = points
        .iter()
        .filter(|(_, _, a)| (f64::from(*a) / 255.0 - target_alpha).abs() <= 0.04)
        .map(|(x, y, _)| pixel(source, width, *x, *y))
        .collect();
    let med = channel_medians(&selected);
    [med[0], med[1], med[2]]
}

fn empty_evidence(interior: usize, boundary: usize) -> AlphaEvidence {
    AlphaEvidence {
        class: AlphaClass::Uncertain,
        interior_alpha: 0.0,
        interior_mad: 1.0,
        boundary_alpha: 0.0,
        confidence: 0.0,
        base_rgb: [0; 3],
        interior_samples: interior,
        boundary_samples: boundary,
        matte_rgb: None,
        matte_confidence: 0.0,
    }
}
fn pixel(source: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * width + x) * 4) as usize;
    [source[i], source[i + 1], source[i + 2], source[i + 3]]
}
fn channel_medians<const N: usize>(values: &[[u8; N]]) -> [u8; N] {
    let mut output = [0; N];
    for c in 0..N {
        let mut channel: Vec<u8> = values.iter().map(|v| v[c]).collect();
        channel.sort_unstable();
        output[c] = channel.get(channel.len() / 2).copied().unwrap_or(0);
    }
    output
}
fn median(values: &mut [f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(f64::total_cmp);
    values[values.len() / 2]
}
fn percentile(values: &mut [f64], q: f64) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(f64::total_cmp);
    values[((values.len() - 1) as f64 * q).round() as usize]
}

#[cfg(test)]
mod tests {
    use super::*;
    fn solid(alpha: u8) -> Vec<u8> {
        let mut image = vec![0; 16 * 16 * 4];
        for y in 2..14 {
            for x in 2..14 {
                let i = (y * 16 + x) * 4;
                image[i..i + 4].copy_from_slice(&[220, 30, 50, alpha]);
            }
        }
        image
    }
    #[test]
    fn uniform_partial_alpha_is_not_edge_coverage() {
        let image = solid(128);
        let evidence = analyze_region(
            &image,
            16,
            16,
            PixelRegion {
                x: 0,
                y: 0,
                width: 16,
                height: 16,
            },
            false,
            AlphaConfig {
                minimum_opacity: 0.08,
                maximum_uniform_opacity: 0.97,
                maximum_uniform_mad: 0.025,
                minimum_interior_samples: 9,
                minimum_confidence: 0.8,
            },
        );
        assert_eq!(evidence.class, AlphaClass::UniformOpacity);
        assert!((evidence.interior_alpha - 128.0 / 255.0).abs() < 0.01);
    }
    #[test]
    fn opaque_interior_with_partial_boundary_is_coverage() {
        let mut image = solid(255);
        for x in 2..14 {
            for y in [2, 13] {
                image[(y * 16 + x) * 4 + 3] = 100;
            }
        }
        for y in 2..14 {
            for x in [2, 13] {
                image[(y * 16 + x) * 4 + 3] = 100;
            }
        }
        let evidence = analyze_region(
            &image,
            16,
            16,
            PixelRegion {
                x: 0,
                y: 0,
                width: 16,
                height: 16,
            },
            false,
            AlphaConfig {
                minimum_opacity: 0.08,
                maximum_uniform_opacity: 0.97,
                maximum_uniform_mad: 0.025,
                minimum_interior_samples: 9,
                minimum_confidence: 0.8,
            },
        );
        assert_eq!(evidence.class, AlphaClass::EdgeCoverage);
    }
    #[test]
    fn composite_inversion_is_conditioned() {
        assert_eq!(
            invert_composite([128, 0, 127], [0, 0, 255], 0.5),
            Some([255, 0, 0])
        );
        assert!(invert_composite([10, 10, 10], [0, 0, 0], 0.01).is_none());
    }
    #[test]
    fn overlapping_uniform_alpha_is_composition_ambiguous() {
        let evidence = analyze_region(
            &solid(128),
            16,
            16,
            PixelRegion {
                x: 0,
                y: 0,
                width: 16,
                height: 16,
            },
            true,
            AlphaConfig {
                minimum_opacity: 0.08,
                maximum_uniform_opacity: 0.97,
                maximum_uniform_mad: 0.025,
                minimum_interior_samples: 9,
                minimum_confidence: 0.8,
            },
        );
        assert_eq!(evidence.class, AlphaClass::CompositeAmbiguous);
    }
    #[test]
    fn white_matte_fringe_is_detected_but_clean_colored_edge_is_not() {
        let mut contaminated = solid(255);
        for x in 2..14 {
            for y in [2, 13] {
                contaminated[(y * 16 + x) * 4..(y * 16 + x) * 4 + 4]
                    .copy_from_slice(&[238, 142, 152, 128]);
            }
        }
        for y in 3..13 {
            for x in [2, 13] {
                contaminated[(y * 16 + x) * 4..(y * 16 + x) * 4 + 4]
                    .copy_from_slice(&[238, 142, 152, 128]);
            }
        }
        let config = AlphaConfig {
            minimum_opacity: 0.08,
            maximum_uniform_opacity: 0.97,
            maximum_uniform_mad: 0.025,
            minimum_interior_samples: 9,
            minimum_confidence: 0.8,
        };
        let region = PixelRegion {
            x: 0,
            y: 0,
            width: 16,
            height: 16,
        };
        let evidence = analyze_region(&contaminated, 16, 16, region, false, config);
        assert_eq!(evidence.class, AlphaClass::EdgeCoverage);
        let matte = evidence
            .matte_rgb
            .expect("stable fringe should expose its matte");
        assert!(matte.iter().all(|channel| *channel >= 248));
        assert!(evidence.matte_confidence >= 0.72);

        let mut clean = solid(255);
        for x in 2..14 {
            for y in [2, 13] {
                clean[(y * 16 + x) * 4 + 3] = 128;
            }
        }
        for y in 3..13 {
            for x in [2, 13] {
                clean[(y * 16 + x) * 4 + 3] = 128;
            }
        }
        let clean_evidence = analyze_region(&clean, 16, 16, region, false, config);
        assert_eq!(clean_evidence.class, AlphaClass::EdgeCoverage);
        assert_eq!(clean_evidence.matte_rgb, None);
    }
}
