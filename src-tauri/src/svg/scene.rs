use std::{
    collections::{BTreeMap, HashSet},
    str::FromStr,
};

use svgtypes::{
    NumberListParser, PathParser, PathSegment, PointsParser, TransformListParser,
    TransformListToken,
};

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewBox {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub e: f64,
    pub f: f64,
}

impl Transform {
    pub const IDENTITY: Self = Self {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        e: 0.0,
        f: 0.0,
    };

    pub fn then(self, rhs: Self) -> Self {
        Self {
            a: self.a * rhs.a + self.c * rhs.b,
            b: self.b * rhs.a + self.d * rhs.b,
            c: self.a * rhs.c + self.c * rhs.d,
            d: self.b * rhs.c + self.d * rhs.d,
            e: self.a * rhs.e + self.c * rhs.f + self.e,
            f: self.b * rhs.e + self.d * rhs.f + self.f,
        }
    }

    pub fn is_identity(self) -> bool {
        [self.a - 1.0, self.b, self.c, self.d - 1.0, self.e, self.f]
            .into_iter()
            .all(|value| value.abs() < 1e-12)
    }

    pub fn apply(self, point: Point) -> Point {
        Point {
            x: self.a * point.x + self.c * point.y + self.e,
            y: self.b * point.x + self.d * point.y + self.f,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct GradientStop {
    /// Stop offset in ten-thousandths (0..=10_000 -> 0.0..=1.0).
    pub offset_bp: u16,
    pub color: String,
    /// Stop opacity in ten-thousandths (0..=10_000 -> 0.0..=1.0).
    pub opacity_bp: u16,
}

impl GradientStop {
    pub fn new(offset: f64, color: impl Into<String>, opacity: f64) -> Self {
        Self {
            offset_bp: (offset.clamp(0.0, 1.0) * 10_000.0).round() as u16,
            color: color.into(),
            opacity_bp: (opacity.clamp(0.0, 1.0) * 10_000.0).round() as u16,
        }
    }

    pub fn offset(&self) -> f64 {
        f64::from(self.offset_bp) / 10_000.0
    }

    pub fn opacity(&self) -> f64 {
        f64::from(self.opacity_bp) / 10_000.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LinearGradientPaint {
    pub x1_centi: i32,
    pub y1_centi: i32,
    pub x2_centi: i32,
    pub y2_centi: i32,
    pub stops: Vec<GradientStop>,
}

impl LinearGradientPaint {
    pub fn new(x1: f64, y1: f64, x2: f64, y2: f64, stops: Vec<GradientStop>) -> Self {
        Self {
            x1_centi: (x1 * 100.0).round() as i32,
            y1_centi: (y1 * 100.0).round() as i32,
            x2_centi: (x2 * 100.0).round() as i32,
            y2_centi: (y2 * 100.0).round() as i32,
            stops,
        }
    }

    pub fn x1(&self) -> f64 {
        f64::from(self.x1_centi) / 100.0
    }
    pub fn y1(&self) -> f64 {
        f64::from(self.y1_centi) / 100.0
    }
    pub fn x2(&self) -> f64 {
        f64::from(self.x2_centi) / 100.0
    }
    pub fn y2(&self) -> f64 {
        f64::from(self.y2_centi) / 100.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RadialGradientPaint {
    pub cx_centi: i32,
    pub cy_centi: i32,
    pub r_centi: i32,
    pub stops: Vec<GradientStop>,
}

impl RadialGradientPaint {
    pub fn new(cx: f64, cy: f64, r: f64, stops: Vec<GradientStop>) -> Self {
        Self {
            cx_centi: (cx * 100.0).round() as i32,
            cy_centi: (cy * 100.0).round() as i32,
            r_centi: (r.max(0.01) * 100.0).round() as i32,
            stops,
        }
    }

    pub fn cx(&self) -> f64 {
        f64::from(self.cx_centi) / 100.0
    }
    pub fn cy(&self) -> f64 {
        f64::from(self.cy_centi) / 100.0
    }
    pub fn r(&self) -> f64 {
        f64::from(self.r_centi) / 100.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Paint {
    None,
    Color(String),
    LinearGradient(LinearGradientPaint),
    RadialGradient(RadialGradientPaint),
}

impl Paint {
    fn parse_with_defs(value: &str, defs: &BTreeMap<String, Paint>) -> Result<Self, String> {
        let value = value.trim();
        if value.eq_ignore_ascii_case("none") {
            Ok(Self::None)
        } else if let Some(id) = parse_url_ref(value) {
            defs.get(id)
                .cloned()
                .ok_or_else(|| format!("Unknown SVG paint server reference '#{id}'"))
        } else if value.starts_with("url(") {
            Err("Unsupported SVG paint server reference".into())
        } else {
            Ok(Self::Color(value.to_owned()))
        }
    }

    pub fn representative_color(&self) -> Option<&str> {
        match self {
            Self::None => None,
            Self::Color(value) => Some(value.as_str()),
            Self::LinearGradient(grad) => grad
                .stops
                .get(grad.stops.len() / 2)
                .or_else(|| grad.stops.first())
                .map(|stop| stop.color.as_str()),
            Self::RadialGradient(grad) => grad.stops.first().map(|stop| stop.color.as_str()),
        }
    }
}

fn parse_url_ref(value: &str) -> Option<&str> {
    let inner = value.strip_prefix("url(")?.strip_suffix(')')?.trim();
    let trimmed = inner.trim_matches('"').trim_matches('\'').trim();
    trimmed.strip_prefix('#')
}

#[derive(Clone, Debug, PartialEq)]
pub struct Fill {
    pub paint: Paint,
    pub opacity: f64,
    pub rule: FillRule,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FillRule {
    #[default]
    NonZero,
    EvenOdd,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stroke {
    pub paint: Paint,
    pub width: f64,
    pub opacity: f64,
    pub line_cap: StrokeLineCap,
    pub line_join: StrokeLineJoin,
    pub miter_limit: f64,
    pub dash_array: Vec<f64>,
    pub dash_offset: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum StrokeLineCap {
    #[default]
    Butt,
    Round,
    Square,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum StrokeLineJoin {
    #[default]
    Miter,
    Round,
    Bevel,
}

impl Stroke {
    pub fn solid(paint: Paint, width: f64) -> Self {
        Self {
            paint,
            width,
            opacity: 1.0,
            line_cap: StrokeLineCap::Butt,
            line_join: StrokeLineJoin::Miter,
            miter_limit: 4.0,
            dash_array: Vec::new(),
            dash_offset: 0.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum PathCommand {
    MoveTo(Point),
    LineTo(Point),
    CubicBezier {
        control1: Point,
        control2: Point,
        to: Point,
    },
    QuadraticBezier {
        control: Point,
        to: Point,
    },
    Arc {
        rx: f64,
        ry: f64,
        x_axis_rotation: f64,
        large_arc: bool,
        sweep: bool,
        to: Point,
    },
    ClosePath,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PathGeometry {
    pub commands: Vec<PathCommand>,
}

impl PathGeometry {
    /// Anchor nodes are path endpoints. Move, line, curve, and arc endpoints count;
    /// ClosePath is structural and does not add another node.
    pub fn node_count(&self) -> usize {
        self.commands
            .iter()
            .filter(|command| !matches!(command, PathCommand::ClosePath))
            .count()
    }

    pub fn to_path_data(&self, precision: usize) -> String {
        serialize_path(self, precision)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Geometry {
    Path(PathGeometry),
    Circle {
        cx: f64,
        cy: f64,
        radius: f64,
    },
    Ellipse {
        cx: f64,
        cy: f64,
        rx: f64,
        ry: f64,
    },
    Rect {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    },
    RoundedRect {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        rx: f64,
        ry: f64,
    },
    Line {
        from: Point,
        to: Point,
    },
    Polyline {
        points: Vec<Point>,
    },
    Polygon {
        points: Vec<Point>,
    },
}

impl Geometry {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Path(_) => "Path",
            Self::Circle { .. } => "Circle",
            Self::Ellipse { .. } => "Ellipse",
            Self::Rect { .. } => "Rect",
            Self::RoundedRect { .. } => "RoundedRect",
            Self::Line { .. } => "Line",
            Self::Polyline { .. } => "Polyline",
            Self::Polygon { .. } => "Polygon",
        }
    }

    pub fn node_count(&self) -> usize {
        match self {
            Self::Path(path) => path.node_count(),
            Self::Circle { .. } | Self::Ellipse { .. } => 0,
            Self::Rect { .. } | Self::RoundedRect { .. } => 4,
            Self::Line { .. } => 2,
            Self::Polyline { points } | Self::Polygon { points } => points.len(),
        }
    }

    pub fn path_command_count(&self) -> usize {
        match self {
            Self::Path(path) => path.commands.len(),
            _ => 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShapeMetadata {
    pub source: String,
    pub confidence: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VectorShape {
    pub id: String,
    pub geometry: Geometry,
    pub fill: Fill,
    pub stroke: Option<Stroke>,
    pub opacity: f64,
    pub transform: Transform,
    pub z_index: usize,
    pub metadata: ShapeMetadata,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VectorDocument {
    pub width: f64,
    pub height: f64,
    pub view_box: ViewBox,
    pub shapes: Vec<VectorShape>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SceneStatistics {
    pub shape_count: usize,
    pub node_count: usize,
    pub color_count: usize,
    pub path_command_count: usize,
    pub fill_count: usize,
    pub stroke_count: usize,
    pub has_opacity: bool,
    pub primitive_types: BTreeMap<String, usize>,
}

#[derive(Clone, Copy, Debug)]
pub struct SvgSerializationOptions {
    pub precision: usize,
    pub pretty: bool,
}

impl Default for SvgSerializationOptions {
    fn default() -> Self {
        Self {
            precision: 6,
            pretty: true,
        }
    }
}

#[derive(Clone)]
struct StyleState {
    fill: Fill,
    stroke: Option<Stroke>,
    opacity: f64,
}

impl Default for StyleState {
    fn default() -> Self {
        Self {
            fill: Fill {
                paint: Paint::Color("#000000".into()),
                opacity: 1.0,
                rule: FillRule::NonZero,
            },
            stroke: None,
            opacity: 1.0,
        }
    }
}

impl VectorDocument {
    pub fn from_svg(svg: &str) -> Result<Self, String> {
        crate::svg::validation::validate_svg(svg)?;
        let xml =
            roxmltree::Document::parse(svg).map_err(|error| format!("Invalid SVG XML: {error}"))?;
        let root = xml.root_element();
        let view_box = parse_view_box(root.attribute("viewBox"))?;
        let width = parse_length(root.attribute("width"))
            .or_else(|| view_box.map(|value| value.width))
            .ok_or("SVG width is missing")?;
        let height = parse_length(root.attribute("height"))
            .or_else(|| view_box.map(|value| value.height))
            .ok_or("SVG height is missing")?;
        let view_box = view_box.unwrap_or(ViewBox {
            x: 0.0,
            y: 0.0,
            width,
            height,
        });
        if width <= 0.0 || height <= 0.0 || view_box.width <= 0.0 || view_box.height <= 0.0 {
            return Err("SVG dimensions must be positive".into());
        }

        let defs = parse_gradient_defs(root, view_box)?;
        let mut shapes = Vec::new();
        let mut next_id = 1usize;
        for child in root.children().filter(|node| node.is_element()) {
            parse_node(
                child,
                Transform::IDENTITY,
                &StyleState::default(),
                &defs,
                &mut shapes,
                &mut next_id,
            )?;
        }
        if shapes.is_empty() {
            return Err("SVG scene contains no supported vector shapes".into());
        }
        Ok(Self {
            width,
            height,
            view_box,
            shapes,
        })
    }

    pub fn statistics(&self) -> SceneStatistics {
        let mut colors = HashSet::new();
        let mut primitive_types = BTreeMap::new();
        for shape in &self.shapes {
            collect_paint_colors(&shape.fill.paint, &mut colors);
            if let Some(stroke) = &shape.stroke {
                collect_paint_colors(&stroke.paint, &mut colors);
            }
            *primitive_types
                .entry(shape.geometry.kind().to_owned())
                .or_insert(0) += 1;
        }
        SceneStatistics {
            shape_count: self.shapes.len(),
            node_count: self
                .shapes
                .iter()
                .map(|shape| shape.geometry.node_count())
                .sum(),
            color_count: colors.len(),
            path_command_count: self
                .shapes
                .iter()
                .map(|shape| shape.geometry.path_command_count())
                .sum(),
            fill_count: self
                .shapes
                .iter()
                .filter(|shape| shape.fill.paint != Paint::None)
                .count(),
            stroke_count: self
                .shapes
                .iter()
                .filter(|shape| shape.stroke.is_some())
                .count(),
            has_opacity: self.shapes.iter().any(|shape| {
                shape.opacity < 1.0 - 1e-12
                    || shape.fill.opacity < 1.0 - 1e-12
                    || shape
                        .stroke
                        .as_ref()
                        .is_some_and(|stroke| stroke.opacity < 1.0 - 1e-12)
            }),
            primitive_types,
        }
    }

    pub fn to_svg(&self, options: SvgSerializationOptions) -> String {
        let newline = if options.pretty { "\n" } else { "" };
        let indent = if options.pretty { "  " } else { "" };
        let mut output = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"{} {} {} {}\">{}",
            number(self.width, options.precision), number(self.height, options.precision),
            number(self.view_box.x, options.precision), number(self.view_box.y, options.precision),
            number(self.view_box.width, options.precision), number(self.view_box.height, options.precision), newline
        );
        let mut shapes: Vec<&VectorShape> = self.shapes.iter().collect();
        shapes.sort_by_key(|shape| shape.z_index);

        let mut gradient_ids: std::collections::HashMap<Paint, String> =
            std::collections::HashMap::new();
        let mut ordered_gradients: Vec<(String, Paint)> = Vec::new();
        for shape in &shapes {
            register_gradient_paint(&shape.fill.paint, &mut gradient_ids, &mut ordered_gradients);
            if let Some(stroke) = &shape.stroke {
                register_gradient_paint(&stroke.paint, &mut gradient_ids, &mut ordered_gradients);
            }
        }
        if !ordered_gradients.is_empty() {
            output.push_str(indent);
            output.push_str("<defs>");
            output.push_str(newline);
            for (id, paint) in &ordered_gradients {
                output.push_str(indent);
                output.push_str(indent);
                output.push_str(&serialize_gradient_def(id, paint, options.precision));
                output.push_str(newline);
            }
            output.push_str(indent);
            output.push_str("</defs>");
            output.push_str(newline);
        }

        for shape in shapes {
            output.push_str(indent);
            output.push_str(&serialize_shape(shape, &gradient_ids, options.precision));
            output.push_str(newline);
        }
        output.push_str("</svg>");
        output
    }
}

fn collect_paint_colors(paint: &Paint, colors: &mut HashSet<String>) {
    match paint {
        Paint::None => {}
        Paint::Color(color) => {
            colors.insert(color.to_ascii_lowercase());
        }
        Paint::LinearGradient(grad) => {
            for stop in &grad.stops {
                colors.insert(stop.color.to_ascii_lowercase());
            }
        }
        Paint::RadialGradient(grad) => {
            for stop in &grad.stops {
                colors.insert(stop.color.to_ascii_lowercase());
            }
        }
    }
}

fn register_gradient_paint(
    paint: &Paint,
    gradient_ids: &mut std::collections::HashMap<Paint, String>,
    ordered: &mut Vec<(String, Paint)>,
) {
    if matches!(paint, Paint::LinearGradient(_) | Paint::RadialGradient(_))
        && !gradient_ids.contains_key(paint)
    {
        let id = format!("grad-{}", ordered.len() + 1);
        gradient_ids.insert(paint.clone(), id.clone());
        ordered.push((id, paint.clone()));
    }
}

fn parse_gradient_coord(
    node: roxmltree::Node<'_, '_>,
    attr: &str,
    default: f64,
    reference_span: f64,
    user_space: bool,
) -> Result<f64, String> {
    let Some(raw) = node.attribute(attr) else {
        return Ok(default);
    };
    let trimmed = raw.trim();
    if let Some(pct) = trimmed.strip_suffix('%') {
        let ratio = parse_number(pct)? / 100.0;
        Ok(ratio * reference_span)
    } else {
        let value = parse_number(trimmed)?;
        if !user_space && value >= 0.0 && value <= 1.0 {
            Ok(value * reference_span)
        } else {
            Ok(value)
        }
    }
}

fn parse_gradient_stops(node: roxmltree::Node<'_, '_>) -> Result<Vec<GradientStop>, String> {
    let mut stops = Vec::new();
    for child in node
        .children()
        .filter(|child| child.is_element() && child.tag_name().name() == "stop")
    {
        let raw_offset = child.attribute("offset").unwrap_or("0").trim();
        let offset = if let Some(pct) = raw_offset.strip_suffix('%') {
            parse_number(pct)? / 100.0
        } else {
            parse_number(raw_offset)?
        };
        let color = property(child, "stop-color")
            .unwrap_or("#000000")
            .trim()
            .to_owned();
        let opacity = match property(child, "stop-opacity") {
            Some(val) => parse_unit(val)?,
            None => 1.0,
        };
        stops.push(GradientStop::new(offset, color, opacity));
    }
    if stops.is_empty() {
        return Err("Gradient definition has no <stop> elements".into());
    }
    Ok(stops)
}

fn parse_gradient_defs(
    root: roxmltree::Node<'_, '_>,
    view_box: ViewBox,
) -> Result<BTreeMap<String, Paint>, String> {
    let mut defs = BTreeMap::new();
    for node in root.descendants().filter(|node| node.is_element()) {
        let tag = node.tag_name().name();
        if tag != "linearGradient" && tag != "radialGradient" {
            continue;
        }
        let Some(id) = node.attribute("id").filter(|id| !id.is_empty()) else {
            continue;
        };
        let user_space = node
            .attribute("gradientUnits")
            .map(|u| u.trim() == "userSpaceOnUse")
            .unwrap_or(false);
        let stops = parse_gradient_stops(node)?;
        let paint = if tag == "linearGradient" {
            let x1 = parse_gradient_coord(node, "x1", 0.0, view_box.width, user_space)?;
            let y1 = parse_gradient_coord(node, "y1", 0.0, view_box.height, user_space)?;
            let x2 = parse_gradient_coord(node, "x2", view_box.width, view_box.width, user_space)?;
            let y2 = parse_gradient_coord(node, "y2", 0.0, view_box.height, user_space)?;
            Paint::LinearGradient(LinearGradientPaint::new(x1, y1, x2, y2, stops))
        } else {
            let span = view_box.width.max(view_box.height);
            let cx =
                parse_gradient_coord(node, "cx", view_box.width * 0.5, view_box.width, user_space)?;
            let cy = parse_gradient_coord(
                node,
                "cy",
                view_box.height * 0.5,
                view_box.height,
                user_space,
            )?;
            let r = parse_gradient_coord(node, "r", span * 0.5, span, user_space)?;
            Paint::RadialGradient(RadialGradientPaint::new(cx, cy, r, stops))
        };
        defs.insert(id.to_owned(), paint);
    }
    Ok(defs)
}

fn serialize_gradient_def(id: &str, paint: &Paint, precision: usize) -> String {
    let serialize_stops = |stops: &[GradientStop]| -> String {
        stops
            .iter()
            .map(|stop| {
                let mut attrs = format!(
                    "offset=\"{}%\" stop-color=\"{}\"",
                    number(stop.offset() * 100.0, 2),
                    escape(&stop.color)
                );
                if stop.opacity_bp < 10_000 {
                    attrs.push_str(&format!(
                        " stop-opacity=\"{}\"",
                        number(stop.opacity(), precision)
                    ));
                }
                format!("<stop {attrs}/>")
            })
            .collect::<Vec<_>>()
            .join("")
    };
    match paint {
        Paint::LinearGradient(grad) => format!(
            "<linearGradient id=\"{}\" gradientUnits=\"userSpaceOnUse\" x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\">{}</linearGradient>",
            escape(id),
            number(grad.x1(), precision),
            number(grad.y1(), precision),
            number(grad.x2(), precision),
            number(grad.y2(), precision),
            serialize_stops(&grad.stops)
        ),
        Paint::RadialGradient(grad) => format!(
            "<radialGradient id=\"{}\" gradientUnits=\"userSpaceOnUse\" cx=\"{}\" cy=\"{}\" r=\"{}\">{}</radialGradient>",
            escape(id),
            number(grad.cx(), precision),
            number(grad.cy(), precision),
            number(grad.r(), precision),
            serialize_stops(&grad.stops)
        ),
        _ => String::new(),
    }
}

fn parse_node(
    node: roxmltree::Node<'_, '_>,
    parent_transform: Transform,
    parent_style: &StyleState,
    defs: &BTreeMap<String, Paint>,
    shapes: &mut Vec<VectorShape>,
    next_id: &mut usize,
) -> Result<(), String> {
    let local_transform = parse_transform(node.attribute("transform"))?;
    let transform = parent_transform.then(local_transform);
    let style = derive_style(node, parent_style, defs)?;
    let name = node.tag_name().name();
    if matches!(name, "g" | "svg" | "a") {
        for child in node.children().filter(|child| child.is_element()) {
            parse_node(child, transform, &style, defs, shapes, next_id)?;
        }
        return Ok(());
    }
    let geometry = match name {
        "path" => {
            let d = required(node, "d")?;
            if d.trim().is_empty() {
                None
            } else {
                match parse_path(d) {
                    Ok(geom) => Some(Geometry::Path(geom)),
                    Err(err) if err == "Path contains no commands" => None,
                    Err(err) => return Err(err),
                }
            }
        }
        "circle" => Some(Geometry::Circle {
            cx: attr_f64(node, "cx", 0.0)?,
            cy: attr_f64(node, "cy", 0.0)?,
            radius: attr_f64(node, "r", 0.0)?,
        }),
        "ellipse" => Some(Geometry::Ellipse {
            cx: attr_f64(node, "cx", 0.0)?,
            cy: attr_f64(node, "cy", 0.0)?,
            rx: attr_f64(node, "rx", 0.0)?,
            ry: attr_f64(node, "ry", 0.0)?,
        }),
        "rect" => {
            let x = attr_f64(node, "x", 0.0)?;
            let y = attr_f64(node, "y", 0.0)?;
            let width = attr_f64(node, "width", 0.0)?;
            let height = attr_f64(node, "height", 0.0)?;
            let rx = attr_f64(node, "rx", 0.0)?;
            let ry = attr_f64(node, "ry", rx)?;
            Some(if rx > 0.0 || ry > 0.0 {
                Geometry::RoundedRect {
                    x,
                    y,
                    width,
                    height,
                    rx,
                    ry,
                }
            } else {
                Geometry::Rect {
                    x,
                    y,
                    width,
                    height,
                }
            })
        }
        "line" => Some(Geometry::Line {
            from: Point {
                x: attr_f64(node, "x1", 0.0)?,
                y: attr_f64(node, "y1", 0.0)?,
            },
            to: Point {
                x: attr_f64(node, "x2", 0.0)?,
                y: attr_f64(node, "y2", 0.0)?,
            },
        }),
        "polyline" => Some(Geometry::Polyline {
            points: parse_points(required(node, "points")?)?,
        }),
        "polygon" => Some(Geometry::Polygon {
            points: parse_points(required(node, "points")?)?,
        }),
        "defs" | "title" | "desc" | "metadata" => None,
        other => return Err(format!("Unsupported SVG scene element <{other}>")),
    };

    if let Some(geometry) = geometry {
        let id = node
            .attribute("id")
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("shape-{next_id}"));
        shapes.push(VectorShape {
            id,
            geometry,
            fill: style.fill.clone(),
            stroke: style.stroke.clone(),
            opacity: style.opacity,
            transform,
            z_index: shapes.len(),
            metadata: ShapeMetadata {
                source: "svg".into(),
                confidence: None,
            },
        });
        *next_id += 1;
    }
    Ok(())
}

fn derive_style(
    node: roxmltree::Node<'_, '_>,
    parent: &StyleState,
    defs: &BTreeMap<String, Paint>,
) -> Result<StyleState, String> {
    let mut style = parent.clone();
    if let Some(value) = property(node, "fill") {
        style.fill.paint = Paint::parse_with_defs(value, defs)?;
    }
    if let Some(value) = property(node, "fill-opacity") {
        style.fill.opacity = parse_unit(value)?;
    }
    if let Some(value) = property(node, "fill-rule") {
        style.fill.rule = match value.trim().to_ascii_lowercase().as_str() {
            "nonzero" => FillRule::NonZero,
            "evenodd" => FillRule::EvenOdd,
            _ => return Err(format!("Unsupported fill-rule {value}")),
        };
    }
    if let Some(value) = property(node, "stroke") {
        let paint = Paint::parse_with_defs(value, defs)?;
        style.stroke = if paint == Paint::None {
            None
        } else {
            Some(if let Some(mut stroke) = style.stroke.clone() {
                stroke.paint = paint;
                stroke
            } else {
                Stroke::solid(paint, 1.0)
            })
        };
    }
    if let Some(value) = property(node, "stroke-width") {
        let width = parse_number(value)?;
        if let Some(stroke) = &mut style.stroke {
            stroke.width = width;
        }
    }
    if let Some(value) = property(node, "stroke-opacity") {
        let opacity = parse_unit(value)?;
        if let Some(stroke) = &mut style.stroke {
            stroke.opacity = opacity;
        }
    }
    if let Some(value) = property(node, "stroke-linecap") {
        if let Some(stroke) = &mut style.stroke {
            stroke.line_cap = match value.trim().to_ascii_lowercase().as_str() {
                "butt" => StrokeLineCap::Butt,
                "round" => StrokeLineCap::Round,
                "square" => StrokeLineCap::Square,
                _ => return Err(format!("Unsupported stroke-linecap {value}")),
            };
        }
    }
    if let Some(value) = property(node, "stroke-linejoin") {
        if let Some(stroke) = &mut style.stroke {
            stroke.line_join = match value.trim().to_ascii_lowercase().as_str() {
                "miter" => StrokeLineJoin::Miter,
                "round" => StrokeLineJoin::Round,
                "bevel" => StrokeLineJoin::Bevel,
                _ => return Err(format!("Unsupported stroke-linejoin {value}")),
            };
        }
    }
    if let Some(value) = property(node, "stroke-miterlimit") {
        if let Some(stroke) = &mut style.stroke {
            stroke.miter_limit = parse_number(value)?.max(1.0);
        }
    }
    if let Some(value) = property(node, "stroke-dasharray") {
        if let Some(stroke) = &mut style.stroke {
            stroke.dash_array = if value.trim().eq_ignore_ascii_case("none") {
                Vec::new()
            } else {
                NumberListParser::from(value)
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|error| format!("Invalid stroke-dasharray: {error}"))?
            };
        }
    }
    if let Some(value) = property(node, "stroke-dashoffset") {
        if let Some(stroke) = &mut style.stroke {
            stroke.dash_offset = parse_number(value)?;
        }
    }
    if let Some(value) = property(node, "opacity") {
        style.opacity *= parse_unit(value)?;
    }
    Ok(style)
}

fn property<'a>(node: roxmltree::Node<'a, 'a>, name: &str) -> Option<&'a str> {
    if let Some(style) = node.attribute("style") {
        if let Some((_, value)) = style
            .split(';')
            .filter_map(|entry| entry.split_once(':'))
            .find(|(key, _)| key.trim() == name)
        {
            return Some(value.trim());
        }
    }
    node.attribute(name)
}

fn parse_path(data: &str) -> Result<PathGeometry, String> {
    let mut commands = Vec::new();
    let mut current = Point { x: 0.0, y: 0.0 };
    let mut subpath_start = current;
    let mut cubic_control: Option<Point> = None;
    let mut quadratic_control: Option<Point> = None;
    for segment in PathParser::from(data) {
        let segment = segment.map_err(|error| format!("Invalid path data: {error}"))?;
        match segment {
            PathSegment::MoveTo { abs, x, y } => {
                current = point(abs, current, x, y);
                subpath_start = current;
                commands.push(PathCommand::MoveTo(current));
                cubic_control = None;
                quadratic_control = None;
            }
            PathSegment::LineTo { abs, x, y } => {
                current = point(abs, current, x, y);
                commands.push(PathCommand::LineTo(current));
                cubic_control = None;
                quadratic_control = None;
            }
            PathSegment::HorizontalLineTo { abs, x } => {
                current.x = if abs { x } else { current.x + x };
                commands.push(PathCommand::LineTo(current));
                cubic_control = None;
                quadratic_control = None;
            }
            PathSegment::VerticalLineTo { abs, y } => {
                current.y = if abs { y } else { current.y + y };
                commands.push(PathCommand::LineTo(current));
                cubic_control = None;
                quadratic_control = None;
            }
            PathSegment::CurveTo {
                abs,
                x1,
                y1,
                x2,
                y2,
                x,
                y,
            } => {
                let control1 = point(abs, current, x1, y1);
                let control2 = point(abs, current, x2, y2);
                let to = point(abs, current, x, y);
                commands.push(PathCommand::CubicBezier {
                    control1,
                    control2,
                    to,
                });
                current = to;
                cubic_control = Some(control2);
                quadratic_control = None;
            }
            PathSegment::SmoothCurveTo { abs, x2, y2, x, y } => {
                let control1 = cubic_control
                    .map(|control| Point {
                        x: 2.0 * current.x - control.x,
                        y: 2.0 * current.y - control.y,
                    })
                    .unwrap_or(current);
                let control2 = point(abs, current, x2, y2);
                let to = point(abs, current, x, y);
                commands.push(PathCommand::CubicBezier {
                    control1,
                    control2,
                    to,
                });
                current = to;
                cubic_control = Some(control2);
                quadratic_control = None;
            }
            PathSegment::Quadratic { abs, x1, y1, x, y } => {
                let control = point(abs, current, x1, y1);
                let to = point(abs, current, x, y);
                commands.push(PathCommand::QuadraticBezier { control, to });
                current = to;
                quadratic_control = Some(control);
                cubic_control = None;
            }
            PathSegment::SmoothQuadratic { abs, x, y } => {
                let control = quadratic_control
                    .map(|control| Point {
                        x: 2.0 * current.x - control.x,
                        y: 2.0 * current.y - control.y,
                    })
                    .unwrap_or(current);
                let to = point(abs, current, x, y);
                commands.push(PathCommand::QuadraticBezier { control, to });
                current = to;
                quadratic_control = Some(control);
                cubic_control = None;
            }
            PathSegment::EllipticalArc {
                abs,
                rx,
                ry,
                x_axis_rotation,
                large_arc,
                sweep,
                x,
                y,
            } => {
                let to = point(abs, current, x, y);
                commands.push(PathCommand::Arc {
                    rx,
                    ry,
                    x_axis_rotation,
                    large_arc,
                    sweep,
                    to,
                });
                current = to;
                cubic_control = None;
                quadratic_control = None;
            }
            PathSegment::ClosePath { .. } => {
                commands.push(PathCommand::ClosePath);
                current = subpath_start;
                cubic_control = None;
                quadratic_control = None;
            }
        }
    }
    if commands.is_empty() {
        return Err("Path contains no commands".into());
    }
    Ok(PathGeometry { commands })
}

fn point(abs: bool, current: Point, x: f64, y: f64) -> Point {
    if abs {
        Point { x, y }
    } else {
        Point {
            x: current.x + x,
            y: current.y + y,
        }
    }
}

fn parse_points(value: &str) -> Result<Vec<Point>, String> {
    let points: Vec<Point> = PointsParser::from(value)
        .map(|(x, y)| Point { x, y })
        .collect();
    if points.is_empty() {
        Err("Point list is empty or invalid".into())
    } else {
        Ok(points)
    }
}

fn parse_transform(value: Option<&str>) -> Result<Transform, String> {
    let mut result = Transform::IDENTITY;
    let Some(value) = value else {
        return Ok(result);
    };
    for token in TransformListParser::from(value) {
        let token = token.map_err(|error| format!("Invalid transform: {error}"))?;
        let transform = match token {
            TransformListToken::Matrix { a, b, c, d, e, f } => Transform { a, b, c, d, e, f },
            TransformListToken::Translate { tx, ty } => Transform {
                e: tx,
                f: ty,
                ..Transform::IDENTITY
            },
            TransformListToken::Scale { sx, sy } => Transform {
                a: sx,
                d: sy,
                ..Transform::IDENTITY
            },
            TransformListToken::Rotate { angle } => {
                let radians = angle.to_radians();
                Transform {
                    a: radians.cos(),
                    b: radians.sin(),
                    c: -radians.sin(),
                    d: radians.cos(),
                    e: 0.0,
                    f: 0.0,
                }
            }
            TransformListToken::SkewX { angle } => Transform {
                c: angle.to_radians().tan(),
                ..Transform::IDENTITY
            },
            TransformListToken::SkewY { angle } => Transform {
                b: angle.to_radians().tan(),
                ..Transform::IDENTITY
            },
        };
        result = result.then(transform);
    }
    Ok(result)
}

fn serialize_paint_attr(
    paint: &Paint,
    gradient_ids: &std::collections::HashMap<Paint, String>,
) -> String {
    match paint {
        Paint::None => "none".to_owned(),
        Paint::Color(value) => escape(value),
        Paint::LinearGradient(_) | Paint::RadialGradient(_) => gradient_ids
            .get(paint)
            .map(|id| format!("url(#{})", escape(id)))
            .unwrap_or_else(|| "none".to_owned()),
    }
}

fn serialize_shape(
    shape: &VectorShape,
    gradient_ids: &std::collections::HashMap<Paint, String>,
    precision: usize,
) -> String {
    let (name, geometry) = match &shape.geometry {
        Geometry::Path(path) => ("path", format!("d=\"{}\"", serialize_path(path, precision))),
        Geometry::Circle { cx, cy, radius } => (
            "circle",
            format!(
                "cx=\"{}\" cy=\"{}\" r=\"{}\"",
                number(*cx, precision),
                number(*cy, precision),
                number(*radius, precision)
            ),
        ),
        Geometry::Ellipse { cx, cy, rx, ry } => (
            "ellipse",
            format!(
                "cx=\"{}\" cy=\"{}\" rx=\"{}\" ry=\"{}\"",
                number(*cx, precision),
                number(*cy, precision),
                number(*rx, precision),
                number(*ry, precision)
            ),
        ),
        Geometry::Rect {
            x,
            y,
            width,
            height,
        } => ("rect", rect_attributes(*x, *y, *width, *height, precision)),
        Geometry::RoundedRect {
            x,
            y,
            width,
            height,
            rx,
            ry,
        } => (
            "rect",
            format!(
                "{} rx=\"{}\" ry=\"{}\"",
                rect_attributes(*x, *y, *width, *height, precision),
                number(*rx, precision),
                number(*ry, precision)
            ),
        ),
        Geometry::Line { from, to } => (
            "line",
            format!(
                "x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\"",
                number(from.x, precision),
                number(from.y, precision),
                number(to.x, precision),
                number(to.y, precision)
            ),
        ),
        Geometry::Polyline { points } => (
            "polyline",
            format!("points=\"{}\"", serialize_points(points, precision)),
        ),
        Geometry::Polygon { points } => (
            "polygon",
            format!("points=\"{}\"", serialize_points(points, precision)),
        ),
    };
    let mut attributes = vec![
        format!("id=\"{}\"", escape(&shape.id)),
        geometry,
        format!(
            "fill=\"{}\"",
            serialize_paint_attr(&shape.fill.paint, gradient_ids)
        ),
    ];
    if (shape.fill.opacity - 1.0).abs() > 1e-12 {
        attributes.push(format!(
            "fill-opacity=\"{}\"",
            number(shape.fill.opacity, precision)
        ));
    }
    if shape.fill.rule == FillRule::EvenOdd {
        attributes.push("fill-rule=\"evenodd\"".into());
    }
    if let Some(stroke) = &shape.stroke {
        attributes.push(format!(
            "stroke=\"{}\"",
            serialize_paint_attr(&stroke.paint, gradient_ids)
        ));
        attributes.push(format!(
            "stroke-width=\"{}\"",
            number(stroke.width, precision)
        ));
        if (stroke.opacity - 1.0).abs() > 1e-12 {
            attributes.push(format!(
                "stroke-opacity=\"{}\"",
                number(stroke.opacity, precision)
            ));
        }
        if stroke.line_cap != StrokeLineCap::Butt {
            attributes.push(format!(
                "stroke-linecap=\"{}\"",
                match stroke.line_cap {
                    StrokeLineCap::Butt => "butt",
                    StrokeLineCap::Round => "round",
                    StrokeLineCap::Square => "square",
                }
            ));
        }
        if stroke.line_join != StrokeLineJoin::Miter {
            attributes.push(format!(
                "stroke-linejoin=\"{}\"",
                match stroke.line_join {
                    StrokeLineJoin::Miter => "miter",
                    StrokeLineJoin::Round => "round",
                    StrokeLineJoin::Bevel => "bevel",
                }
            ));
        }
        if stroke.line_join == StrokeLineJoin::Miter && (stroke.miter_limit - 4.0).abs() > 1e-12 {
            attributes.push(format!(
                "stroke-miterlimit=\"{}\"",
                number(stroke.miter_limit, precision)
            ));
        }
        if !stroke.dash_array.is_empty() {
            attributes.push(format!(
                "stroke-dasharray=\"{}\"",
                stroke
                    .dash_array
                    .iter()
                    .map(|value| number(*value, precision))
                    .collect::<Vec<_>>()
                    .join(" ")
            ));
            if stroke.dash_offset.abs() > 1e-12 {
                attributes.push(format!(
                    "stroke-dashoffset=\"{}\"",
                    number(stroke.dash_offset, precision)
                ));
            }
        }
    }
    if (shape.opacity - 1.0).abs() > 1e-12 {
        attributes.push(format!("opacity=\"{}\"", number(shape.opacity, precision)));
    }
    if !shape.transform.is_identity() {
        attributes.push(format!(
            "transform=\"matrix({} {} {} {} {} {})\"",
            number(shape.transform.a, precision),
            number(shape.transform.b, precision),
            number(shape.transform.c, precision),
            number(shape.transform.d, precision),
            number(shape.transform.e, precision),
            number(shape.transform.f, precision)
        ));
    }
    format!("<{name} {}/>", attributes.join(" "))
}

fn serialize_path(path: &PathGeometry, precision: usize) -> String {
    path.commands
        .iter()
        .map(|command| match command {
            PathCommand::MoveTo(point) => format!(
                "M{} {}",
                number(point.x, precision),
                number(point.y, precision)
            ),
            PathCommand::LineTo(point) => format!(
                "L{} {}",
                number(point.x, precision),
                number(point.y, precision)
            ),
            PathCommand::CubicBezier {
                control1,
                control2,
                to,
            } => format!(
                "C{} {} {} {} {} {}",
                number(control1.x, precision),
                number(control1.y, precision),
                number(control2.x, precision),
                number(control2.y, precision),
                number(to.x, precision),
                number(to.y, precision)
            ),
            PathCommand::QuadraticBezier { control, to } => format!(
                "Q{} {} {} {}",
                number(control.x, precision),
                number(control.y, precision),
                number(to.x, precision),
                number(to.y, precision)
            ),
            PathCommand::Arc {
                rx,
                ry,
                x_axis_rotation,
                large_arc,
                sweep,
                to,
            } => format!(
                "A{} {} {} {} {} {} {}",
                number(*rx, precision),
                number(*ry, precision),
                number(*x_axis_rotation, precision),
                u8::from(*large_arc),
                u8::from(*sweep),
                number(to.x, precision),
                number(to.y, precision)
            ),
            PathCommand::ClosePath => "Z".into(),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn rect_attributes(x: f64, y: f64, width: f64, height: f64, precision: usize) -> String {
    format!(
        "x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"",
        number(x, precision),
        number(y, precision),
        number(width, precision),
        number(height, precision)
    )
}

fn serialize_points(points: &[Point], precision: usize) -> String {
    points
        .iter()
        .map(|point| {
            format!(
                "{},{}",
                number(point.x, precision),
                number(point.y, precision)
            )
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn parse_view_box(value: Option<&str>) -> Result<Option<ViewBox>, String> {
    let Some(value) = value else {
        return Ok(None);
    };
    let numbers: Result<Vec<f64>, _> = NumberListParser::from(value).collect();
    let numbers = numbers.map_err(|error| format!("Invalid viewBox: {error}"))?;
    if numbers.len() != 4 {
        return Err("viewBox must contain four numbers".into());
    }
    Ok(Some(ViewBox {
        x: numbers[0],
        y: numbers[1],
        width: numbers[2],
        height: numbers[3],
    }))
}

fn parse_length(value: Option<&str>) -> Option<f64> {
    let value = value?.trim();
    value.strip_suffix("px").unwrap_or(value).parse().ok()
}

fn attr_f64(node: roxmltree::Node<'_, '_>, name: &str, default: f64) -> Result<f64, String> {
    node.attribute(name)
        .map(parse_number)
        .transpose()
        .map(|value| value.unwrap_or(default))
}

fn required<'a>(node: roxmltree::Node<'a, 'a>, name: &str) -> Result<&'a str, String> {
    node.attribute(name)
        .ok_or_else(|| format!("<{}> is missing {name}", node.tag_name().name()))
}

fn parse_number(value: &str) -> Result<f64, String> {
    let length = svgtypes::Length::from_str(value.trim())
        .map_err(|error| format!("Invalid number {value}: {error}"))?;
    if !matches!(
        length.unit,
        svgtypes::LengthUnit::None | svgtypes::LengthUnit::Px
    ) {
        return Err(format!("Unsupported SVG unit in {value}"));
    }
    Ok(length.number)
}

fn parse_unit(value: &str) -> Result<f64, String> {
    value
        .trim()
        .parse::<f64>()
        .map(|value| value.clamp(0.0, 1.0))
        .map_err(|_| format!("Invalid opacity {value}"))
}

fn number(value: f64, precision: usize) -> String {
    if value.abs() < 0.5 * 10f64.powi(-(precision as i32)) {
        return "0".into();
    }
    let mut output = format!("{value:.precision$}");
    if output.contains('.') {
        while output.ends_with('0') {
            output.pop();
        }
        if output.ends_with('.') {
            output.pop();
        }
    }
    output
}

fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    const COMPLEX: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="80" viewBox="0 0 100 80"><g fill="#123456" opacity="0.8" transform="translate(5 6)"><path id="curve" d="M1 2h10v5c2 3 4 5 6 7q2 2 4 0a5 6 0 0 1 8 9z"/><circle cx="50" cy="40" r="8" fill-opacity="0.5"/></g></svg>"##;

    #[test]
    fn parses_typed_geometry_styles_and_group_transforms() {
        let document = VectorDocument::from_svg(COMPLEX).unwrap();
        assert_eq!(document.shapes.len(), 2);
        assert_eq!(document.shapes[0].id, "curve");
        assert_eq!(
            document.shapes[0].fill.paint,
            Paint::Color("#123456".into())
        );
        assert!((document.shapes[0].opacity - 0.8).abs() < 1e-9);
        assert_eq!(document.shapes[0].transform.e, 5.0);
        assert_eq!(document.shapes[0].transform.f, 6.0);
        let Geometry::Path(path) = &document.shapes[0].geometry else {
            panic!("expected path")
        };
        assert!(path
            .commands
            .iter()
            .any(|command| matches!(command, PathCommand::CubicBezier { .. })));
        assert!(path
            .commands
            .iter()
            .any(|command| matches!(command, PathCommand::QuadraticBezier { .. })));
        assert!(path
            .commands
            .iter()
            .any(|command| matches!(command, PathCommand::Arc { .. })));
    }

    #[test]
    fn serializes_and_parses_without_losing_scene_data() {
        let original = VectorDocument::from_svg(COMPLEX).unwrap();
        let svg = original.to_svg(SvgSerializationOptions::default());
        crate::svg::validation::validate_svg(&svg).unwrap();
        let reparsed = VectorDocument::from_svg(&svg).unwrap();
        assert_eq!(original, reparsed);
    }

    #[test]
    fn statistics_count_anchors_not_textual_formatting() {
        let document = VectorDocument::from_svg(COMPLEX).unwrap();
        let stats = document.statistics();
        assert_eq!(stats.shape_count, 2);
        assert_eq!(stats.color_count, 1);
        assert_eq!(stats.primitive_types.get("Circle"), Some(&1));
        assert_eq!(stats.node_count, 6);
    }

    #[test]
    fn preserves_evenodd_fill_rule_during_round_trip() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20"><path fill="black" fill-rule="evenodd" d="M0 0H20V20H0Z M5 5H15V15H5Z"/></svg>"#;
        let document = VectorDocument::from_svg(svg).unwrap();
        assert_eq!(document.shapes[0].fill.rule, FillRule::EvenOdd);
        let serialized = document.to_svg(SvgSerializationOptions::default());
        assert!(serialized.contains("fill-rule=\"evenodd\""));
        assert_eq!(
            VectorDocument::from_svg(&serialized).unwrap().shapes[0]
                .fill
                .rule,
            FillRule::EvenOdd
        );
    }

    #[test]
    fn stroke_paint_semantics_round_trip_without_redundant_defaults() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><line x1="4" y1="10" x2="36" y2="10" fill="none" stroke="#123456" stroke-width="4" stroke-opacity="0.5" stroke-linecap="round" stroke-linejoin="bevel" stroke-dasharray="3 2" stroke-dashoffset="1" transform="translate(2 1) rotate(5)"/></svg>"##;
        let document = VectorDocument::from_svg(svg).unwrap();
        let stroke = document.shapes[0].stroke.as_ref().unwrap();
        assert_eq!(stroke.line_cap, StrokeLineCap::Round);
        assert_eq!(stroke.line_join, StrokeLineJoin::Bevel);
        assert_eq!(stroke.dash_array, vec![3.0, 2.0]);
        let serialized = document.to_svg(SvgSerializationOptions::default());
        assert!(serialized.contains("stroke-linecap=\"round\""));
        assert!(!serialized.contains("opacity=\"1\""));
        let reparsed = VectorDocument::from_svg(&serialized).unwrap();
        assert_eq!(document.shapes[0].geometry, reparsed.shapes[0].geometry);
        assert_eq!(document.shapes[0].fill, reparsed.shapes[0].fill);
        assert_eq!(document.shapes[0].stroke, reparsed.shapes[0].stroke);
        let before = document.shapes[0].transform;
        let after = reparsed.shapes[0].transform;
        assert!((before.a - after.a).abs() < 1e-6);
        assert!((before.b - after.b).abs() < 1e-6);
        assert!((before.c - after.c).abs() < 1e-6);
        assert!((before.d - after.d).abs() < 1e-6);
        assert_eq!((before.e, before.f), (after.e, after.f));
    }

    #[test]
    fn square_cap_and_miter_limit_survive_serialization() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><line x1="4" y1="10" x2="36" y2="10" fill="none" stroke="#111111" stroke-width="4" stroke-linecap="square" stroke-miterlimit="7" transform="scale(2)"/></svg>"##;
        let document = VectorDocument::from_svg(svg).unwrap();
        let stroke = document.shapes[0].stroke.as_ref().unwrap();
        assert_eq!(stroke.line_cap, StrokeLineCap::Square);
        assert_eq!(stroke.width, 4.0);
        assert_eq!(stroke.miter_limit, 7.0);
        let serialized = document.to_svg(SvgSerializationOptions::default());
        let reparsed = VectorDocument::from_svg(&serialized).unwrap();
        assert_eq!(document, reparsed);
        assert_eq!(reparsed.shapes[0].stroke.as_ref().unwrap().width, 4.0);
    }
}
