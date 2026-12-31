use super::*;
use std::borrow::Cow;

pub(super) fn expand_source<F>(
    source: &str,
    loader: &mut F,
    substitutions: &mut HashMap<String, String>,
    include_stack: &mut Vec<String>,
    depth: usize,
    file: Option<&str>,
    origins: &mut Vec<LineOrigin>,
) -> Result<String, Diagnostic>
where
    F: FnMut(&str) -> Result<Option<String>, String>,
{
    let file: Option<Arc<str>> = file.map(|name| format!("{name}.jeem").into());
    expand_source_inner(
        source,
        loader,
        substitutions,
        include_stack,
        depth,
        &file,
        origins,
    )
    .map_err(|mut error| {
        if error.source.is_none() {
            error.source = file.as_deref().map(str::to_owned);
        }
        error
    })
}

fn push_line(
    output: &mut String,
    origins: &mut Vec<LineOrigin>,
    text: &str,
    file: &Option<Arc<str>>,
    line: usize,
    columns: Option<Vec<usize>>,
) {
    output.push_str(text);
    output.push('\n');
    origins.push(LineOrigin {
        file: file.clone(),
        line,
        columns,
    });
}

fn expand_source_inner<F>(
    source: &str,
    loader: &mut F,
    substitutions: &mut HashMap<String, String>,
    include_stack: &mut Vec<String>,
    depth: usize,
    file: &Option<Arc<str>>,
    origins: &mut Vec<LineOrigin>,
) -> Result<String, Diagnostic>
where
    F: FnMut(&str) -> Result<Option<String>, String>,
{
    if depth > 64 {
        return Err(diagnostic(
            Span { line: 1, column: 1 },
            "library inclusion exceeds the nesting limit",
        ));
    }
    let without_multiline_comments = strip_multiline_comments(source)?;
    let uncommented = strip_line_comments(without_multiline_comments.as_ref());
    let mut output = String::new();
    for (index, raw_line) in uncommented.lines().enumerate() {
        let line_number = index + 1;
        let (line, columns) = substitute_identifiers(raw_line, substitutions);
        let text = line.trim();
        let first_column = line
            .chars()
            .take_while(|character| character.is_whitespace())
            .count()
            + 1;
        let line_span = Span {
            line: line_number,
            column: columns
                .as_ref()
                .and_then(|map| map.get(first_column - 1))
                .copied()
                .unwrap_or(first_column),
        };
        if let Some(directive) = text.strip_prefix("بدل ") {
            let Some((name, replacement_source)) = directive.split_once(" بـ ") else {
                return Err(diagnostic(
                    line_span,
                    "replacement directive needs `بدل <name> بـ <quoted text>`",
                ));
            };
            let name = name.trim();
            let replacement = parse_text_constant(replacement_source.trim()).ok_or_else(|| {
                diagnostic(
                    line_span,
                    "replacement directive needs a valid quoted text constant",
                )
            })?;
            if !valid_macro_name(name) {
                return Err(diagnostic(
                    line_span,
                    "replacement name must be one identifier",
                ));
            }
            substitutions.insert(name.to_owned(), replacement);
            push_line(&mut output, origins, "", file, line_number, None);
            continue;
        }
        if let Some(directive) = text.strip_prefix("البديل ") {
            let Some((name, replacement_source)) = directive.split_once('=') else {
                return Err(diagnostic(
                    line_span,
                    "synonym definition needs `البديل <name> = <quoted text>`",
                ));
            };
            let name = name.trim();
            let replacement = parse_text_constant(replacement_source.trim()).ok_or_else(|| {
                diagnostic(
                    line_span,
                    "synonym definition needs a valid quoted text constant",
                )
            })?;
            if !valid_macro_name(name) {
                return Err(diagnostic(line_span, "synonym name must be one identifier"));
            }
            substitutions.insert(name.to_owned(), replacement);
            push_line(&mut output, origins, "", file, line_number, None);
            continue;
        }
        if let Some(directive) = text.strip_prefix("أدرج ") {
            let name = parse_text_constant(directive.trim()).ok_or_else(|| {
                diagnostic(line_span, "library inclusion needs a quoted library name")
            })?;
            if include_stack.iter().any(|included| included == &name) {
                return Err(diagnostic(
                    line_span,
                    format!("cyclic library inclusion for `{name}`"),
                ));
            }
            let included = loader(&name).map_err(|message| {
                diagnostic(
                    line_span,
                    format!("cannot load library `{name}`: {message}"),
                )
            })?;
            if included.is_none() {
                if let Some(definitions) = builtin_library_substitutions(&name) {
                    push_line(&mut output, origins, &line, file, line_number, columns);
                    substitutions.extend(definitions);
                    continue;
                }
                return Err(diagnostic(
                    line_span,
                    format!("library `{name}` was not found"),
                ));
            }
            // A local file replaces the built-in library completely.
            if builtin_library_substitutions(&name).is_none() {
                push_line(&mut output, origins, &line, file, line_number, columns);
            } else {
                push_line(&mut output, origins, "", file, line_number, None);
            }
            let included = included.expect("checked above");
            include_stack.push(name.clone());
            output.push_str(&expand_source(
                &included,
                loader,
                substitutions,
                include_stack,
                depth + 1,
                Some(&name),
                origins,
            )?);
            include_stack.pop();
            continue;
        }
        push_line(&mut output, origins, &line, file, line_number, columns);
    }
    Ok(output)
}

