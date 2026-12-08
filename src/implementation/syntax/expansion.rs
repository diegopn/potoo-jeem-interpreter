use super::*;
use std::borrow::Cow;

pub(super) fn expand_source<F>(
    source: &str,
    loader: &mut F,
    substitutions: &mut HashMap<String, String>,
    include_stack: &mut Vec<String>,
    depth: usize,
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
        let line = substitute_identifiers(raw_line, substitutions);
        let text = line.trim();
        if let Some(directive) = text.strip_prefix("بدل ") {
            let Some((name, replacement_source)) = directive.split_once(" بـ ") else {
                return Err(diagnostic(
                    Span {
                        line: line_number,
                        column: 1,
                    },
                    "replacement directive needs `بدل <name> بـ <quoted text>`",
                ));
            };
            let name = name.trim();
            let replacement = parse_text_constant(replacement_source.trim()).ok_or_else(|| {
                diagnostic(
                    Span {
                        line: line_number,
                        column: 1,
                    },
                    "replacement directive needs a valid quoted text constant",
                )
            })?;
            if !valid_macro_name(name) {
                return Err(diagnostic(
                    Span {
                        line: line_number,
                        column: 1,
                    },
                    "replacement name must be one identifier",
                ));
            }
            substitutions.insert(name.to_owned(), replacement);
            output.push('\n');
            continue;
        }
        if let Some(directive) = text.strip_prefix("البديل ") {
            let Some((name, replacement_source)) = directive.split_once('=') else {
                return Err(diagnostic(
                    Span {
                        line: line_number,
                        column: 1,
                    },
                    "synonym definition needs `البديل <name> = <quoted text>`",
                ));
            };
            let name = name.trim();
            let replacement = parse_text_constant(replacement_source.trim()).ok_or_else(|| {
                diagnostic(
                    Span {
                        line: line_number,
                        column: 1,
                    },
                    "synonym definition needs a valid quoted text constant",
                )
            })?;
            if !valid_macro_name(name) {
                return Err(diagnostic(
                    Span {
                        line: line_number,
                        column: 1,
                    },
                    "synonym name must be one identifier",
                ));
            }
            substitutions.insert(name.to_owned(), replacement);
            output.push('\n');
            continue;
        }
        if let Some(directive) = text.strip_prefix("أدرج ") {
            let name = parse_text_constant(directive.trim()).ok_or_else(|| {
                diagnostic(
                    Span {
                        line: line_number,
                        column: 1,
                    },
                    "library inclusion needs a quoted library name",
                )
            })?;
            output.push_str("أدرج \"");
            output.push_str(&name);
            output.push_str("\"\n");
            if let Some(definitions) = builtin_library_substitutions(&name) {
                substitutions.extend(definitions);
                continue;
            }
            if include_stack.iter().any(|included| included == &name) {
                return Err(diagnostic(
                    Span {
                        line: line_number,
                        column: 1,
                    },
                    format!("cyclic library inclusion for `{name}`"),
                ));
            }
            let included = loader(&name).map_err(|message| {
                diagnostic(
                    Span {
                        line: line_number,
                        column: 1,
                    },
                    format!("cannot load library `{name}`: {message}"),
                )
            })?;
            let Some(included) = included else {
                return Err(diagnostic(
                    Span {
                        line: line_number,
                        column: 1,
                    },
                    format!("library `{name}` was not found"),
                ));
            };
            include_stack.push(name.clone());
            output.push_str(&expand_source(
                &included,
                loader,
                substitutions,
                include_stack,
                depth + 1,
            )?);
            include_stack.pop();
            continue;
        }
        output.push_str(line.as_ref());
        output.push('\n');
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
        while let Some((index, character)) = characters.next() {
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
) -> Cow<'source, str> {
    if substitutions.is_empty() {
        return Cow::Borrowed(source);
    }

    let mut output = String::with_capacity(source.len());
    let mut token_start = None;
    let mut quoted = false;
    for (index, character) in source.char_indices() {
        if character == '"' && !is_escaped_quote(source, index) {
            if let Some(start) = token_start.take() {
                let token = &source[start..index];
                output.push_str(substitutions.get(token).map_or(token, String::as_str));
            }
            quoted = !quoted;
            output.push(character);
        } else if !quoted && is_identifier_character(character) {
            token_start.get_or_insert(index);
        } else {
            if let Some(start) = token_start.take() {
                let token = &source[start..index];
                output.push_str(substitutions.get(token).map_or(token, String::as_str));
            }
            output.push(character);
        }
    }
    if let Some(start) = token_start {
        let token = &source[start..];
        output.push_str(substitutions.get(token).map_or(token, String::as_str));
    }
    Cow::Owned(output)
}

#[cfg(test)]
mod substitution_tests {
    use super::*;

    #[test]
    fn empty_substitutions_preserve_the_source() {
        let source = "اطبع \"اطبع\" ١٢";

        assert_eq!(substitute_identifiers(source, &HashMap::new()), source);
    }

    #[test]
    fn substitutions_only_replace_unquoted_identifiers() {
        let mut substitutions = HashMap::new();
        substitutions.insert("اطبع".to_owned(), "اكتب".to_owned());

        assert_eq!(
            substitute_identifiers("اطبع \"اطبع\" اطبع٢", &substitutions),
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
    while at < bytes.len() {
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
        } else {
            column += 1;
        }
        at += 1;
    }
    if let Some((comment_line, comment_column)) = comment_start {
        return Err(Diagnostic {
            span: Span {
                line: comment_line,
                column: comment_column,
            },
            message: "unterminated `*( ... )*` comment".to_owned(),
        });
    }
    String::from_utf8(output)
        .map(Cow::Owned)
        .map_err(|_| Diagnostic {
            span: Span { line: 1, column: 1 },
            message: "source is not valid UTF-8".to_owned(),
        })
}
