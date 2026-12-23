use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::svg::{
    scene::{
        FillRule, Geometry, Paint, PathCommand, Point, StrokeLineCap, StrokeLineJoin,
        SvgSerializationOptions, VectorDocument, VectorShape,
    },
    validation::validate_svg,
};

const KAPPA: f64 = 0.552_284_749_830_793_6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportFormat {
    Svg,
    Pdf,
    Eps,
    Dxf,
}

impl ExportFormat {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "svg" => Ok(Self::Svg),
            "pdf" => Ok(Self::Pdf),
            "eps" => Ok(Self::Eps),
            "dxf" => Ok(Self::Dxf),
            other => Err(format!(
                "Unsupported export format '{other}' (expected svg, pdf, eps, or dxf)"
            )),
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Svg => "svg",
            Self::Pdf => "pdf",
            Self::Eps => "eps",
            Self::Dxf => "dxf",
        }
    }
}

pub fn export_vector_bytes(svg: &str, format: ExportFormat) -> Result<Vec<u8>, String> {
    validate_svg(svg)?;
    if format == ExportFormat::Svg {
        return Ok(svg.as_bytes().to_vec());
    }
    let document = VectorDocument::from_svg(svg)?;
    match format {
        ExportFormat::Svg => Ok(document
            .to_svg(SvgSerializationOptions {
                precision: 3,
                pretty: true,
            })
            .into_bytes()),
        ExportFormat::Pdf => Ok(export_to_pdf(&document)),
        ExportFormat::Eps => Ok(export_to_eps(&document).into_bytes()),
        ExportFormat::Dxf => Ok(export_to_dxf(&document).into_bytes()),
    }
}

fn parse_rgb_f64(paint: &Paint) -> Option<(f64, f64, f64)> {
    let raw = paint.representative_color()?.trim();
    if let Some(hex) = raw.strip_prefix('#') {
        if hex.len() == 6 {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            return Some((
                f64::from(r) / 255.0,
                f64::from(g) / 255.0,
                f64::from(b) / 255.0,
            ));
        }
        if hex.len() == 3 {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
            return Some((
                f64::from(r) / 255.0,
                f64::from(g) / 255.0,
                f64::from(b) / 255.0,
            ));
        }
    }
    match raw.to_ascii_lowercase().as_str() {
        "black" => Some((0.0, 0.0, 0.0)),
        "white" => Some((1.0, 1.0, 1.0)),
        "red" => Some((1.0, 0.0, 0.0)),
        "green" => Some((0.0, 0.5, 0.0)),
        "blue" => Some((0.0, 0.0, 1.0)),
        _ => Some((0.0, 0.0, 0.0)),
    }
}

#[derive(Clone, Copy)]
enum BezierOp {
    Move(Point),
    Line(Point),
    Cubic(Point, Point, Point),
    Close,
}