fn strip_line_comments(source: &str) -> Cow<'_, str> {
    if !source.contains("!!") {
        return Cow::Borrowed(source);
    }

    let mut output = String::with_capacity(source.len());
    for (line_index, line) in source.lines().enumerate() {
        if line_index > 0 {
            output.push('\n');
        }
        let mut quoted = false;
        let mut end = line.len();
        let mut characters = line.char_indices().peekable();
        let mut literal_end = 0;
        while let Some((index, character)) = characters.next() {
            if index < literal_end {
                continue;
            }
            if !quoted && let Some(end) = super::expressions::character_literal_end(line, index) {
                literal_end = end;
                continue;
            }
            if character == '"' && !is_escaped_quote(line, index) {
                quoted = !quoted;
            } else if !quoted
                && character == '!'
                && characters.peek().is_some_and(|(_, next)| *next == '!')
            {
                end = index;
                break;
            }
        }
        output.push_str(&line[..end]);
    }
    Cow::Owned(output)
}

fn substitute_identifiers<'source>(
    source: &'source str,
    substitutions: &HashMap<String, String>,
) -> (Cow<'source, str>, Option<Vec<usize>>) {
    if substitutions.is_empty() {
        return (Cow::Borrowed(source), None);
    }

    let mut output = String::new();
    let mut columns = Vec::new();
    let mut changed = false;
    let mut token_start = None;
    let mut quoted = false;
    let mut column = 1;
    let characters = source
        .char_indices()
        .map(|(index, character)| (index, Some(character)))
        .chain(std::iter::once((source.len(), None)));
    for (index, character) in characters {
        if !quoted && character.is_some_and(is_identifier_character) {
            token_start.get_or_insert((index, column));
        } else {
            if let Some((start, start_column)) = token_start.take() {
                let token = &source[start..index];
                if let Some(replacement) = substitutions.get(token) {
                    if !changed {
                        output.reserve(source.len());
                        output.push_str(&source[..start]);
                        columns.extend(1..start_column);
                        changed = true;
                    }
                    output.push_str(replacement);
                    columns.extend(std::iter::repeat_n(
                        start_column,
                        replacement.chars().count(),
                    ));
                } else if changed {
                    output.push_str(token);
                    columns.extend(start_column..column);
                }
            }
            if let Some(character) = character {
                if character == '"' && !is_escaped_quote(source, index) {
                    quoted = !quoted;
                }
                if changed {
                    output.push(character);
                    columns.push(column);
                }
            }
        }
        column += 1;
    }
    if !changed {
        return (Cow::Borrowed(source), None);
    }
    columns.push(column - 1);
    (Cow::Owned(output), Some(columns))
}

#[cfg(test)]
mod substitution_tests {
    use super::*;

    #[test]
    fn empty_substitutions_preserve_the_source() {
        let source = "اطبع \"اطبع\" ١٢";

        assert_eq!(substitute_identifiers(source, &HashMap::new()).0, source);
    }

    #[test]
    fn unchanged_lines_borrow_and_replacements_keep_original_columns() {
        let substitutions = HashMap::from([("دع".to_owned(), "أجعل".to_owned())]);
        let (unchanged, columns) = substitute_identifiers("أكتب س", &substitutions);
        assert!(matches!(unchanged, Cow::Borrowed(_)));
        assert!(columns.is_none());
        let (changed, columns) = substitute_identifiers("دع س دع", &substitutions);
        assert_eq!(changed, "أجعل س أجعل");
        assert_eq!(columns.unwrap(), [1, 1, 1, 1, 3, 4, 5, 6, 6, 6, 6, 8]);
    }

    #[test]
    fn substitutions_only_replace_unquoted_identifiers() {
        let mut substitutions = HashMap::new();
        substitutions.insert("اطبع".to_owned(), "اكتب".to_owned());

        assert_eq!(
            substitute_identifiers("اطبع \"اطبع\" اطبع٢", &substitutions).0,
            "اكتب \"اطبع\" اطبع٢"
        );
    }
}

fn valid_macro_name(source: &str) -> bool {
    let mut characters = source.chars();
    characters.next().is_some_and(is_arabic_letter) && characters.all(is_identifier_character)
}

fn is_identifier_character(character: char) -> bool {
    is_arabic_letter(character)
        || is_arabic_mark(character)
        || character == '_'
        || character.is_ascii_digit()
        || is_arabic_digit(character)
}

pub(super) fn parse_text_constant(source: &str) -> Option<String> {
    let inner = source.strip_prefix('"')?.strip_suffix('"')?;
    let mut output = String::with_capacity(inner.len());
    let mut characters = inner.char_indices().peekable();
    while let Some((index, character)) = characters.next() {
        if character == '"' {
            return None;
        }
        if character == '/' && characters.peek().is_some_and(|(_, next)| *next == '"') {
            characters.next();
            output.push('"');
        } else {
            output.push(character);
        }
        let _ = index;
    }
    Some(output)
}

