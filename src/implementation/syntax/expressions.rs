use super::grammar::*;
use super::*;

pub(super) fn parse_expr(line: &SourceLine, source: &str) -> Result<Expr, Diagnostic> {
    parse_expr_at(line, source, 0)
}

pub(super) fn parse_expr_at(
    line: &SourceLine,
    source: &str,
    depth: usize,
) -> Result<Expr, Diagnostic> {
    // Nested blocks use more parser stack than expression frames.
    if depth + line.nesting * 2 >= MAX_SYNTAX_DEPTH {
        return Err(diagnostic(
            source_span(line, source),
            "expression nesting limit exceeded",
        ));
    }
    let source = source.trim();
    if source.is_empty() {
        return Err(diagnostic(
            source_span(line, source),
            "expected an expression",
        ));
    }
    if let Some(inner) = source.strip_prefix("نفي ")
        && find_top_level_operator(
            source,
            &[("أو", Arithmetic::Or), ("و", Arithmetic::And)],
            false,
        )
        .is_none()
    {
        return Ok(Expr::Unary(
            Box::new(parse_expr_at(line, inner, depth + 1)?),
            Unary::Not,
            source_span(line, source),
        ));
    }
    let groups: &[(&[(&str, Arithmetic)], bool)] = &[
        (&[("أو", Arithmetic::Or)], false),
        (&[("و", Arithmetic::And)], false),
        (
            &[("=؟", Arithmetic::Equal), ("<>", Arithmetic::NotEqual)],
            false,
        ),
        (
            &[
                (">=", Arithmetic::GreaterOrEqual),
                ("≥", Arithmetic::GreaterOrEqual),
                ("<=", Arithmetic::LessOrEqual),
                ("≤", Arithmetic::LessOrEqual),
                (">", Arithmetic::Greater),
                ("<", Arithmetic::Less),
            ],
            false,
        ),
        (
            &[
                ("+", Arithmetic::Add),
                ("-", Arithmetic::Subtract),
                ("−", Arithmetic::Subtract),
            ],
            false,
        ),
        (
            &[
                ("×", Arithmetic::Multiply),
                ("÷", Arithmetic::Divide),
                ("\\", Arithmetic::IntegerDivide),
            ],
            false,
        ),
        (&[("^", Arithmetic::Power)], true),
    ];
    for (operators, right_associative) in &groups[..groups.len() - 1] {
        if let Some((index, width, operator)) =
            find_top_level_operator(source, operators, *right_associative)
        {
            let left = source[..index].trim();
            let right = source[index + width..].trim();
            if right.starts_with(['+', '-', '−']) {
                return Err(diagnostic(
                    source_span(line, right),
                    "parenthesize a signed operand after a binary operator, for example 3 + (-2)",
                ));
            }
            if left.is_empty() || right.is_empty() {
                return Err(diagnostic(
                    source_span(line, source),
                    "incomplete expression",
                ));
            }
            return Ok(Expr::Binary(
                Box::new(parse_expr_at(line, left, depth + 1)?),
                operator,
                Box::new(parse_expr_at(line, right, depth + 1)?),
                source_span(line, source),
            ));
        }
    }
    if let Some((index, width, operator)) =
        find_top_level_operator(source, &[("^", Arithmetic::Power)], true)
    {
        let right = source[index + width..].trim();
        if right.starts_with(['+', '-', '−']) {
            return Err(diagnostic(
                source_span(line, right),
                "parenthesize a signed operand after a binary operator, for example 3 + (-2)",
            ));
        }
        return Ok(Expr::Binary(
            Box::new(parse_expr_at(line, &source[..index], depth + 1)?),
            operator,
            Box::new(parse_expr_at(line, &source[index + width..], depth + 1)?),
            source_span(line, source),
        ));
    }
    if source.starts_with("||") && source.ends_with("||") && source.len() >= 4 {
        return Ok(Expr::Unary(
            Box::new(parse_expr_at(
                line,
                &source[2..source.len() - 2],
                depth + 1,
            )?),
            Unary::Absolute,
            source_span(line, source),
        ));
    }
    if let Some(rest) = source.strip_prefix('+') {
        return Ok(Expr::Unary(
            Box::new(parse_expr_at(line, rest, depth + 1)?),
            Unary::Positive,
            source_span(line, source),
        ));
    }
    if let Some(rest) = source
        .strip_prefix('-')
        .or_else(|| source.strip_prefix('−'))
    {
        if normalize_digits(rest.trim()) == "9223372036854775808" {
            return Ok(Expr::Integer(i64::MIN, source_span(line, source)));
        }
        return Ok(Expr::Unary(
            Box::new(parse_expr_at(line, rest, depth + 1)?),
            Unary::Negate,
            source_span(line, source),
        ));
    }
    parse_atom(line, source, depth)
}

