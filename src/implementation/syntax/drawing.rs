use super::expressions::matching_paren;
use super::expressions::parse_expr;
use super::grammar::span;
use super::output::parse_output_parts;
use super::output::split_output_parts;
use super::*;

pub(super) fn parse_draw_geometries(
    line: &SourceLine,
    source: &str,
) -> Result<Vec<DrawGeometry>, Diagnostic> {
    if let Some(rest) = source.strip_prefix("أرسم باللون ") {
        let (channels, trailing) = parse_color_triplet_prefix(line, rest)?;
        let mut geometries = vec![DrawGeometry::StrokeColor(channels)];
        let trailing = strip_drawing_separator(trailing);
        if !trailing.is_empty() {
            let statement = format!("أرسم {trailing}");
            geometries.push(parse_draw_geometry(line, &statement)?);
        }
        return Ok(geometries);
    }
    if let Some(rest) = source.strip_prefix("ألون باللون ") {
        let (channels, trailing) = parse_color_triplet_prefix(line, rest)?;
        let trailing = strip_drawing_separator(trailing);
        if trailing == "الورقة" {
            return Ok(vec![DrawGeometry::FillCanvas(Some(channels))]);
        }
        let mut geometries = vec![DrawGeometry::FillColor(channels)];
        if !trailing.is_empty() {
            let statement = format!("ألون {trailing}");
            geometries.push(parse_draw_geometry(line, &statement)?);
        }
        return Ok(geometries);
    }
    Ok(vec![parse_draw_geometry(line, source)?])
}

pub(super) fn strip_drawing_separator(source: &str) -> &str {
    source
        .trim_start()
        .strip_prefix('،')
        .or_else(|| source.trim_start().strip_prefix(','))
        .map(str::trim_start)
        .unwrap_or_else(|| source.trim_start())
}

pub(super) fn parse_draw_geometry(
    line: &SourceLine,
    source: &str,
) -> Result<DrawGeometry, Diagnostic> {
    if let Some(rest) = source.strip_prefix("أرسم النقطة ") {
        let (x, y) = parse_coordinate_pair(line, rest)?;
        return Ok(DrawGeometry::Point(x, y));
    }
    if let Some(rest) = source.strip_prefix("أرسم مستقيم من ") {
        let mut points = Vec::new();
        let (first, mut rest) = parse_coordinate_pair_prefix(line, rest)?;
        points.push(first);
        while let Some(after_connector) = rest.strip_prefix("إلى ") {
            let (point, remaining) = parse_coordinate_pair_prefix(line, after_connector)?;
            points.push(point);
            rest = remaining;
        }
        if !rest.is_empty() || points.len() < 2 {
            return Err(diagnostic(
                span(line, 1),
                "a line needs at least two coordinate pairs joined by `إلى`",
            ));
        }
        return Ok(DrawGeometry::Line(points));
    }
    if let Some(rest) = source.strip_prefix("أرسم دائرة مركزها ") {
        let (center, rest) = parse_coordinate_pair_prefix(line, rest)?;
        let diameter = rest
            .strip_prefix("قطرها ")
            .ok_or_else(|| diagnostic(span(line, 1), "expected `قطرها` after circle center"))?;
        return Ok(DrawGeometry::Circle {
            center,
            diameter: parse_expr(line, diameter)?,
        });
    }
    if let Some(rest) = source.strip_prefix("أرسم إهليلج مركزه ") {
        let (center, rest) = parse_coordinate_pair_prefix(line, rest)?;
        let diameters = rest
            .strip_prefix("قطريه ")
            .ok_or_else(|| diagnostic(span(line, 1), "expected `قطريه` after ellipse center"))?;
        return Ok(DrawGeometry::Ellipse {
            center,
            diameters: parse_coordinate_pair(line, diameters)?,
        });
    }
    if let Some(rest) = source.strip_prefix("أرسم مستطيل من ") {
        return Ok(DrawGeometry::Rectangle {
            from: parse_coordinate_pair_prefix(line, rest)?.0,
            to: parse_coordinate_pair_after_connector(line, rest, "إلى ")?,
        });
    }
    if let Some(rest) = source.strip_prefix("أرسم مثلث رؤوسه ") {
        return Ok(DrawGeometry::Triangle(parse_three_points(line, rest)?));
    }
    if let Some(rest) = source.strip_prefix("ألون دائرة مركزها ") {
        let (center, rest) = parse_coordinate_pair_prefix(line, rest)?;
        let diameter = rest
            .strip_prefix("قطرها ")
            .ok_or_else(|| diagnostic(span(line, 1), "expected `قطرها` after circle center"))?;
        return Ok(DrawGeometry::FillCircle {
            center,
            diameter: parse_expr(line, diameter)?,
        });
    }
    if let Some(rest) = source.strip_prefix("ألون إهليلج مركزه ") {
        let (center, rest) = parse_coordinate_pair_prefix(line, rest)?;
        let diameters = rest
            .strip_prefix("قطريه ")
            .ok_or_else(|| diagnostic(span(line, 1), "expected `قطريه` after ellipse center"))?;
        return Ok(DrawGeometry::FillEllipse {
            center,
            diameters: parse_coordinate_pair(line, diameters)?,
        });
    }
    if let Some(rest) = source.strip_prefix("ألون مستطيل من ") {
        return Ok(DrawGeometry::FillRectangle {
            from: parse_coordinate_pair_prefix(line, rest)?.0,
            to: parse_coordinate_pair_after_connector(line, rest, "إلى ")?,
        });
    }
    if let Some(rest) = source.strip_prefix("ألون مثلث رؤوسه ") {
        return Ok(DrawGeometry::FillTriangle(parse_three_points(line, rest)?));
    }
    if source == "ألون الورقة" {
        return Ok(DrawGeometry::FillCanvas(None));
    }
    if let Some(rest) = source.strip_prefix("أنقش ") {
        let (position, values_source) = if let Some(after_at) = rest.strip_prefix("عند ") {
            let (position, remaining) = parse_coordinate_pair_prefix(line, after_at)?;
            (Some(position), remaining)
        } else {
            (None, rest.trim())
        };
        let values = parse_output_parts(line, values_source)?;
        if values
            .iter()
            .any(|part| matches!(part, OutputPart::Newline))
        {
            return Err(diagnostic(
                span(line, 1),
                "`سطر` is not a drawing-label value",
            ));
        }
        return Ok(DrawGeometry::Label { position, values });
    }
    Err(diagnostic(
        span(line, 1),
        format!("unsupported drawing command `{source}`"),
    ))
}

