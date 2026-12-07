use super::grammar::*;
use super::output::split_output_parts;
use super::*;

pub(super) fn parse_expr(line: &SourceLine, source: &str) -> Result<Expr, Diagnostic> {
    let source = source.trim();
    if source.is_empty() {
        return Err(diagnostic(span(line, 1), "expected an expression"));
    }
    if let Some(inner) = source.strip_prefix("نفي ") {
        return Ok(Expr::Unary(
            Box::new(parse_expr(line, inner)?),
            Unary::Not,
            span(line, 1),
        ));
    }
    if source.starts_with("||") && source.ends_with("||") && source.len() >= 4 {
        return Ok(Expr::Unary(
            Box::new(parse_expr(line, &source[2..source.len() - 2])?),
            Unary::Absolute,
            span(line, 1),
        ));
    }
    if let Some(rest) = source
        .strip_prefix('-')
        .or_else(|| source.strip_prefix('−'))
    {
        return Ok(Expr::Unary(
            Box::new(parse_expr(line, rest)?),
            Unary::Negate,
            span(line, 1),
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
    for (operators, right_associative) in groups {
        if let Some((index, width, operator)) =
            find_top_level_operator(source, operators, *right_associative)
        {
            let left = source[..index].trim();
            let right = source[index + width..].trim();
            if left.is_empty() || right.is_empty() {
                return Err(diagnostic(span(line, 1), "incomplete expression"));
            }
            return Ok(Expr::Binary(
                Box::new(parse_expr(line, left)?),
                operator,
                Box::new(parse_expr(line, right)?),
                span(line, 1),
            ));
        }
    }
    parse_atom(line, source)
}

pub(super) fn parse_atom(line: &SourceLine, source: &str) -> Result<Expr, Diagnostic> {
    let source = source.trim();
    if source.starts_with('(') {
        if let Some(close) = matching_paren(source, 0) {
            let suffix = source[close + 1..].trim();
            if suffix.is_empty() {
                return parse_expr(line, &source[1..close]);
            }
        }
    }
    if source.starts_with('"') && source.ends_with('"') && source.len() >= 2 {
        if let Some(text) = parse_text_constant(source) {
            return Ok(Expr::Text(text));
        } else {
            return Err(diagnostic(span(line, 1), "nested quotes are unsupported"));
        }
    }
    if source.len() >= 2 {
        let mut chars = source.chars();
        if let (Some(quote), Some(value), Some(end)) = (chars.next(), chars.next(), chars.next())
            && matches!(quote, '\'' | '‘' | '’')
            && end == quote
            && chars.next().is_none()
        {
            return Ok(Expr::Character(value));
        }
    }
    if source == "صواب" {
        return Ok(Expr::Logical(true));
    }
    if source == "خطأ" {
        return Ok(Expr::Logical(false));
    }
    if matches!(source, "حدس" | "حدع") {
        return Ok(Expr::Call(source.to_owned(), Vec::new(), span(line, 1)));
    }
    if let Some((name, arguments)) = parse_call(line, source)? {
        return Ok(Expr::Call(name, arguments, span(line, 1)));
    }
    if let Some(open) = source.find('[') {
        if let Some(close) = matching_delimiter(source, open, '[', ']') {
            let name = source[..open].trim();
            if valid_name(name) {
                let indexes = split_output_parts(&source[open + 1..close])
                    .into_iter()
                    .map(|index| parse_expr(line, index.trim()))
                    .collect::<Result<Vec<_>, _>>()?;
                if indexes.is_empty() {
                    return Err(diagnostic(span(line, 1), "array reference needs an index"));
                }
                let suffix = source[close + 1..].trim();
                if !suffix.is_empty() {
                    let field_source = suffix.strip_prefix('.').ok_or_else(|| {
                        diagnostic(span(line, 1), "invalid indexed field reference")
                    })?;
                    let fields = parse_field_suffix(field_source)
                        .ok_or_else(|| diagnostic(span(line, 1), "invalid indexed field path"))?;
                    return Ok(Expr::IndexedField(
                        name.to_owned(),
                        indexes,
                        fields,
                        span(line, 1),
                    ));
                }
                return Ok(Expr::Index(name.to_owned(), indexes, span(line, 1)));
            }
        }
    }
    if let Some((name, fields)) = parse_field_path(source)
        && !fields.is_empty()
    {
        return Ok(Expr::Field(name, fields, span(line, 1)));
    }
    let normalized = normalize_digits(source);
    if let Ok(value) = normalized.parse::<i64>() {
        return Ok(Expr::Integer(value));
    }
    if normalized.contains('.') {
        if let Ok(value) = normalized.parse::<f64>()
            && value.is_finite()
        {
            return Ok(Expr::Real(value));
        }
    }
    if valid_name(source) {
        return Ok(Expr::Variable(source.to_owned(), span(line, 1)));
    }
    Err(diagnostic(
        span(line, 1),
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
    while let Some((index, character)) = characters.next() {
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
            '(' => {
                depth += 1;
                continue;
            }
            ')' => {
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
            if matches!(*operator, Arithmetic::Subtract) {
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
    for (index, character) in source.char_indices().skip_while(|(index, _)| *index < open) {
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
