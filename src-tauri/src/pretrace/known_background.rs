use crate::timing::Instant;
use std::{
    collections::{HashMap, VecDeque},
    time::Duration,
};

use serde::Serialize;

use crate::vectorization::{BackgroundMode, BackgroundSelection, ProcessingMode};

#[derive(Clone, Copy, Debug)]
pub struct KnownBackgroundConfig {
    pub minimum_background_confidence: f64,
    pub minimum_border_consensus: f64,
    pub maximum_background_mad: f64,
    pub minimum_foreground_contrast: f64,
    pub minimum_inversion_confidence: f64,
    pub maximum_channel_alpha_disagreement: f64,
    pub maximum_reconstruction_residual: f64,
    pub minimum_candidate_improvement: f64,
    pub cluster_tolerance: u8,
}

impl KnownBackgroundConfig {
    pub fn for_mode(mode: &ProcessingMode) -> Self {
        match mode {
            ProcessingMode::Fast => Self {
                minimum_background_confidence: 0.97,
                minimum_border_consensus: 0.985,
                maximum_background_mad: 0.012,
                minimum_foreground_contrast: 0.12,
                minimum_inversion_confidence: 0.94,
                maximum_channel_alpha_disagreement: 0.025,
                maximum_reconstruction_residual: 0.012,
                minimum_candidate_improvement: 0.20,
                cluster_tolerance: 5,
            },
            ProcessingMode::Balanced => Self {
                minimum_background_confidence: 0.93,
                minimum_border_consensus: 0.96,
                maximum_background_mad: 0.025,
                minimum_foreground_contrast: 0.08,
                minimum_inversion_confidence: 0.88,
                maximum_channel_alpha_disagreement: 0.05,
                maximum_reconstruction_residual: 0.025,
                minimum_candidate_improvement: 0.08,
                cluster_tolerance: 9,
            },
            ProcessingMode::MaxPrecision => Self {
                minimum_background_confidence: 0.97,
                minimum_border_consensus: 0.98,
                maximum_background_mad: 0.015,
                minimum_foreground_contrast: 0.10,
                minimum_inversion_confidence: 0.94,
                maximum_channel_alpha_disagreement: 0.03,
                maximum_reconstruction_residual: 0.015,
                minimum_candidate_improvement: 0.12,
                cluster_tolerance: 6,
            },
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundEstimate {
    pub color: String,
    pub rgb: [u8; 3],
    pub confidence: f64,
    pub coverage_ratio: f64,
    pub border_ratio: f64,
    pub connected_ratio: f64,
    pub corner_agreement: f64,
    pub variance: f64,
    pub source: String,
    pub decision: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InversionDiagnostic {
    pub layer: String,
    pub observed_composite: String,
    pub foreground: String,
    pub object_opacity: f64,
    pub residual: f64,
    pub channel_alpha_disagreement: f64,
    pub condition: String,
    pub confidence: f64,
}

pub struct KnownBackgroundRecovery {
    pub pseudo_rgba: Vec<u8>,
    pub background: BackgroundEstimate,
    pub diagnostics: Vec<InversionDiagnostic>,
    pub background_time: Duration,
    pub inversion_time: Duration,
    pub pseudo_time: Duration,
}

#[derive(Clone, Debug)]
struct Cluster {
    color: [u8; 3],
    count: usize,
}

pub fn recover(
    source: &[u8],
    width: u32,
    height: u32,
    mode: &ProcessingMode,
    selection: &BackgroundSelection,
) -> Option<KnownBackgroundRecovery> {
    if source.chunks_exact(4).any(|pixel| pixel[3] < 250)
        || matches!(selection.mode, BackgroundMode::Transparent)
    {
        return None;
    }
    let config = KnownBackgroundConfig::for_mode(mode);
    let background_started = Instant::now();
    let background = estimate_background(source, width, height, selection, config)?;
    let background_time = background_started.elapsed();
    let inversion_started = Instant::now();
    let clusters = foreground_clusters(source, width, height, background.rgb, config);
    if clusters.len() != 3 {
        return None;
    }
    let solution = solve_three_regions(&clusters, background.rgb, config)?;
    let inversion_time = inversion_started.elapsed();
    let pseudo_started = Instant::now();
    let pseudo_rgba = build_pseudo(source, background.rgb, &solution, config);
    let pseudo_time = pseudo_started.elapsed();
    Some(KnownBackgroundRecovery {
        pseudo_rgba,
        background,
        diagnostics: solution.diagnostics,
        background_time,
        inversion_time,
        pseudo_time,
    })
}

pub fn estimate_background(
    source: &[u8],
    width: u32,
    height: u32,
    selection: &BackgroundSelection,
    config: KnownBackgroundConfig,
) -> Option<BackgroundEstimate> {
    let explicit = match selection.mode {
        BackgroundMode::White => Some(([255, 255, 255], "Explicit")),
        BackgroundMode::Black => Some(([0, 0, 0], "Explicit")),
        BackgroundMode::Custom => {
            parse_hex(selection.color.as_deref()?).map(|color| (color, "Explicit"))
        }
        BackgroundMode::Auto => None,
        BackgroundMode::Transparent => return None,
    };
    let color = explicit
        .map(|value| value.0)
        .unwrap_or_else(|| corner_median(source, width, height));
    let tolerance = config.cluster_tolerance;
    let border = border_indices(width, height);
    let border_ratio = border
        .iter()
        .filter(|index| distance(pixel(source, **index), color) <= tolerance)
        .count() as f64
        / border.len().max(1) as f64;
    let corners = [
        0,
        width.saturating_sub(1) as usize,
        (height.saturating_sub(1) * width) as usize,
        (width * height).saturating_sub(1) as usize,
    ];
    let corner_agreement = corners
        .iter()
        .filter(|index| distance(pixel(source, **index), color) <= tolerance)
        .count() as f64
        / 4.0;
    let coverage_ratio = source
        .chunks_exact(4)
        .filter(|pixel| distance([pixel[0], pixel[1], pixel[2]], color) <= tolerance)
        .count() as f64
        / (width as usize * height as usize).max(1) as f64;
    let connected_ratio = connected_background_ratio(source, width, height, color, tolerance);
    let variance = border
        .iter()
        .map(|index| distance(pixel(source, *index), color) as f64 / 255.0)
        .sum::<f64>()
        / border.len().max(1) as f64;
    let connected_score = (connected_ratio / coverage_ratio.max(1e-9)).clamp(0.0, 1.0);
    let confidence = if explicit.is_some() {
        1.0
    } else {
        (0.45 * border_ratio
            + 0.20 * corner_agreement
            + 0.20 * connected_score
            + 0.15 * (1.0 - variance / config.maximum_background_mad).clamp(0.0, 1.0))
        .clamp(0.0, 1.0)
    };
    let accepted = explicit.is_some()
        || (confidence >= config.minimum_background_confidence
            && border_ratio >= config.minimum_border_consensus
            && variance <= config.maximum_background_mad
            && connected_ratio >= 0.15);
    accepted.then(|| BackgroundEstimate {
        color: hex(color),
        rgb: color,
        confidence,
        coverage_ratio,
        border_ratio,
        connected_ratio,
        corner_agreement,
        variance,
        source: explicit.map_or("Consensus", |value| value.1).into(),
        decision: "Known uniform background".into(),
    })
}

#[derive(Clone)]
struct Solution {
    a: Cluster,
    b: Cluster,
    overlap: Cluster,
    fa: [u8; 3],
    fb: [u8; 3],
    aa: f64,
    ab: f64,
    a_over_b: bool,
    diagnostics: Vec<InversionDiagnostic>,
}

fn solve_three_regions(
    clusters: &[Cluster],
    bg: [u8; 3],
    config: KnownBackgroundConfig,
) -> Option<Solution> {
    let mut best: Option<(f64, Solution)> = None;
    for ai in 0..3 {
        for bi in 0..3 {
            if ai == bi {
                continue;
            }
            for oi in 0..3 {
                if oi == ai || oi == bi {
                    continue;
                }
                let a = &clusters[ai];
                let b = &clusters[bi];
                let overlap = &clusters[oi];
                for a_over_b in [true, false] {
                    let (top, bottom) = if a_over_b { (a, b) } else { (b, a) };
                    let (top_alpha, disagreement) =
                        alpha_from_overlap(top.color, bottom.color, overlap.color, bg)?;
                    if !(0.12..=0.90).contains(&top_alpha)
                        || disagreement > config.maximum_channel_alpha_disagreement
                    {
                        continue;
                    }
                    let top_min = gamut_min_alpha(top.color, bg)?;
                    let bottom_min = gamut_min_alpha(bottom.color, bg)?;
                    if top_alpha + 0.01 < top_min || top_alpha + 0.01 < bottom_min {
                        continue;
                    }
                    // The overlap uniquely constrains the top opacity. The lower
                    // paint is admitted only under the narrow shared-opacity
                    // palette hypothesis used by common two-color emblems.
                    let bottom_alpha = top_alpha;
                    if !(0.12..=0.90).contains(&bottom_alpha) {
                        continue;
                    }
                    let top_fg = invert_color(top.color, bg, top_alpha)?;
                    let bottom_fg = invert_color(bottom.color, bg, bottom_alpha)?;
                    if contrast(top_fg, bg) < config.minimum_foreground_contrast
                        || contrast(bottom_fg, bg) < config.minimum_foreground_contrast
                        || chroma(top_fg) < 0.35
                        || chroma(bottom_fg) < 0.35
                    {
                        continue;
                    }
                    let bottom_on_background =
                        super::source_over_rgb(bottom_fg, bottom_alpha, bg, 1.0);
                    let predicted =
                        super::source_over_rgb(top_fg, top_alpha, bottom_on_background, 1.0);
                    let residual = distance(predicted, overlap.color) as f64 / 255.0;
                    if residual > config.maximum_reconstruction_residual {
                        continue;
                    }
                    let confidence = (1.0 - residual * 4.0 - disagreement * 4.0).clamp(0.0, 1.0);
                    if confidence < config.minimum_inversion_confidence {
                        continue;
                    }
                    let (fa, aa, fb, ab) = if a_over_b {
                        (top_fg, top_alpha, bottom_fg, bottom_alpha)
                    } else {
                        (bottom_fg, bottom_alpha, top_fg, top_alpha)
                    };
                    let diagnostics = vec![
                        diagnostic("A", a.color, fa, aa, residual, disagreement, confidence),
                        diagnostic("B", b.color, fb, ab, residual, disagreement, confidence),
                    ];
                    let solution = Solution {
                        a: a.clone(),
                        b: b.clone(),
                        overlap: overlap.clone(),
                        fa,
                        fb,
                        aa,
                        ab,
                        a_over_b,
                        diagnostics,
                    };
                    if best.as_ref().is_none_or(|current| residual < current.0) {
                        best = Some((residual, solution));
                    }
                }
            }
        }
    }
    best.map(|value| value.1)
}

fn build_pseudo(
    source: &[u8],
    bg: [u8; 3],
    solution: &Solution,
    config: KnownBackgroundConfig,
) -> Vec<u8> {
    let overlap_rgba = if solution.a_over_b {
        super::source_over_rgba(solution.fa, solution.aa, solution.fb, solution.ab)
    } else {
        super::source_over_rgba(solution.fb, solution.ab, solution.fa, solution.aa)
    };
    let mut output = Vec::with_capacity(source.len());
    for pixel in source.chunks_exact(4) {
        let color = [pixel[0], pixel[1], pixel[2]];
        let choices = [
            (distance(color, bg), [0, 0, 0, 0]),
            (
                distance(color, solution.a.color),
                rgba(solution.fa, solution.aa),
            ),
            (
                distance(color, solution.b.color),
                rgba(solution.fb, solution.ab),
            ),
            (distance(color, solution.overlap.color), overlap_rgba),
        ];
        let selected = choices.into_iter().min_by_key(|choice| choice.0).unwrap();
        if selected.0 <= config.cluster_tolerance.saturating_mul(3) {
            output.extend_from_slice(&selected.1);
        } else {
            output.extend_from_slice(&[0, 0, 0, 0]);
        }
    }
    output
}

fn foreground_clusters(
    source: &[u8],
    width: u32,
    height: u32,
    bg: [u8; 3],
    config: KnownBackgroundConfig,
) -> Vec<Cluster> {
    let mut counts = HashMap::<[u8; 3], usize>::new();
    for y in 1..height.saturating_sub(1) {
        for x in 1..width.saturating_sub(1) {
            let index = (y * width + x) as usize;
            let color = pixel(source, index);
            if distance(color, bg) <= config.cluster_tolerance
                || !stable(source, width, x, y, color, config.cluster_tolerance)
            {
                continue;
            }
            let quantized = color.map(|value| ((u16::from(value) + 2) / 4 * 4).min(255) as u8);
            *counts.entry(quantized).or_default() += 1;
        }
    }
    let mut clusters: Vec<_> = counts
        .into_iter()
        .filter(|(_, count)| *count >= 32)
        .map(|(color, count)| Cluster { color, count })
        .collect();
    clusters.sort_by(|a, b| b.count.cmp(&a.count));
    clusters.truncate(4);
    clusters
}

fn alpha_from_overlap(
    top: [u8; 3],
    bottom: [u8; 3],
    overlap: [u8; 3],
    bg: [u8; 3],
) -> Option<(f64, f64)> {
    let mut values = Vec::new();
    for channel in 0..3 {
        let denominator = f64::from(bottom[channel]) - f64::from(bg[channel]);
        if denominator.abs() < 12.0 {
            continue;
        }
        values.push(1.0 - (f64::from(overlap[channel]) - f64::from(top[channel])) / denominator);
    }
    if values.len() < 2 {
        return None;
    }
    values.sort_by(f64::total_cmp);
    let alpha = values[values.len() / 2];
    let disagreement = values
        .iter()
        .map(|value| (value - alpha).abs())
        .fold(0.0, f64::max);
    Some((alpha, disagreement))
}

fn gamut_min_alpha(observed: [u8; 3], bg: [u8; 3]) -> Option<f64> {
    let mut lower: f64 = 0.0;
    for channel in 0..3 {
        let c = f64::from(observed[channel]) / 255.0;
        let b = f64::from(bg[channel]) / 255.0;
        let required = if c < b {
            (b - c) / b.max(1e-9)
        } else {
            (c - b) / (1.0 - b).max(1e-9)
        };
        lower = lower.max(required);
    }
    (lower > 0.02).then_some(lower)
}

fn invert_color(observed: [u8; 3], bg: [u8; 3], alpha: f64) -> Option<[u8; 3]> {
    let mut result = [0; 3];
    for channel in 0..3 {
        let value = (f64::from(observed[channel]) - (1.0 - alpha) * f64::from(bg[channel])) / alpha;
        if !(-1.5..=256.5).contains(&value) {
            return None;
        }
        result[channel] = value.round().clamp(0.0, 255.0) as u8;
    }
    Some(result)
}

fn diagnostic(
    layer: &str,
    observed: [u8; 3],
    foreground: [u8; 3],
    opacity: f64,
    residual: f64,
    disagreement: f64,
    confidence: f64,
) -> InversionDiagnostic {
    InversionDiagnostic {
        layer: layer.into(),
        observed_composite: hex(observed),
        foreground: hex(foreground),
        object_opacity: opacity,
        residual,
        channel_alpha_disagreement: disagreement,
        condition: if confidence > 0.95 { "strong" } else { "good" }.into(),
        confidence,
    }
}

fn connected_background_ratio(
    source: &[u8],
    width: u32,
    height: u32,
    color: [u8; 3],
    tolerance: u8,
) -> f64 {
    let count = width as usize * height as usize;
    if count == 0 {
        return 0.0;
    }
    let mut seen = vec![false; count];
    let mut queue = VecDeque::new();
    for index in border_indices(width, height) {
        if !seen[index] && distance(pixel(source, index), color) <= tolerance {
            seen[index] = true;
            queue.push_back(index);
        }
    }
    while let Some(index) = queue.pop_front() {
        let x = index % width as usize;
        let y = index / width as usize;
        for (nx, ny) in [
            (x.wrapping_sub(1), y),
            (x + 1, y),
            (x, y.wrapping_sub(1)),
            (x, y + 1),
        ] {
            if nx >= width as usize || ny >= height as usize {
                continue;
            }
            let next = ny * width as usize + nx;
            if !seen[next] && distance(pixel(source, next), color) <= tolerance {
                seen[next] = true;
                queue.push_back(next);
            }
        }
    }
    seen.into_iter().filter(|value| *value).count() as f64 / count as f64
}

fn border_indices(width: u32, height: u32) -> Vec<usize> {
    let mut result = Vec::new();
    for x in 0..width {
        result.push(x as usize);
        if height > 1 {
            result.push(((height - 1) * width + x) as usize);
        }
    }
    for y in 1..height.saturating_sub(1) {
        result.push((y * width) as usize);
        if width > 1 {
            result.push((y * width + width - 1) as usize);
        }
    }
    result
}

fn corner_median(source: &[u8], width: u32, height: u32) -> [u8; 3] {
    let size = width.min(height).min(8);
    let mut channels = [Vec::new(), Vec::new(), Vec::new()];
    for y in 0..size {
        for x in 0..size {
            for (sx, sy) in [
                (x, y),
                (width - 1 - x, y),
                (x, height - 1 - y),
                (width - 1 - x, height - 1 - y),
            ] {
                let p = pixel(source, (sy * width + sx) as usize);
                for channel in 0..3 {
                    channels[channel].push(p[channel]);
                }
            }
        }
    }
    [
        median(&mut channels[0]),
        median(&mut channels[1]),
        median(&mut channels[2]),
    ]
}

fn stable(source: &[u8], width: u32, x: u32, y: u32, color: [u8; 3], tolerance: u8) -> bool {
    [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)]
        .into_iter()
        .all(|(x, y)| distance(pixel(source, (y * width + x) as usize), color) <= tolerance)
}
fn pixel(source: &[u8], index: usize) -> [u8; 3] {
    [
        source[index * 4],
        source[index * 4 + 1],
        source[index * 4 + 2],
    ]
}
fn distance(a: [u8; 3], b: [u8; 3]) -> u8 {
    a.into_iter()
        .zip(b)
        .map(|(a, b)| a.abs_diff(b))
        .max()
        .unwrap_or(0)
}
fn contrast(a: [u8; 3], b: [u8; 3]) -> f64 {
    f64::from(distance(a, b)) / 255.0
}
fn chroma(color: [u8; 3]) -> f64 {
    let minimum = color.into_iter().min().unwrap_or(0);
    let maximum = color.into_iter().max().unwrap_or(0);
    f64::from(maximum - minimum) / 255.0
}
fn rgba(color: [u8; 3], alpha: f64) -> [u8; 4] {
    [color[0], color[1], color[2], (alpha * 255.0).round() as u8]
}
fn median(values: &mut [u8]) -> u8 {
    values.sort_unstable();
    values.get(values.len() / 2).copied().unwrap_or(0)
}
fn hex(color: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", color[0], color[1], color[2])
}
fn parse_hex(value: &str) -> Option<[u8; 3]> {
    let hex = value.trim().strip_prefix('#')?;
    if hex.len() != 6 {
        return None;
    }
    let n = u32::from_str_radix(hex, 16).ok()?;
    Some([
        ((n >> 16) & 255) as u8,
        ((n >> 8) & 255) as u8,
        (n & 255) as u8,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::validation::render_svg;

    #[test]
    fn clean_white_overlap_recovers_pseudo_alpha() {
        let svg = include_str!("../../../fixtures/references/known-bg-circles-white.svg");
        let source = render_svg(svg, 128, 128).unwrap().pixels;
        let config = KnownBackgroundConfig::for_mode(&ProcessingMode::Balanced);
        let background =
            estimate_background(&source, 128, 128, &BackgroundSelection::default(), config)
                .unwrap();
        let clusters = foreground_clusters(&source, 128, 128, background.rgb, config);
        let solution = solve_three_regions(&clusters, background.rgb, config);
        assert!(solution.is_some());
        let recovery = recover(
            &source,
            128,
            128,
            &ProcessingMode::Balanced,
            &BackgroundSelection::default(),
        )
        .unwrap();
        assert!(recovery
            .pseudo_rgba
            .chunks_exact(4)
            .any(|pixel| pixel[3] > 0));
    }

    #[test]
    fn explicit_background_is_authoritative_but_auto_rejects_split_border() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><rect width="32" height="64" fill="white"/><rect x="32" width="32" height="64" fill="black"/></svg>"##;
        let source = render_svg(svg, 64, 64).unwrap().pixels;
        let config = KnownBackgroundConfig::for_mode(&ProcessingMode::Balanced);
        assert!(
            estimate_background(&source, 64, 64, &BackgroundSelection::default(), config).is_none()
        );
        let explicit = BackgroundSelection {
            mode: BackgroundMode::White,
            color: None,
        };
        let estimate = estimate_background(&source, 64, 64, &explicit, config).unwrap();
        assert_eq!(estimate.rgb, [255, 255, 255]);
        assert_eq!(estimate.confidence, 1.0);
    }

    #[test]
    fn gradient_background_is_rejected() {
        let mut source = Vec::new();
        for _y in 0..64 {
            for x in 0..64 {
                let value = (x * 4) as u8;
                source.extend_from_slice(&[value, value, value, 255]);
            }
        }
        assert!(estimate_background(
            &source,
            64,
            64,
            &BackgroundSelection::default(),
            KnownBackgroundConfig::for_mode(&ProcessingMode::Balanced)
        )
        .is_none());
    }

    #[test]
    fn overlap_alpha_is_channel_consistent_and_bad_channels_are_rejected() {
        let good = alpha_from_overlap(
            [152, 188, 244],
            [248, 152, 168],
            [148, 136, 200],
            [255, 255, 255],
        )
        .unwrap();
        assert!((good.0 - 0.5).abs() < 0.02);
        assert!(good.1 < 0.02);
        let bad = alpha_from_overlap(
            [152, 188, 244],
            [248, 152, 168],
            [220, 40, 100],
            [255, 255, 255],
        )
        .unwrap();
        assert!(bad.1 > 0.1);
    }

    #[test]
    fn gamut_and_underdetermined_gray_are_rejected() {
        assert!(invert_color([250, 10, 10], [255, 255, 255], 0.1).is_none());
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><rect width="64" height="64" fill="white"/><rect x="12" y="12" width="40" height="40" fill="#808080"/></svg>"##;
        let source = render_svg(svg, 64, 64).unwrap().pixels;
        assert!(recover(
            &source,
            64,
            64,
            &ProcessingMode::Balanced,
            &BackgroundSelection::default()
        )
        .is_none());
    }

    #[test]
    fn recovery_is_deterministic() {
        let svg = include_str!("../../../fixtures/references/known-bg-circles-white.svg");
        let source = render_svg(svg, 128, 128).unwrap().pixels;
        let first = recover(
            &source,
            128,
            128,
            &ProcessingMode::Balanced,
            &BackgroundSelection::default(),
        )
        .unwrap();
        let second = recover(
            &source,
            128,
            128,
            &ProcessingMode::Balanced,
            &BackgroundSelection::default(),
        )
        .unwrap();
        assert_eq!(first.pseudo_rgba, second.pseudo_rgba);
        assert_eq!(first.background.color, second.background.color);
        assert_eq!(
            first.diagnostics[0].foreground,
            second.diagnostics[0].foreground
        );
    }
}