pub(super) fn parse_coordinate_pair(
    line: &SourceLine,
    source: &str,
) -> Result<(Expr, Expr), Diagnostic> {
    let (pair, rest) = parse_coordinate_pair_prefix(line, source)?;
    if !rest.is_empty() {
        return Err(diagnostic(
            span(line, 1),
            "unexpected text after coordinates",
        ));
    }
    Ok(pair)
}

pub(super) fn parse_coordinate_pair_prefix<'a>(
    line: &SourceLine,
    source: &'a str,
) -> Result<((Expr, Expr), &'a str), Diagnostic> {
    let source = source.trim_start();
    if !source.starts_with('(') {
        return Err(diagnostic(span(line, 1), "expected `(x, y)` coordinates"));
    }
    let close = matching_paren(source, 0)
        .ok_or_else(|| diagnostic(span(line, 1), "coordinate pair is not closed"))?;
    let coordinates = split_output_parts(&source[1..close]);
    if coordinates.len() != 2 {
        return Err(diagnostic(
            span(line, 1),
            "coordinate pair needs two values",
        ));
    }
    Ok((
        (
            parse_expr(line, coordinates[0])?,
            parse_expr(line, coordinates[1])?,
        ),
        source[close + 1..].trim_start(),
    ))
}

pub(super) fn parse_coordinate_pair_after_connector(
    line: &SourceLine,
    source: &str,
    connector: &str,
) -> Result<(Expr, Expr), Diagnostic> {
    let (_, rest) = parse_coordinate_pair_prefix(line, source)?;
    let rest = rest.strip_prefix(connector).ok_or_else(|| {
        diagnostic(
            span(line, 1),
            format!("expected `{}` between coordinates", connector.trim()),
        )
    })?;
    parse_coordinate_pair(line, rest)
}

pub(super) fn parse_three_points(
    line: &SourceLine,
    source: &str,
) -> Result<[(Expr, Expr); 3], Diagnostic> {
    let mut rest = source.trim_start();
    let mut points = Vec::with_capacity(3);
    for index in 0..3 {
        let (point, remaining) = parse_coordinate_pair_prefix(line, rest)?;
        points.push(point);
        rest = remaining;
        if index < 2 {
            rest = rest.strip_prefix(' ').unwrap_or(rest);
        }
    }
    if !rest.trim().is_empty() {
        return Err(diagnostic(
            span(line, 1),
            "unexpected text after triangle vertices",
        ));
    }
    points
        .try_into()
        .map_err(|_| diagnostic(span(line, 1), "triangle needs three vertices"))
}

pub(super) fn parse_color_triplet_prefix<'a>(
    line: &SourceLine,
    source: &'a str,
) -> Result<([Expr; 3], &'a str), Diagnostic> {
    let source = source.trim_start();
    if !source.starts_with('(') {
        return Err(diagnostic(span(line, 1), "expected `(red, green, blue)`"));
    }
    let close = matching_paren(source, 0)
        .ok_or_else(|| diagnostic(span(line, 1), "RGB color is not closed"))?;
    let channels = split_output_parts(&source[1..close]);
    if channels.len() != 3 {
        return Err(diagnostic(span(line, 1), "RGB color needs three channels"));
    }
    let parsed = [
        parse_expr(line, channels[0])?,
        parse_expr(line, channels[1])?,
        parse_expr(line, channels[2])?,
    ];
    Ok((parsed, source[close + 1..].trim()))
}