fn geometry_to_ops(shape: &VectorShape) -> Vec<BezierOp> {
    let mut ops = Vec::new();
    match &shape.geometry {
        Geometry::Path(path) => {
            let mut current = Point { x: 0.0, y: 0.0 };
            for command in &path.commands {
                match *command {
                    PathCommand::MoveTo(pt) => {
                        current = pt;
                        ops.push(BezierOp::Move(pt));
                    }
                    PathCommand::LineTo(pt) => {
                        current = pt;
                        ops.push(BezierOp::Line(pt));
                    }
                    PathCommand::CubicBezier {
                        control1,
                        control2,
                        to,
                    } => {
                        current = to;
                        ops.push(BezierOp::Cubic(control1, control2, to));
                    }
                    PathCommand::QuadraticBezier { control, to } => {
                        let c1 = Point {
                            x: current.x + (2.0 / 3.0) * (control.x - current.x),
                            y: current.y + (2.0 / 3.0) * (control.y - current.y),
                        };
                        let c2 = Point {
                            x: to.x + (2.0 / 3.0) * (control.x - to.x),
                            y: to.y + (2.0 / 3.0) * (control.y - to.y),
                        };
                        current = to;
                        ops.push(BezierOp::Cubic(c1, c2, to));
                    }
                    PathCommand::Arc { to, .. } => {
                        current = to;
                        ops.push(BezierOp::Line(to));
                    }
                    PathCommand::ClosePath => ops.push(BezierOp::Close),
                }
            }
        }
        Geometry::Circle { cx, cy, radius } => {
            push_ellipse_ops(&mut ops, *cx, *cy, *radius, *radius);
        }
        Geometry::Ellipse { cx, cy, rx, ry } => {
            push_ellipse_ops(&mut ops, *cx, *cy, *rx, *ry);
        }
        Geometry::Rect {
            x,
            y,
            width,
            height,
        } => {
            ops.push(BezierOp::Move(Point { x: *x, y: *y }));
            ops.push(BezierOp::Line(Point {
                x: x + width,
                y: *y,
            }));
            ops.push(BezierOp::Line(Point {
                x: x + width,
                y: y + height,
            }));
            ops.push(BezierOp::Line(Point {
                x: *x,
                y: y + height,
            }));
            ops.push(BezierOp::Close);
        }
        Geometry::RoundedRect {
            x,
            y,
            width,
            height,
            rx,
            ry,
        } => {
            let rx = rx.min(width * 0.5).max(0.0);
            let ry = ry.min(height * 0.5).max(0.0);
            let kx = rx * KAPPA;
            let ky = ry * KAPPA;
            ops.push(BezierOp::Move(Point { x: x + rx, y: *y }));
            ops.push(BezierOp::Line(Point {
                x: x + width - rx,
                y: *y,
            }));
            ops.push(BezierOp::Cubic(
                Point {
                    x: x + width - rx + kx,
                    y: *y,
                },
                Point {
                    x: x + width,
                    y: y + ry - ky,
                },
                Point {
                    x: x + width,
                    y: y + ry,
                },
            ));
            ops.push(BezierOp::Line(Point {
                x: x + width,
                y: y + height - ry,
            }));
            ops.push(BezierOp::Cubic(
                Point {
                    x: x + width,
                    y: y + height - ry + ky,
                },
                Point {
                    x: x + width - rx + kx,
                    y: y + height,
                },
                Point {
                    x: x + width - rx,
                    y: y + height,
                },
            ));
            ops.push(BezierOp::Line(Point {
                x: x + rx,
                y: y + height,
            }));
            ops.push(BezierOp::Cubic(
                Point {
                    x: x + rx - kx,
                    y: y + height,
                },
                Point {
                    x: *x,
                    y: y + height - ry + ky,
                },
                Point {
                    x: *x,
                    y: y + height - ry,
                },
            ));
            ops.push(BezierOp::Line(Point { x: *x, y: y + ry }));
            ops.push(BezierOp::Cubic(
                Point {
                    x: *x,
                    y: y + ry - ky,
                },
                Point {
                    x: x + rx - kx,
                    y: *y,
                },
                Point { x: x + rx, y: *y },
            ));
            ops.push(BezierOp::Close);
        }
        Geometry::Line { from, to } => {
            ops.push(BezierOp::Move(*from));
            ops.push(BezierOp::Line(*to));
        }
        Geometry::Polyline { points } => {
            if let Some((first, rest)) = points.split_first() {
                ops.push(BezierOp::Move(*first));
                for pt in rest {
                    ops.push(BezierOp::Line(*pt));
                }
            }
        }
        Geometry::Polygon { points } => {
            if let Some((first, rest)) = points.split_first() {
                ops.push(BezierOp::Move(*first));
                for pt in rest {
                    ops.push(BezierOp::Line(*pt));
                }
                ops.push(BezierOp::Close);
            }
        }
    }
    let t = shape.transform;
    if !t.is_identity() {
        for op in &mut ops {
            *op = match *op {
                BezierOp::Move(p) => BezierOp::Move(t.apply(p)),
                BezierOp::Line(p) => BezierOp::Line(t.apply(p)),
                BezierOp::Cubic(c1, c2, to) => {
                    BezierOp::Cubic(t.apply(c1), t.apply(c2), t.apply(to))
                }
                BezierOp::Close => BezierOp::Close,
            };
        }
    }
    ops
}

