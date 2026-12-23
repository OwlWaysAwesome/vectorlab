const FORBIDDEN_ELEMENTS: &[&str] = &[
    "image",
    "script",
    "foreignobject",
    "iframe",
    "object",
    "embed",
];

fn normalize_uri_scheme(value: &str) -> String {
    value
        .chars()
        .filter(|ch| !ch.is_ascii_whitespace() && !ch.is_ascii_control())
        .map(|ch| ch.to_ascii_lowercase())
        .collect()
}

pub fn validate_svg(svg: &str) -> Result<(), String> {
    let document =
        roxmltree::Document::parse(svg).map_err(|error| format!("Invalid SVG XML: {error}"))?;
    let root = document.root_element();
    if root.tag_name().name() != "svg" {
        return Err("Export root must be <svg>".into());
    }

    let mut has_vector_geometry = false;
    for node in document.descendants().filter(|node| node.is_element()) {
        let name = node.tag_name().name();
        if name.eq_ignore_ascii_case("image") {
            return Err("Raster <image> elements are forbidden".into());
        }
        if FORBIDDEN_ELEMENTS
            .iter()
            .any(|forbidden| name.eq_ignore_ascii_case(forbidden))
        {
            return Err(format!(
                "Active or embedded <{name}> elements are forbidden"
            ));
        }
        for attribute in node.attributes() {
            let attr_name = attribute.name();
            if attr_name.len() > 2 && attr_name[..2].eq_ignore_ascii_case("on") {
                return Err(format!("Inline event handler '{attr_name}' is forbidden"));
            }
            let normalized = normalize_uri_scheme(attribute.value());
            if normalized.starts_with("javascript:") || normalized.starts_with("vbscript:") {
                return Err("Scriptable URI schemes are forbidden".into());
            }
            let value = attribute.value().trim().to_ascii_lowercase();
            if value.starts_with("data:image/")
                || value.contains(";base64,") && value.contains("image/")
            {
                return Err("Raster data URIs are forbidden".into());
            }
        }
        if matches!(
            name,
            "path" | "circle" | "ellipse" | "rect" | "polygon" | "polyline" | "line"
        ) {
            has_vector_geometry = true;
        }
    }
    if !has_vector_geometry {
        return Err("SVG contains no vector geometry".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::validate_svg;

    #[test]
    fn accepts_vector_paths() {
        assert!(validate_svg(
            r#"<svg xmlns="http://www.w3.org/2000/svg"><path d="M0 0L10 10"/></svg>"#
        )
        .is_ok());
    }

    #[test]
    fn rejects_image_elements() {
        assert!(validate_svg(
            r#"<svg xmlns="http://www.w3.org/2000/svg"><image href="source.png"/></svg>"#
        )
        .is_err());
    }

    #[test]
    fn rejects_masked_data_uris() {
        assert!(validate_svg(r#"<svg xmlns="http://www.w3.org/2000/svg"><mask><use href="data:image/png;base64,AAAA"/></mask><path d="M0 0"/></svg>"#).is_err());
    }

    #[test]
    fn rejects_script_and_foreign_object_elements() {
        assert!(validate_svg(
            r#"<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script><path d="M0 0L1 1"/></svg>"#
        )
        .is_err());
        assert!(validate_svg(
            r#"<svg xmlns="http://www.w3.org/2000/svg"><foreignObject><div/></foreignObject><path d="M0 0L1 1"/></svg>"#
        )
        .is_err());
    }

    #[test]
    fn rejects_inline_event_handlers_and_script_uris() {
        assert!(validate_svg(
            r#"<svg xmlns="http://www.w3.org/2000/svg" onload="alert(1)"><path d="M0 0L1 1"/></svg>"#
        )
        .is_err());
        assert!(validate_svg(
            r#"<svg xmlns="http://www.w3.org/2000/svg"><a href="javascript:alert(1)"><path d="M0 0L1 1"/></a></svg>"#
        )
        .is_err());
    }
}