pub(super) fn parse_atom(
    line: &SourceLine,
    source: &str,
    depth: usize,
) -> Result<Expr, Diagnostic> {
    let source = source.trim();
    if source.starts_with('(') {
        if let Some(close) = matching_paren(source, 0) {
            let suffix = source[close + 1..].trim();
            if suffix.is_empty() {
                return parse_expr_at(line, &source[1..close], depth + 1);
            }
        }
    }
    if source.starts_with('"') && source.ends_with('"') && source.len() >= 2 {
        if let Some(text) = parse_text_constant(source) {
            return Ok(Expr::Text(text, source_span(line, source)));
        } else {
            return Err(diagnostic(
                source_span(line, source),
                "nested quotes are unsupported",
            ));
        }
    }
    if source.len() >= 2 {
        let mut chars = source.chars();
        if let (Some(quote), Some(value), Some(end)) = (chars.next(), chars.next(), chars.next())
            && matches!(quote, '\'' | '‘' | '’')
            && end == quote
            && chars.next().is_none()
        {
            return Ok(Expr::Character(value, source_span(line, source)));
        }
    }
    if source == "صواب" {
        return Ok(Expr::Logical(true, source_span(line, source)));
    }
    if source == "خطأ" {
        return Ok(Expr::Logical(false, source_span(line, source)));
    }
    if matches!(source, "حدس" | "حدع") {
        return Ok(Expr::Call(
            source.to_owned(),
            Vec::new(),
            source_span(line, source),
        ));
    }
    if let Some((name, arguments)) = parse_call(line, source, depth)? {
        return Ok(Expr::Call(name, arguments, source_span(line, source)));
    }
    if let Some((name, record_indexes, fields, indexes)) = parse_field_index(line, source, depth)? {
        return Ok(Expr::FieldIndex(
            name,
            record_indexes,
            fields,
            indexes,
            source_span(line, source),
        ));
    }
    if let Some(open) = source.find('[') {
        let name = source[..open].trim();
        if valid_name(name) {
            let (parts, suffix) = split_array_groups(line, &source[open..])?;
            let indexes = parse_array_indexes(line, &parts, depth)?;
            if let Some(field_source) = suffix.strip_prefix('.') {
                let fields = parse_field_suffix(field_source).ok_or_else(|| {
                    diagnostic(source_span(line, source), "invalid indexed field path")
                })?;
                return Ok(Expr::IndexedField(
                    name.to_owned(),
                    indexes,
                    fields,
                    source_span(line, source),
                ));
            }
            if !suffix.is_empty() {
                return Err(diagnostic(
                    source_span(line, source),
                    "invalid indexed field reference",
                ));
            }
            return Ok(Expr::Index(
                name.to_owned(),
                indexes,
                source_span(line, source),
            ));
        }
    }
    if let Some((name, fields)) = parse_field_path(source)
        && !fields.is_empty()
    {
        return Ok(Expr::Field(name, fields, source_span(line, source)));
    }
    let normalized = normalize_digits(source);
    if let Ok(value) = normalized.parse::<i64>() {
        return Ok(Expr::Integer(value, source_span(line, source)));
    }
    if normalized.contains('.') {
        if let Ok(value) = normalized.parse::<f64>()
            && value.is_finite()
        {
            return Ok(Expr::Real(value, source_span(line, source)));
        }
    }
    if valid_name(source) {
        return Ok(Expr::Variable(source.to_owned(), source_span(line, source)));
    }
    Err(diagnostic(
        source_span(line, source),
        format!("unsupported expression `{source}`"),
    ))
}

