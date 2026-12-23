mod cache;
mod metrics;
mod rasterize;

use crate::timing::Instant;

use base64::{engine::general_purpose::STANDARD, Engine};
use image::{codecs::png::PngEncoder, ExtendedColorType, ImageEncoder};
use serde::Serialize;

pub use metrics::{compare_rgba, FidelityWeights};
pub(crate) use metrics::{pixel_oklab_error, sobel_at};
pub use rasterize::{render_svg, RgbaRaster};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DifferenceMaps {
    pub absolute_png_base64: String,
    pub amplified_png_base64: String,
    pub edge_png_base64: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidationResult {
    pub width: u32,
    pub height: u32,
    pub mean_absolute_pixel_error: f64,
    pub perceptual_color_error: f64,
    pub alpha_error: f64,
    pub edge_error: f64,
    pub raster_fidelity: f64,
    pub rasterization_time_ms: u128,
    pub metrics_time_ms: u128,
    pub difference_time_ms: u128,
    pub total_validation_time_ms: u128,
    pub cache_hit: bool,
    pub difference_maps: Option<DifferenceMaps>,
}

#[derive(Clone, Copy, Debug)]
pub struct ValidationOptions {
    pub weights: FidelityWeights,
    pub include_difference_maps: bool,
}

impl Default for ValidationOptions {
    fn default() -> Self {
        Self {
            weights: FidelityWeights::default(),
            include_difference_maps: true,
        }
    }
}

pub fn validate_cached(
    source: &[u8],
    svg: &str,
    width: u32,
    height: u32,
    options: ValidationOptions,
) -> Result<ValidationResult, String> {
    cache::get_or_compute(source, svg, width, height, options)
}

pub(crate) fn validate_uncached(
    source: &[u8],
    svg: &str,
    width: u32,
    height: u32,
    options: ValidationOptions,
) -> Result<ValidationResult, String> {
    let total_started = Instant::now();
    let raster_started = Instant::now();
    let rendered = render_svg(svg, width, height)?;
    let rasterization_time_ms = raster_started.elapsed().as_millis();

    let metrics_started = Instant::now();
    let comparison = compare_rgba(source, &rendered.pixels, width, height, options.weights)?;
    let metrics_time_ms = metrics_started.elapsed().as_millis();

    let difference_started = Instant::now();
    let difference_maps = if options.include_difference_maps {
        Some(build_difference_maps(
            source,
            &rendered.pixels,
            width,
            height,
            &comparison.edge_differences,
        )?)
    } else {
        None
    };
    let difference_time_ms = difference_started.elapsed().as_millis();

    Ok(ValidationResult {
        width,
        height,
        mean_absolute_pixel_error: comparison.mean_absolute_pixel_error,
        perceptual_color_error: comparison.perceptual_color_error,
        alpha_error: comparison.alpha_error,
        edge_error: comparison.edge_error,
        raster_fidelity: comparison.raster_fidelity,
        rasterization_time_ms,
        metrics_time_ms,
        difference_time_ms,
        total_validation_time_ms: total_started.elapsed().as_millis(),
        cache_hit: false,
        difference_maps,
    })
}

fn build_difference_maps(
    source: &[u8],
    rendered: &[u8],
    width: u32,
    height: u32,
    edge_differences: &[u8],
) -> Result<DifferenceMaps, String> {
    let pixel_count = width as usize * height as usize;
    let mut map = vec![0u8; pixel_count * 4];
    for index in 0..pixel_count {
        let offset = index * 4;
        let alpha_a = f32::from(source[offset + 3]) / 255.0;
        let alpha_b = f32::from(rendered[offset + 3]) / 255.0;
        let mut difference = (alpha_a - alpha_b).abs();
        for channel in 0..3 {
            let a = f32::from(source[offset + channel]) / 255.0 * alpha_a;
            let b = f32::from(rendered[offset + channel]) / 255.0 * alpha_b;
            difference = difference.max((a - b).abs());
        }
        let value = (difference.clamp(0.0, 1.0) * 255.0).round() as u8;
        map[offset] = value;
        map[offset + 1] = value;
        map[offset + 2] = value;
        map[offset + 3] = 255;
    }
    let absolute_png_base64 = encode_png(&map, width, height)?;

    for pixel in map.chunks_exact_mut(4) {
        let amplified = u16::from(pixel[0]).saturating_mul(5).min(255) as u8;
        pixel[0] = amplified;
        pixel[1] = amplified / 4;
        pixel[2] = amplified / 2;
        pixel[3] = 255;
    }
    let amplified_png_base64 = encode_png(&map, width, height)?;

    for (index, pixel) in map.chunks_exact_mut(4).enumerate() {
        let edge = edge_differences[index];
        pixel[0] = edge;
        pixel[1] = edge / 5;
        pixel[2] = 0;
        pixel[3] = 255;
    }
    let edge_png_base64 = encode_png(&map, width, height)?;
    Ok(DifferenceMaps {
        absolute_png_base64,
        amplified_png_base64,
        edge_png_base64,
    })
}

fn encode_png(rgba: &[u8], width: u32, height: u32) -> Result<String, String> {
    let mut png = Vec::new();
    PngEncoder::new(&mut png)
        .write_image(rgba, width, height, ExtendedColorType::Rgba8)
        .map_err(|error| format!("Could not encode difference map: {error}"))?;
    Ok(STANDARD.encode(png))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CIRCLE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 64 64"><circle cx="32" cy="32" r="20" fill="#121416" fill-opacity="0.75"/></svg>"##;

    #[test]
    fn resvg_rasterization_preserves_dimensions_and_alpha() {
        let raster = render_svg(CIRCLE, 128, 96).unwrap();
        assert_eq!((raster.width, raster.height), (128, 96));
        assert_eq!(raster.pixels.len(), 128 * 96 * 4);
        assert_eq!(raster.pixels[3], 0);
        assert!(raster
            .pixels
            .chunks_exact(4)
            .any(|pixel| pixel[3] > 0 && pixel[3] < 255));
    }

    #[test]
    fn identical_rasters_have_perfect_deterministic_fidelity() {
        let raster = render_svg(CIRCLE, 64, 64).unwrap();
        let first = compare_rgba(
            &raster.pixels,
            &raster.pixels,
            64,
            64,
            FidelityWeights::default(),
        )
        .unwrap();
        let second = compare_rgba(
            &raster.pixels,
            &raster.pixels,
            64,
            64,
            FidelityWeights::default(),
        )
        .unwrap();
        assert_eq!(first.raster_fidelity, 100.0);
        assert_eq!(first.raster_fidelity, second.raster_fidelity);
        assert_eq!(first.alpha_error, 0.0);
    }

    #[test]
    fn difference_maps_are_generated_in_memory() {
        let raster = render_svg(CIRCLE, 64, 64).unwrap();
        let mut changed = raster.pixels.clone();
        changed[3] = 255;
        let result =
            validate_uncached(&changed, CIRCLE, 64, 64, ValidationOptions::default()).unwrap();
        let maps = result.difference_maps.unwrap();
        assert!(!maps.absolute_png_base64.is_empty());
        assert!(!maps.amplified_png_base64.is_empty());
        assert!(!maps.edge_png_base64.is_empty());
        assert!(result.raster_fidelity < 100.0);
    }

    #[test]
    fn scene_round_trip_is_visually_stable() {
        let document = crate::svg::scene::VectorDocument::from_svg(CIRCLE).unwrap();
        let round_trip = document.to_svg(crate::svg::scene::SvgSerializationOptions::default());
        let original = render_svg(CIRCLE, 64, 64).unwrap();
        let serialized = render_svg(&round_trip, 64, 64).unwrap();
        let comparison = compare_rgba(
            &original.pixels,
            &serialized.pixels,
            64,
            64,
            FidelityWeights::default(),
        )
        .unwrap();
        assert!(
            comparison.raster_fidelity > 99.999,
            "fidelity was {}",
            comparison.raster_fidelity
        );
    }

    #[test]
    fn validation_cache_is_keyed_by_source_scene_dimensions_and_weights() {
        let raster = render_svg(CIRCLE, 64, 64).unwrap();
        let options = ValidationOptions {
            include_difference_maps: false,
            ..ValidationOptions::default()
        };
        let first = validate_cached(&raster.pixels, CIRCLE, 64, 64, options).unwrap();
        let second = validate_cached(&raster.pixels, CIRCLE, 64, 64, options).unwrap();
        assert!(!first.cache_hit);
        assert!(second.cache_hit);
        assert_eq!(first.raster_fidelity, second.raster_fidelity);
    }
}
