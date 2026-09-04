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
        for attribute in node.attributes() {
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
}