fn push_ellipse_ops(ops: &mut Vec<BezierOp>, cx: f64, cy: f64, rx: f64, ry: f64) {
    let kx = rx * KAPPA;
    let ky = ry * KAPPA;
    ops.push(BezierOp::Move(Point { x: cx + rx, y: cy }));
    ops.push(BezierOp::Cubic(
        Point {
            x: cx + rx,
            y: cy + ky,
        },
        Point {
            x: cx + kx,
            y: cy + ry,
        },
        Point { x: cx, y: cy + ry },
    ));
    ops.push(BezierOp::Cubic(
        Point {
            x: cx - kx,
            y: cy + ry,
        },
        Point {
            x: cx - rx,
            y: cy + ky,
        },
        Point { x: cx - rx, y: cy },
    ));
    ops.push(BezierOp::Cubic(
        Point {
            x: cx - rx,
            y: cy - ky,
        },
        Point {
            x: cx - kx,
            y: cy - ry,
        },
        Point { x: cx, y: cy - ry },
    ));
    ops.push(BezierOp::Cubic(
        Point {
            x: cx + kx,
            y: cy - ry,
        },
        Point {
            x: cx + rx,
            y: cy - ky,
        },
        Point { x: cx + rx, y: cy },
    ));
    ops.push(BezierOp::Close);
}

fn export_to_pdf(document: &VectorDocument) -> Vec<u8> {
    let width = document.view_box.width.max(1.0);
    let height = document.view_box.height.max(1.0);
    let mut gstates: BTreeMap<(u16, u16), String> = BTreeMap::new();
    let mut stream = String::new();

    // Flip Y axis so SVG top-left coordinates map directly to PDF page space
    let _ = writeln!(
        stream,
        "q 1 0 0 -1 {:.4} {:.4} cm",
        -document.view_box.x,
        height + document.view_box.y
    );

    let mut shapes: Vec<&VectorShape> = document.shapes.iter().collect();
    shapes.sort_by_key(|shape| shape.z_index);

    for shape in shapes {
        let ops = geometry_to_ops(shape);
        if ops.is_empty() {
            continue;
        }
        let fill_rgb = parse_rgb_f64(&shape.fill.paint);
        let stroke_rgb = shape
            .stroke
            .as_ref()
            .and_then(|stroke| parse_rgb_f64(&stroke.paint));
        if fill_rgb.is_none() && stroke_rgb.is_none() {
            continue;
        }

        let fill_alpha = (shape.opacity * shape.fill.opacity).clamp(0.0, 1.0);
        let stroke_alpha = shape
            .stroke
            .as_ref()
            .map(|s| (shape.opacity * s.opacity).clamp(0.0, 1.0))
            .unwrap_or(1.0);

        let _ = writeln!(stream, "q");
        if fill_alpha < 0.999 || stroke_alpha < 0.999 {
            let key = (
                (fill_alpha * 1000.0).round() as u16,
                (stroke_alpha * 1000.0).round() as u16,
            );
            let next_idx = gstates.len() + 1;
            let gs_name = gstates
                .entry(key)
                .or_insert_with(|| format!("GS{next_idx}"))
                .clone();
            let _ = writeln!(stream, "/{gs_name} gs");
        }
        if let Some((r, g, b)) = fill_rgb {
            let _ = writeln!(stream, "{r:.4} {g:.4} {b:.4} rg");
        }
        if let (Some(stroke), Some((r, g, b))) = (&shape.stroke, stroke_rgb) {
            let _ = writeln!(stream, "{r:.4} {g:.4} {b:.4} RG");
            let _ = writeln!(stream, "{:.4} w", stroke.width.max(0.01));
            let cap = match stroke.line_cap {
                StrokeLineCap::Butt => 0,
                StrokeLineCap::Round => 1,
                StrokeLineCap::Square => 2,
            };
            let join = match stroke.line_join {
                StrokeLineJoin::Miter => 0,
                StrokeLineJoin::Round => 1,
                StrokeLineJoin::Bevel => 2,
            };
            let _ = writeln!(stream, "{cap} J {join} j");
            if !stroke.dash_array.is_empty() {
                let dashes = stroke
                    .dash_array
                    .iter()
                    .map(|v| format!("{v:.3}"))
                    .collect::<Vec<_>>()
                    .join(" ");
                let _ = writeln!(stream, "[{dashes}] {:.3} d", stroke.dash_offset);
            }
        }
        for op in ops {
            match op {
                BezierOp::Move(p) => {
                    let _ = writeln!(stream, "{:.4} {:.4} m", p.x, p.y);
                }
                BezierOp::Line(p) => {
                    let _ = writeln!(stream, "{:.4} {:.4} l", p.x, p.y);
                }
                BezierOp::Cubic(c1, c2, to) => {
                    let _ = writeln!(
                        stream,
                        "{:.4} {:.4} {:.4} {:.4} {:.4} {:.4} c",
                        c1.x, c1.y, c2.x, c2.y, to.x, to.y
                    );
                }
                BezierOp::Close => {
                    let _ = writeln!(stream, "h");
                }
            }
        }
        let paint_op = match (fill_rgb.is_some(), stroke_rgb.is_some(), shape.fill.rule) {
            (true, true, FillRule::EvenOdd) => "B*",
            (true, true, FillRule::NonZero) => "B",
            (true, false, FillRule::EvenOdd) => "f*",
            (true, false, FillRule::NonZero) => "f",
            (false, true, _) => "S",
            (false, false, _) => "n",
        };
        let _ = writeln!(stream, "{paint_op}");
        let _ = writeln!(stream, "Q");
    }
    let _ = writeln!(stream, "Q");

    let mut ext_gstate_dict = String::new();
    if !gstates.is_empty() {
        ext_gstate_dict.push_str("/ExtGState << ");
        for ((ca, stroke_ca), name) in &gstates {
            let _ = write!(
                ext_gstate_dict,
                "/{name} << /Type /ExtGState /ca {:.3} /CA {:.3} >> ",
                f64::from(*ca) / 1000.0,
                f64::from(*stroke_ca) / 1000.0
            );
        }
        ext_gstate_dict.push_str(">>");
    }

    let objects = vec![
        "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n".to_string(),
        "2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n".to_string(),
        format!(
            "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width:.4} {height:.4}] /Resources << {ext_gstate_dict} >> /Contents 4 0 R >>\nendobj\n"
        ),
        format!(
            "4 0 obj\n<< /Length {} >>\nstream\n{}endstream\nendobj\n",
            stream.len(),
            stream
        ),
    ];

    let mut pdf = Vec::new();
    pdf.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");
    let mut offsets = vec![0usize];
    for obj in &objects {
        offsets.push(pdf.len());
        pdf.extend_from_slice(obj.as_bytes());
    }
    let xref_offset = pdf.len();
    let _ = writeln!(String::new(), "xref");
    let mut trailer = format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for offset in offsets.iter().skip(1) {
        let _ = writeln!(trailer, "{offset:010} 00000 n ");
    }
    let _ = writeln!(
        trailer,
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF",
        objects.len() + 1
    );
    pdf.extend_from_slice(trailer.as_bytes());
    pdf
}