pub(super) fn parse_field_path(source: &str) -> Option<(String, Vec<String>)> {
    let parts = source.split('.').map(str::trim).collect::<Vec<_>>();
    if parts.len() < 2 || !valid_name(parts[0]) {
        return None;
    }
    Some((
        parts[0].to_owned(),
        parse_field_suffix(&source[source.find('.')? + 1..])?,
    ))
}

pub(super) fn parse_field_suffix(source: &str) -> Option<Vec<String>> {
    let fields = source.split('.').map(str::trim).collect::<Vec<_>>();
    if fields.is_empty() || fields.iter().any(|field| !valid_name(field)) {
        return None;
    }
    Some(fields.into_iter().map(str::to_owned).collect())
}

pub(super) fn parse_condition(line: &SourceLine, source: &str) -> Result<Condition, Diagnostic> {
    Ok(Condition::Expression(parse_expr(line, source)?))
}

pub(super) fn character_literal_end(source: &str, start: usize) -> Option<usize> {
    let mut chars = source.get(start..)?.char_indices();
    let (_, quote) = chars.next()?;
    if !matches!(quote, '\'' | '‘' | '’') {
        return None;
    }
    chars.next()?;
    let (index, end) = chars.next()?;
    (end == quote).then_some(start + index + end.len_utf8())
}

pub(super) fn find_top_level_operator(
    source: &str,
    operators: &[(&str, Arithmetic)],
    right_associative: bool,
) -> Option<(usize, usize, Arithmetic)> {
    let mut depth = 0usize;
    let mut quoted = false;
    let mut absolute = false;
    let mut found = None;
    let mut characters = source.char_indices().peekable();
    let mut literal_end = 0;
    while let Some((index, character)) = characters.next() {
        if index < literal_end {
            continue;
        }
        if !quoted && let Some(end) = character_literal_end(source, index) {
            literal_end = end;
            continue;
        }
        if character == '"' && !is_escaped_quote(source, index) {
            quoted = !quoted;
            continue;
        }
        if quoted {
            continue;
        }
        if character == '|' && characters.peek().is_some_and(|(_, next)| *next == '|') {
            characters.next();
            absolute = !absolute;
            continue;
        }
        if absolute {
            continue;
        }
        match character {
            '(' | '[' => {
                depth += 1;
                continue;
            }
            ')' | ']' => {
                depth = depth.saturating_sub(1);
                continue;
            }
            _ => {}
        }
        if depth > 0 {
            continue;
        }
        for (token, operator) in operators {
            let is_word = token.chars().all(|value| value.is_alphabetic());
            if !source[index..].starts_with(token)
                || (is_word && !has_word_boundaries(source, index, token.len()))
            {
                continue;
            }
            if matches!(*operator, Arithmetic::Add | Arithmetic::Subtract) {
                let previous = source[..index].trim_end().chars().next_back();
                if previous.is_none_or(|value| {
                    matches!(
                        value,
                        '+' | '-' | '−' | '×' | '÷' | '\\' | '^' | '<' | '>' | '=' | 'و'
                    ) || value.is_whitespace()
                }) {
                    continue;
                }
            }
            found = Some((index, token.len(), *operator));
            if right_associative {
                return found;
            }
            break;
        }
    }
    found
}

pub(super) fn has_word_boundaries(source: &str, start: usize, width: usize) -> bool {
    let before = source[..start].chars().next_back();
    let after = source[start + width..].chars().next();
    before.is_none_or(char::is_whitespace) && after.is_none_or(char::is_whitespace)
}

pub(super) fn matching_paren(source: &str, open: usize) -> Option<usize> {
    matching_delimiter(source, open, '(', ')')
}

pub(super) fn matching_delimiter(
    source: &str,
    open: usize,
    opening: char,
    closing: char,
) -> Option<usize> {
    let mut depth = 0usize;
    let mut quoted = false;
    let mut literal_end = 0;
    for (index, character) in source.char_indices().skip_while(|(index, _)| *index < open) {
        if index < literal_end {
            continue;
        }
        if !quoted && let Some(end) = character_literal_end(source, index) {
            literal_end = end;
            continue;
        }
        match character {
            '"' if !is_escaped_quote(source, index) => quoted = !quoted,
            value if value == opening && !quoted => depth += 1,
            value if value == closing && !quoted => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
    }
    None
}
