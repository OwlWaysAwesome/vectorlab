use resvg::{tiny_skia, usvg};

#[derive(Clone, Debug)]
pub struct RgbaRaster {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

pub fn render_svg(svg: &str, width: u32, height: u32) -> Result<RgbaRaster, String> {
    if width == 0 || height == 0 {
        return Err("Rasterization dimensions must be positive".into());
    }
    crate::svg::validation::validate_svg(svg)?;
    let options = usvg::Options::default();
    let tree = usvg::Tree::from_str(svg, &options)
        .map_err(|error| format!("Could not parse SVG for rasterization: {error}"))?;
    let mut pixmap =
        tiny_skia::Pixmap::new(width, height).ok_or("Could not allocate validation raster")?;
    let scale_x = width as f32 / tree.size().width();
    let scale_y = height as f32 / tree.size().height();
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale_x, scale_y),
        &mut pixmap.as_mut(),
    );

    let mut pixels = pixmap.take();
    for pixel in pixels.chunks_exact_mut(4) {
        let alpha = u16::from(pixel[3]);
        if alpha == 0 {
            pixel[0] = 0;
            pixel[1] = 0;
            pixel[2] = 0;
        } else if alpha < 255 {
            pixel[0] = ((u16::from(pixel[0]) * 255 + alpha / 2) / alpha).min(255) as u8;
            pixel[1] = ((u16::from(pixel[1]) * 255 + alpha / 2) / alpha).min(255) as u8;
            pixel[2] = ((u16::from(pixel[2]) * 255 + alpha / 2) / alpha).min(255) as u8;
        }
    }
    Ok(RgbaRaster {
        width,
        height,
        pixels,
    })
}