fn export_to_eps(document: &VectorDocument) -> String {
    let width = document.view_box.width.max(1.0);
    let height = document.view_box.height.max(1.0);
    let mut eps = String::new();
    let _ = writeln!(eps, "%!PS-Adobe-3.0 EPSF-3.0");
    let _ = writeln!(eps, "%%Creator: VectorLab");
    let _ = writeln!(
        eps,
        "%%BoundingBox: 0 0 {} {}",
        width.ceil() as i64,
        height.ceil() as i64
    );
    let _ = writeln!(eps, "%%HiResBoundingBox: 0 0 {width:.4} {height:.4}");
    let _ = writeln!(eps, "%%EndComments");
    let _ = writeln!(eps, "gsave");
    let _ = writeln!(
        eps,
        "{:.4} {:.4} translate 1 -1 scale",
        -document.view_box.x,
        height + document.view_box.y
    );

    let mut shapes: Vec<&VectorShape> = document.shapes.iter().collect();
    shapes.sort_by_key(|shape| shape.z_index);

    for shape in shapes {
        let ops = geometry_to_ops(shape);
        if ops.is_empty() {
            continue;
        }
        let fill_rgb = parse_rgb_f64(&shape.fill.paint);
        let stroke_rgb = shape
            .stroke
            .as_ref()
            .and_then(|stroke| parse_rgb_f64(&stroke.paint));
        if fill_rgb.is_none() && stroke_rgb.is_none() {
            continue;
        }
        let _ = writeln!(eps, "gsave newpath");
        for op in &ops {
            match *op {
                BezierOp::Move(p) => {
                    let _ = writeln!(eps, "{:.4} {:.4} moveto", p.x, p.y);
                }
                BezierOp::Line(p) => {
                    let _ = writeln!(eps, "{:.4} {:.4} lineto", p.x, p.y);
                }
                BezierOp::Cubic(c1, c2, to) => {
                    let _ = writeln!(
                        eps,
                        "{:.4} {:.4} {:.4} {:.4} {:.4} {:.4} curveto",
                        c1.x, c1.y, c2.x, c2.y, to.x, to.y
                    );
                }
                BezierOp::Close => {
                    let _ = writeln!(eps, "closepath");
                }
            }
        }
        if let Some((r, g, b)) = fill_rgb {
            if stroke_rgb.is_some() {
                let _ = writeln!(eps, "gsave");
            }
            let _ = writeln!(eps, "{r:.4} {g:.4} {b:.4} setrgbcolor");
            let _ = writeln!(
                eps,
                "{}",
                if shape.fill.rule == FillRule::EvenOdd {
                    "eofill"
                } else {
                    "fill"
                }
            );
            if stroke_rgb.is_some() {
                let _ = writeln!(eps, "grestore");
            }
        }
        if let (Some(stroke), Some((r, g, b))) = (&shape.stroke, stroke_rgb) {
            let _ = writeln!(eps, "{r:.4} {g:.4} {b:.4} setrgbcolor");
            let _ = writeln!(eps, "{:.4} setlinewidth", stroke.width.max(0.01));
            let cap = match stroke.line_cap {
                StrokeLineCap::Butt => 0,
                StrokeLineCap::Round => 1,
                StrokeLineCap::Square => 2,
            };
            let join = match stroke.line_join {
                StrokeLineJoin::Miter => 0,
                StrokeLineJoin::Round => 1,
                StrokeLineJoin::Bevel => 2,
            };
            let _ = writeln!(eps, "{cap} setlinecap {join} setlinejoin stroke");
        }
        let _ = writeln!(eps, "grestore");
    }
    let _ = writeln!(eps, "grestore");
    let _ = writeln!(eps, "%%EOF");
    eps
}