pub(super) fn is_escaped_quote(source: &str, index: usize) -> bool {
    index > 0 && source.as_bytes().get(index - 1) == Some(&b'/')
}

fn builtin_library_substitutions(name: &str) -> Option<HashMap<String, String>> {
    let definitions = match name {
        "رياضيات" | "حروف" | "ألوان" | "الأعداد العقدية" | "المترادفات" =>
        {
            let mut definitions = HashMap::new();
            if name == "ألوان" {
                for (name, replacement) in [
                    ("الأحمر", "(100،0،0)"),
                    ("الأخضر", "(0،100،0)"),
                    ("الأزرق", "(0،0،100)"),
                    ("الأصفر", "(100،100،0)"),
                    ("السياني", "(0،100،100)"),
                    ("البنفسجي", "(100،0،100)"),
                    ("السماوي", "(71،92،100)"),
                    ("الفستقي", "(65،100،65)"),
                    ("البرتقالي", "(100،45،16)"),
                    ("الأبيض", "(100،100،100)"),
                    ("الأسود", "(0،0،0)"),
                    ("الرمادي", "(60،60،60)"),
                    ("البني", "(51،31،0)"),
                ] {
                    definitions.insert(name.to_owned(), replacement.to_owned());
                }
            }
            if name == "المترادفات" {
                for (name, replacement) in [
                    ("المتغير", "المتحول"),
                    ("المتغيرين", "المتحول"),
                    ("المتغيرات", "المتحول"),
                    ("المتحولين", "المتحول"),
                    ("المتحولات", "المتحول"),
                    ("الإجرائية", "الخوارزمية"),
                    ("الدالة", "التابع"),
                    ("دع", "أجعل"),
                    ("كرر", "أكرر"),
                    ("مرات", "مرة"),
                    ("بداية", "{"),
                    ("نهاية", "}"),
                    ("البداية", "{"),
                    ("النهاية", "}"),
                    ("هو", ":"),
                    ("هي", ":"),
                    ("هما", ":"),
                    ("صحيحة", "صحيح"),
                    ("صحيحين", "صحيح"),
                    ("حقيقية", "حقيقي"),
                    ("نقيض", "عكس"),
                    ("النقطة", "نقطة"),
                    ("مستقيما", "مستقيم"),
                    ("خط", "مستقيم"),
                    ("جدول", "صفيفة"),
                ] {
                    definitions.insert(name.to_owned(), replacement.to_owned());
                }
            }
            Some(definitions)
        }
        _ => None,
    }?;
    Some(definitions)
}

fn strip_multiline_comments(source: &str) -> Result<Cow<'_, str>, Diagnostic> {
    if !source.contains("*(") {
        return Ok(Cow::Borrowed(source));
    }
    let bytes = source.as_bytes();
    let mut output = bytes.to_vec();
    let mut at = 0;
    let mut line = 1;
    let mut column = 1;
    let mut quoted = false;
    let mut comment_start = None;
    let mut line_comment = false;
    while at < bytes.len() {
        if line_comment && bytes[at] != b'\n' {
            if bytes[at] & 0xc0 != 0x80 {
                column += 1;
            }
            at += 1;
            continue;
        }
        if bytes[at] == b'\n' {
            line_comment = false;
        }
        if !quoted
            && comment_start.is_none()
            && let Some(end) = super::expressions::character_literal_end(source, at)
        {
            column += source[at..end].chars().count();
            at = end;
            continue;
        }
        if !quoted && comment_start.is_none() && bytes[at..].starts_with(b"!!") {
            line_comment = true;
            continue;
        }
        if comment_start.is_none() && bytes[at] == b'"' && !is_escaped_quote(source, at) {
            quoted = !quoted;
        }
        if !quoted && comment_start.is_none() && bytes[at..].starts_with(b"*(") {
            comment_start = Some((line, column));
            output[at] = b' ';
            output[at + 1] = b' ';
            at += 2;
            column += 2;
            continue;
        }
        if comment_start.is_some() {
            if bytes[at..].starts_with(b")*") {
                output[at] = b' ';
                output[at + 1] = b' ';
                at += 2;
                column += 2;
                comment_start = None;
                continue;
            }
            if bytes[at] != b'\n' {
                output[at] = b' ';
            }
        }
        if bytes[at] == b'\n' {
            line += 1;
            column = 1;
            quoted = false;
        } else if bytes[at] & 0xc0 != 0x80 {
            column += 1;
        }
        at += 1;
    }
    if let Some((comment_line, comment_column)) = comment_start {
        return Err(Diagnostic {
            source: None,
            span: Span {
                line: comment_line,
                column: comment_column,
            },
            message: "unterminated `*( ... )*` comment".to_owned(),
        });
    }
    // Mask each Unicode scalar with one space so columns stay aligned.
    let mut masked = String::with_capacity(source.len());
    for (index, character) in source.char_indices() {
        masked.push(if output[index] == b' ' && bytes[index] != b' ' {
            ' '
        } else {
            character
        });
    }
    Ok(Cow::Owned(masked))
}