fn flatten_cubic(p0: Point, p1: Point, p2: Point, p3: Point, out: &mut Vec<Point>) {
    let steps = 12usize;
    for i in 1..=steps {
        let t = i as f64 / steps as f64;
        let mt = 1.0 - t;
        let x = mt * mt * mt * p0.x
            + 3.0 * mt * mt * t * p1.x
            + 3.0 * mt * t * t * p2.x
            + t * t * t * p3.x;
        let y = mt * mt * mt * p0.y
            + 3.0 * mt * mt * t * p1.y
            + 3.0 * mt * t * t * p2.y
            + t * t * t * p3.y;
        out.push(Point { x, y });
    }
}

fn export_to_dxf(document: &VectorDocument) -> String {
    let height = document.view_box.height.max(1.0);
    let flip_y = |p: Point| Point {
        x: p.x - document.view_box.x,
        y: height - (p.y - document.view_box.y),
    };
    let mut dxf = String::new();
    let _ = writeln!(
        dxf,
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n0\nENDSEC"
    );
    let _ = writeln!(dxf, "0\nSECTION\n2\nENTITIES");

    let mut shapes: Vec<&VectorShape> = document.shapes.iter().collect();
    shapes.sort_by_key(|shape| shape.z_index);

    for shape in shapes {
        let rgb = parse_rgb_f64(&shape.fill.paint)
            .or_else(|| shape.stroke.as_ref().and_then(|s| parse_rgb_f64(&s.paint)))
            .unwrap_or((0.0, 0.0, 0.0));
        let true_color = (((rgb.0 * 255.0).round() as u32) << 16)
            | (((rgb.1 * 255.0).round() as u32) << 8)
            | ((rgb.2 * 255.0).round() as u32);

        if let Geometry::Circle { cx, cy, radius } = shape.geometry {
            if shape.transform.is_identity() {
                let center = flip_y(Point { x: cx, y: cy });
                let _ = writeln!(
                    dxf,
                    "0\nCIRCLE\n8\n0\n420\n{true_color}\n10\n{:.4}\n20\n{:.4}\n40\n{:.4}",
                    center.x, center.y, radius
                );
                continue;
            }
        }
        if let Geometry::Line { from, to } = shape.geometry {
            let p1 = flip_y(shape.transform.apply(from));
            let p2 = flip_y(shape.transform.apply(to));
            let _ = writeln!(
                dxf,
                "0\nLINE\n8\n0\n420\n{true_color}\n10\n{:.4}\n20\n{:.4}\n11\n{:.4}\n21\n{:.4}",
                p1.x, p1.y, p2.x, p2.y
            );
            continue;
        }

        let ops = geometry_to_ops(shape);
        let mut current = Point { x: 0.0, y: 0.0 };
        let mut poly: Vec<Point> = Vec::new();
        let emit_poly = |buf: &mut String, pts: &[Point], closed: bool| {
            if pts.len() < 2 {
                return;
            }
            let _ = writeln!(
                buf,
                "0\nLWPOLYLINE\n8\n0\n420\n{true_color}\n90\n{}\n70\n{}",
                pts.len(),
                if closed { 1 } else { 0 }
            );
            for pt in pts {
                let p = flip_y(*pt);
                let _ = writeln!(buf, "10\n{:.4}\n20\n{:.4}", p.x, p.y);
            }
        };

        for op in ops {
            match op {
                BezierOp::Move(p) => {
                    if poly.len() >= 2 {
                        emit_poly(&mut dxf, &poly, false);
                    }
                    poly.clear();
                    poly.push(p);
                    current = p;
                }
                BezierOp::Line(p) => {
                    poly.push(p);
                    current = p;
                }
                BezierOp::Cubic(c1, c2, to) => {
                    flatten_cubic(current, c1, c2, to, &mut poly);
                    current = to;
                }
                BezierOp::Close => {
                    emit_poly(&mut dxf, &poly, true);
                    poly.clear();
                }
            }
        }
        if poly.len() >= 2 {
            emit_poly(&mut dxf, &poly, false);
        }
    }

    let _ = writeln!(dxf, "0\nENDSEC\n0\nEOF");
    dxf
}

#[cfg(test)]
mod tests {
    use super::{export_vector_bytes, ExportFormat};

    const SAMPLE_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
  <circle id="c1" cx="50" cy="50" r="30" fill="#1e64dc" fill-opacity="0.8"/>
  <rect id="r1" x="10" y="10" width="20" height="20" rx="4" ry="4" fill="#ef4444" stroke="#111111" stroke-width="2"/>
  <path id="p1" d="M10 80 C 30 60 70 60 90 80" fill="none" stroke="#10b981" stroke-width="3" stroke-linecap="round"/>
</svg>"##;

    #[test]
    fn exports_valid_pdf_eps_and_dxf_documents() {
        let pdf = export_vector_bytes(SAMPLE_SVG, ExportFormat::Pdf).unwrap();
        let pdf_text = String::from_utf8_lossy(&pdf);
        assert!(pdf_text.starts_with("%PDF-1.4"));
        assert!(pdf_text.contains("/ExtGState"));
        assert!(pdf_text.contains("xref"));
        assert!(pdf_text.trim_end().ends_with("%%EOF"));

        let eps = export_vector_bytes(SAMPLE_SVG, ExportFormat::Eps).unwrap();
        let eps_text = String::from_utf8(eps).unwrap();
        assert!(eps_text.starts_with("%!PS-Adobe-3.0 EPSF-3.0"));
        assert!(eps_text.contains("curveto"));
        assert!(eps_text.trim_end().ends_with("%%EOF"));

        let dxf = export_vector_bytes(SAMPLE_SVG, ExportFormat::Dxf).unwrap();
        let dxf_text = String::from_utf8(dxf).unwrap();
        assert!(dxf_text.contains("SECTION"));
        assert!(dxf_text.contains("CIRCLE"));
        assert!(dxf_text.contains("LWPOLYLINE"));
        assert!(dxf_text.trim_end().ends_with("EOF"));
    }
}
