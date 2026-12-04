#[derive(Clone, Debug)]
struct SourceLine {
    number: usize,
    text: String,
}

struct Parser {
    lines: Vec<SourceLine>,
    at: usize,
    declarations: HashMap<String, (Type, Span)>,
    arrays: HashMap<String, ArraySpec>,
    record_types: HashMap<u16, RecordDefinition>,
    record_names: HashMap<String, u16>,
    type_aliases: HashMap<String, TypeAlias>,
    constants: HashMap<String, Value>,
    post_condition: Option<Condition>,
    routines: HashMap<String, Routine>,
    libraries: HashSet<String>,
    local_declarations: Option<HashMap<String, (Type, Span)>>,
    local_arrays: Option<HashMap<String, ArraySpec>>,
    local_constants: Option<HashMap<String, Value>>,
    in_routine: bool,
}

pub fn parse(source: &str) -> Result<Program, Vec<Diagnostic>> {
    parse_with_library_loader(source, |_| Ok(None))
}

/// Parses a Jeem program and resolves nonstandard `أدرج` files with `loader`.
/// The loader receives a library name without its `.jeem` extension.
pub fn parse_with_library_loader<F>(source: &str, mut loader: F) -> Result<Program, Vec<Diagnostic>>
where
    F: FnMut(&str) -> Result<Option<String>, String>,
{
    let expanded = expand_source(source, &mut loader, &mut HashMap::new(), &mut Vec::new(), 0)
        .map_err(|error| vec![error])?;
    let lines = expanded
        .lines()
        .enumerate()
        .map(|(index, text)| SourceLine {
            number: index + 1,
            text: text.to_owned(),
        })
        .collect();
    let mut parser = Parser {
        lines,
        at: 0,
        declarations: HashMap::new(),
        arrays: HashMap::new(),
        record_types: HashMap::new(),
        record_names: HashMap::new(),
        type_aliases: HashMap::new(),
        constants: HashMap::new(),
        post_condition: None,
        routines: HashMap::new(),
        libraries: HashSet::new(),
        local_declarations: None,
        local_arrays: None,
        local_constants: None,
        in_routine: false,
    };
    let statements = parser.block(false).map_err(|error| vec![error])?;
    Ok(Program {
        declarations: parser.declarations,
        arrays: parser.arrays,
        record_types: parser.record_types,
        constants: parser.constants,
        routines: parser.routines,
        libraries: parser.libraries,
        statements,
    })
}

fn expand_source<F>(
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
    let uncommented = strip_multiline_comments(source)?;
    let uncommented = strip_line_comments(&uncommented);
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
        output.push_str(&line);
        output.push('\n');
    }
    Ok(output)
}

fn strip_line_comments(source: &str) -> String {
    source
        .lines()
        .map(|line| {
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
            &line[..end]
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn substitute_identifiers(source: &str, substitutions: &HashMap<String, String>) -> String {
    if substitutions.is_empty() {
        return source.to_owned();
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
    output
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

fn parse_text_constant(source: &str) -> Option<String> {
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

fn is_escaped_quote(source: &str, index: usize) -> bool {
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

fn strip_multiline_comments(source: &str) -> Result<String, Diagnostic> {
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
    String::from_utf8(output).map_err(|_| Diagnostic {
        span: Span { line: 1, column: 1 },
        message: "source is not valid UTF-8".to_owned(),
    })
}

impl Parser {
    fn block(&mut self, nested: bool) -> Result<Vec<Stmt>, Diagnostic> {
        let mut statements = Vec::new();
        while self.at < self.lines.len() {
            let line = self.lines[self.at].clone();
            let text = line.text.trim();
            if text.is_empty() || text.starts_with("!!") {
                self.at += 1;
                continue;
            }
            if text == "}" {
                if !nested {
                    return Err(diagnostic(span(&line, 1), "unexpected `}`"));
                }
                self.at += 1;
                return Ok(statements);
            }
            if nested
                && let Some(condition_source) = text.strip_prefix('}').map(str::trim_start)
                && let Some(condition_source) = condition_source.strip_prefix("حتى")
            {
                self.post_condition = Some(parse_condition(&line, condition_source.trim())?);
                self.at += 1;
                return Ok(statements);
            }
            if text == "{" {
                return Err(diagnostic(
                    span(&line, 1),
                    "unexpected `{`; expected a statement header",
                ));
            }
            if let Some(header) = text.strip_prefix("الخوارزمية ") {
                self.parse_routine(&line, header, false, nested)?;
                continue;
            }
            if let Some(header) = text.strip_prefix("التابع ") {
                self.parse_routine(&line, header, true, nested)?;
                continue;
            }
            if let Some(header) = text.strip_prefix("النوع ") {
                self.parse_type_declaration(&line, header, nested)?;
                continue;
            }
            if let Some(declaration) = text.strip_prefix("المتحول ") {
                self.declare(&line, declaration)?;
                self.at += 1;
                continue;
            }
            if let Some(constant) = text.strip_prefix("الثابت ") {
                self.declare_constant(&line, constant)?;
                self.at += 1;
                continue;
            }
            if let Some(rest) = text.strip_prefix("أجعل ") {
                statements.push(parse_assignment(&line, rest)?);
                self.at += 1;
                continue;
            }
            if let Some((name, _)) = text.split_once('=')
                && parse_lvalue(&line, name.trim()).is_ok()
            {
                statements.push(parse_assignment(&line, text)?);
                self.at += 1;
                continue;
            }
            if text == "أنتهي" {
                statements.push(Stmt::Terminate {
                    span: span(&line, 1),
                });
                self.at += 1;
                continue;
            }
            if text == "أرجع" || text.starts_with("أرجع ") {
                if !self.in_routine {
                    return Err(diagnostic(
                        span(&line, 1),
                        "`أرجع` is only valid inside an algorithm or function",
                    ));
                }
                let value = text
                    .strip_prefix("أرجع")
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .map(|value| parse_expr(&line, value))
                    .transpose()?;
                statements.push(Stmt::Return {
                    value,
                    span: span(&line, 1),
                });
                self.at += 1;
                continue;
            }
            if let Some(rest) = text.strip_prefix("أقرأ ") {
                let targets = split_output_parts(rest)
                    .into_iter()
                    .map(|target| parse_lvalue(&line, target.trim()))
                    .collect::<Result<Vec<_>, _>>()?;
                if targets.is_empty() {
                    return Err(diagnostic(
                        span(&line, 1),
                        "`أقرأ` needs at least one variable",
                    ));
                }
                statements.push(Stmt::Read {
                    targets,
                    span: span(&line, 1),
                });
                self.at += 1;
                continue;
            }
            if let Some(rest) = text.strip_prefix("أكتب ") {
                statements.push(parse_write(&line, rest)?);
                self.at += 1;
                continue;
            }
            if let Some(rest) = text.strip_prefix("أدرج ") {
                let library = parse_text_constant(rest.trim()).ok_or_else(|| {
                    diagnostic(
                        span(&line, 1),
                        "library inclusion needs a quoted library name",
                    )
                })?;
                self.register_builtin_library(&line, &library)?;
                self.libraries.insert(library);
                self.at += 1;
                continue;
            }
            if text.starts_with("أرسم ") || text.starts_with("ألون ") || text.starts_with("أنقش ")
            {
                for geometry in parse_draw_geometries(&line, text)? {
                    statements.push(Stmt::Draw {
                        geometry,
                        span: span(&line, 1),
                    });
                }
                self.at += 1;
                continue;
            }
            if let Some(rest) = text.strip_prefix("أفتح ") {
                let (name, path, mode) = if let Some((name, path)) = rest.split_once(" للقراءة من ")
                {
                    (name.trim(), path.trim(), FileMode::Read)
                } else if let Some((name, path)) = rest.split_once(" للكتابة في ") {
                    (name.trim(), path.trim(), FileMode::Write)
                } else {
                    return Err(diagnostic(
                        span(&line, 1),
                        "expected `للـقراءة من` or `للكتابة في` in file-open statement",
                    ));
                };
                if !valid_name(name) || path.is_empty() {
                    return Err(diagnostic(span(&line, 1), "invalid file-open statement"));
                }
                statements.push(Stmt::OpenFile {
                    name: name.to_owned(),
                    path: parse_expr(&line, path)?,
                    mode,
                    span: span(&line, 1),
                });
                self.at += 1;
                continue;
            }
            if let Some(rest) = text.strip_prefix("أقرأ من ") {
                let Some((name, targets)) = rest.split_once(':') else {
                    return Err(diagnostic(
                        span(&line, 1),
                        "expected `:` after file name in `أقرأ من`",
                    ));
                };
                let name = name.trim();
                if !valid_name(name) {
                    return Err(diagnostic(span(&line, 1), "invalid file variable name"));
                }
                let targets = split_output_parts(targets)
                    .into_iter()
                    .map(|target| parse_lvalue(&line, target.trim()))
                    .collect::<Result<Vec<_>, _>>()?;
                if targets.is_empty() {
                    return Err(diagnostic(
                        span(&line, 1),
                        "`أقرأ من` needs at least one target",
                    ));
                }
                statements.push(Stmt::ReadFile {
                    name: name.to_owned(),
                    targets,
                    span: span(&line, 1),
                });
                self.at += 1;
                continue;
            }
            if let Some(rest) = text.strip_prefix("أكتب في ") {
                let Some((name, values)) = rest.split_once(':') else {
                    return Err(diagnostic(
                        span(&line, 1),
                        "expected `:` after file name in `أكتب في`",
                    ));
                };
                let name = name.trim();
                if !valid_name(name) {
                    return Err(diagnostic(span(&line, 1), "invalid file variable name"));
                }
                let parts = parse_output_parts(&line, values)?;
                statements.push(Stmt::WriteFile {
                    name: name.to_owned(),
                    parts,
                    span: span(&line, 1),
                });
                self.at += 1;
                continue;
            }
            if let Some(name) = text.strip_prefix("أغلق ") {
                let name = name.trim();
                if !valid_name(name) {
                    return Err(diagnostic(span(&line, 1), "invalid file variable name"));
                }
                statements.push(Stmt::CloseFile {
                    name: name.to_owned(),
                    span: span(&line, 1),
                });
                self.at += 1;
                continue;
            }
            if let Some(rest) = text.strip_prefix("إذا ") {
                let condition = parse_condition(&line, rest)?;
                self.at += 1;
                self.open_brace()?;
                let then_body = self.block(true)?;
                self.skip_ignored();
                let else_body = if self
                    .lines
                    .get(self.at)
                    .is_some_and(|line| line.text.trim() == "وإلا")
                {
                    self.at += 1;
                    self.open_brace()?;
                    self.block(true)?
                } else {
                    Vec::new()
                };
                statements.push(Stmt::If {
                    condition,
                    then_body,
                    else_body,
                    span: span(&line, 1),
                });
                continue;
            }
            if let Some(rest) = text.strip_prefix("أكرر طالما ") {
                let condition = parse_condition(&line, rest)?;
                self.at += 1;
                self.open_brace()?;
                let body = self.block(true)?;
                statements.push(Stmt::While {
                    condition,
                    body,
                    span: span(&line, 1),
                });
                continue;
            }
            if let Some(rest) = text.strip_prefix("أكرر من ") {
                let (name, start, end, step) = parse_for_header(&line, rest)?;
                self.at += 1;
                self.open_brace()?;
                let body = self.block(true)?;
                statements.push(Stmt::For {
                    name,
                    start,
                    end,
                    step,
                    body,
                    span: span(&line, 1),
                });
                continue;
            }
            if text == "أكرر" {
                self.at += 1;
                self.open_brace()?;
                self.post_condition = None;
                let body = self.block(true)?;
                let condition = self.post_condition.take().ok_or_else(|| {
                    diagnostic(
                        span(&line, 1),
                        "postcondition loop must close with `}حتى <condition>`",
                    )
                })?;
                statements.push(Stmt::RepeatUntil {
                    condition,
                    body,
                    span: span(&line, 1),
                });
                continue;
            }
            if let Some(rest) = text.strip_prefix("أكرر ")
                && let Some(count_source) = rest.strip_suffix(" مرة")
            {
                let count = parse_expr(&line, count_source)?;
                self.at += 1;
                self.open_brace()?;
                let body = self.block(true)?;
                statements.push(Stmt::Counted {
                    count,
                    body,
                    span: span(&line, 1),
                });
                continue;
            }
            let call_source = text.strip_prefix("أنفذ ").unwrap_or(text);
            if let Some((name, arguments)) = parse_call(&line, call_source)? {
                statements.push(Stmt::Call {
                    name,
                    arguments,
                    span: span(&line, 1),
                });
                self.at += 1;
                continue;
            }
            if [
                "أرسم",
                "ألون",
                "أنقش",
                "أفتح",
                "أغلق",
                "أدرج",
                "بدل",
                "أنفذ",
                "أرجع",
                "أنتهي",
                "الخوارزمية",
                "التابع",
            ]
            .iter()
            .any(|keyword| text.starts_with(keyword))
            {
                return Err(diagnostic(
                    span(&line, 1),
                    format!(
                        "`{text}` belongs to a documented feature whose source does not provide a complete parseable form"
                    ),
                ));
            }
            return Err(diagnostic(
                span(&line, 1),
                format!("unsupported statement `{text}`"),
            ));
        }
        if nested {
            return Err(Diagnostic {
                span: Span {
                    line: self.lines.last().map_or(1, |line| line.number),
                    column: 1,
                },
                message: "expected `}` to close `أكرر طالما`".to_owned(),
            });
        }
        Ok(statements)
    }

    fn parse_routine(
        &mut self,
        line: &SourceLine,
        header: &str,
        is_function: bool,
        nested: bool,
    ) -> Result<(), Diagnostic> {
        if nested || self.in_routine {
            return Err(diagnostic(
                span(line, 1),
                "routine definitions must be at program level",
            ));
        }
        let (name, parameters, return_type) = parse_routine_header(
            line,
            header,
            is_function,
            &self.record_names,
            &self.type_aliases,
        )?;
        if self.routines.contains_key(&name)
            || self.declarations.contains_key(&name)
            || self.constants.contains_key(&name)
            || self.record_names.contains_key(&name)
            || self.type_aliases.contains_key(&name)
        {
            return Err(diagnostic(
                span(line, 1),
                format!("duplicate program name `{name}`"),
            ));
        }
        let visible_globals = self.declarations.clone();
        let visible_constants = self.constants.clone();
        let visible_arrays = self.arrays.clone();
        let mut local_declarations = HashMap::new();
        for parameter in &parameters {
            local_declarations.insert(parameter.name.clone(), (parameter.ty, span(line, 1)));
        }
        self.local_declarations = Some(local_declarations);
        self.local_arrays = Some(HashMap::new());
        self.local_constants = Some(HashMap::new());
        self.in_routine = true;
        self.at += 1;
        let routine_body = (|| {
            self.open_brace()?;
            self.block(true)
        })();
        self.in_routine = false;
        let declarations = self.local_declarations.take().unwrap_or_default();
        let arrays = self.local_arrays.take().unwrap_or_default();
        let constants = self.local_constants.take().unwrap_or_default();
        let statements = routine_body?;
        self.routines.insert(
            name.clone(),
            Routine {
                parameters,
                return_type,
                visible_globals,
                visible_constants,
                constants,
                visible_arrays,
                declarations,
                arrays,
                statements,
                span: span(line, 1),
            },
        );
        Ok(())
    }

    fn parse_type_declaration(
        &mut self,
        line: &SourceLine,
        header: &str,
        nested: bool,
    ) -> Result<(), Diagnostic> {
        let Some((name, type_source)) = header.split_once(':') else {
            return Err(diagnostic(span(line, 1), "type declaration needs `:`"));
        };
        if type_source.trim().starts_with("صفيفة") {
            if nested || self.in_routine {
                return Err(diagnostic(
                    span(line, 1),
                    "type aliases must be declared at program level",
                ));
            }
            let name = name.trim();
            if !valid_name(name)
                || self.record_names.contains_key(name)
                || self.type_aliases.contains_key(name)
                || self.declarations.contains_key(name)
                || self.constants.contains_key(name)
                || self.routines.contains_key(name)
            {
                return Err(diagnostic(
                    span(line, 1),
                    "invalid or duplicate type alias name",
                ));
            }
            let constants = self.visible_constants();
            let (ty, array_spec) = parse_declaration_type(
                line,
                type_source.trim(),
                &self.record_names,
                &self.type_aliases,
                &constants,
            )?;
            self.type_aliases
                .insert(name.to_owned(), TypeAlias { ty, array_spec });
            self.at += 1;
            return Ok(());
        }
        self.parse_record_type(line, header, nested)
    }

    fn register_builtin_library(
        &mut self,
        line: &SourceLine,
        library: &str,
    ) -> Result<(), Diagnostic> {
        match library {
            "رياضيات" => {
                for (name, value) in [
                    ("بي", Value::Real(3.141593)),
                    ("صفر", Value::Integer(0)),
                    ("أكبر_عدد_صغير", Value::Integer(1 << 15)),
                    ("أكبر_عدد_صحيح", Value::Integer(1 << 31)),
                    ("أكبر_عدد_حقيقي", Value::Real(1.7e308)),
                    ("أصغر_عدد_حقيقي", Value::Real(1.7e-308)),
                ] {
                    if self.constants.contains_key(name)
                        || self.declarations.contains_key(name)
                        || self.routines.contains_key(name)
                    {
                        return Err(diagnostic(
                            span(line, 1),
                            format!("duplicate declaration `{name}` from library `{library}`"),
                        ));
                    }
                    self.constants.insert(name.to_owned(), value);
                }
            }
            "حروف" => {
                self.insert_builtin_array_alias(
                    line,
                    "كلمة",
                    Type::CharacterArray,
                    Type::Character,
                    64,
                )?;
            }
            "ألوان" => {
                let type_id = self.insert_builtin_record(
                    line,
                    "لون",
                    [
                        ("ح", Type::Integer),
                        ("خ", Type::Integer),
                        ("ز", Type::Integer),
                    ],
                )?;
                self.insert_builtin_array_alias(
                    line,
                    "لوحة_ألوان",
                    Type::RecordArray(type_id),
                    Type::Record(type_id),
                    64,
                )?;
                self.insert_builtin_array_alias(
                    line,
                    "اسم",
                    Type::CharacterArray,
                    Type::Character,
                    255,
                )?;
                if self.constants.contains_key("عدد_الألوان_الأعظمي") {
                    return Err(diagnostic(
                        span(line, 1),
                        "duplicate color-library constant",
                    ));
                }
                self.constants
                    .insert("عدد_الألوان_الأعظمي".to_owned(), Value::Integer(64));
            }
            "الأعداد العقدية" => {
                self.insert_builtin_record(line, "عقدي", [("ح", Type::Real), ("خ", Type::Real)])?;
            }
            "المترادفات" => {}
            _ => {}
        }
        Ok(())
    }

    fn insert_builtin_record<const N: usize>(
        &mut self,
        line: &SourceLine,
        name: &str,
        field_specs: [(&str, Type); N],
    ) -> Result<u16, Diagnostic> {
        if self.record_names.contains_key(name)
            || self.type_aliases.contains_key(name)
            || self.declarations.contains_key(name)
            || self.constants.contains_key(name)
            || self.routines.contains_key(name)
        {
            return Err(diagnostic(
                span(line, 1),
                format!("duplicate type name `{name}`"),
            ));
        }
        let type_id = self
            .record_types
            .keys()
            .copied()
            .max()
            .unwrap_or(0)
            .checked_add(1)
            .ok_or_else(|| diagnostic(span(line, 1), "too many record types"))?;
        let fields = field_specs
            .into_iter()
            .map(|(name, ty)| {
                (
                    name.to_owned(),
                    RecordField {
                        ty,
                        array_spec: None,
                    },
                )
            })
            .collect();
        self.record_names.insert(name.to_owned(), type_id);
        self.record_types.insert(
            type_id,
            RecordDefinition {
                name: name.to_owned(),
                fields,
            },
        );
        Ok(type_id)
    }

    fn insert_builtin_array_alias(
        &mut self,
        line: &SourceLine,
        name: &str,
        ty: Type,
        element_type: Type,
        length: usize,
    ) -> Result<(), Diagnostic> {
        if self.type_aliases.contains_key(name)
            || self.record_names.contains_key(name)
            || self.declarations.contains_key(name)
            || self.constants.contains_key(name)
            || self.routines.contains_key(name)
        {
            return Err(diagnostic(
                span(line, 1),
                format!("duplicate type alias `{name}`"),
            ));
        }
        self.type_aliases.insert(
            name.to_owned(),
            TypeAlias {
                ty,
                array_spec: Some(ArraySpec {
                    element_type,
                    dimensions: vec![length],
                }),
            },
        );
        Ok(())
    }

    fn parse_record_type(
        &mut self,
        line: &SourceLine,
        header: &str,
        nested: bool,
    ) -> Result<(), Diagnostic> {
        if nested || self.in_routine {
            return Err(diagnostic(
                span(line, 1),
                "record types must be declared at program level",
            ));
        }
        let Some((name, kind_source)) = header.split_once(':') else {
            return Err(diagnostic(
                span(line, 1),
                "record type header needs `: مركب`, `سجل`, `كيان`, or `وحدة`",
            ));
        };
        let name = name.trim();
        if !valid_name(name)
            || self.record_names.contains_key(name)
            || self.type_aliases.contains_key(name)
            || self.declarations.contains_key(name)
            || self.constants.contains_key(name)
            || self.routines.contains_key(name)
        {
            return Err(diagnostic(
                span(line, 1),
                "invalid or duplicate record type name",
            ));
        }

        self.at += 1;
        let mut kind = kind_source.trim().to_owned();
        if kind.is_empty() {
            self.skip_ignored();
            let kind_line = self.lines.get(self.at).ok_or_else(|| {
                diagnostic(span(line, 1), "record type needs a record body marker")
            })?;
            kind = kind_line.text.trim().to_owned();
            self.at += 1;
        }
        let inline_open = kind.ends_with('{');
        if inline_open {
            kind.pop();
            kind = kind.trim().to_owned();
        }
        if !matches!(kind.as_str(), "مركب" | "سجل" | "كيان" | "وحدة") {
            return Err(diagnostic(
                span(line, 1),
                "record body marker must be `مركب`, `سجل`, `كيان`, or `وحدة`",
            ));
        }
        if !inline_open {
            self.open_brace()?;
        }

        let mut fields = HashMap::new();
        let mut closed = false;
        while self.at < self.lines.len() {
            let field_line = self.lines[self.at].clone();
            let text = field_line.text.trim();
            if text.is_empty() || text.starts_with("!!") {
                self.at += 1;
                continue;
            }
            if text == "}" {
                self.at += 1;
                closed = true;
                break;
            }
            let Some((field_names, type_source)) = text.split_once(':') else {
                return Err(diagnostic(
                    span(&field_line, 1),
                    "record field declaration needs `: <type>`",
                ));
            };
            let constants = self.visible_constants();
            let (ty, array_spec) = parse_declaration_type(
                &field_line,
                type_source.trim(),
                &self.record_names,
                &self.type_aliases,
                &constants,
            )?;
            for field_name in field_names.split(['،', ',']).map(str::trim) {
                if !valid_name(field_name) {
                    return Err(diagnostic(
                        span(&field_line, 1),
                        "invalid record field name",
                    ));
                }
                if fields
                    .insert(
                        field_name.to_owned(),
                        RecordField {
                            ty,
                            array_spec: array_spec.clone(),
                        },
                    )
                    .is_some()
                {
                    return Err(diagnostic(
                        span(&field_line, 1),
                        format!("duplicate record field `{field_name}`"),
                    ));
                }
            }
            self.at += 1;
        }
        if !closed {
            return Err(diagnostic(
                span(line, 1),
                "record type is missing its closing `}`",
            ));
        }
        if fields.is_empty() {
            return Err(diagnostic(
                span(line, 1),
                "record type needs at least one field",
            ));
        }
        let type_id = self
            .record_types
            .keys()
            .copied()
            .max()
            .unwrap_or(0)
            .checked_add(1)
            .ok_or_else(|| diagnostic(span(line, 1), "too many record types"))?;
        self.record_names.insert(name.to_owned(), type_id);
        self.record_types.insert(
            type_id,
            RecordDefinition {
                name: name.to_owned(),
                fields,
            },
        );
        Ok(())
    }

    fn declare(&mut self, line: &SourceLine, declaration: &str) -> Result<(), Diagnostic> {
        let Some((names, type_name)) = declaration.split_once(':') else {
            return Err(diagnostic(
                span(line, 1),
                "expected `:` and a documented type in variable declaration",
            ));
        };
        let constants = self.visible_constants();
        let (ty, array_spec) = parse_declaration_type(
            line,
            type_name.trim(),
            &self.record_names,
            &self.type_aliases,
            &constants,
        )?;
        for name in names.split(['،', ',']).map(str::trim) {
            if !valid_name(name) {
                return Err(diagnostic(span(line, 1), "invalid Arabic variable name"));
            }
            let collision = self.constants.contains_key(name)
                || self.record_names.contains_key(name)
                || self.type_aliases.contains_key(name)
                || self
                    .local_constants
                    .as_ref()
                    .is_some_and(|constants| constants.contains_key(name))
                || self.routines.contains_key(name);
            let duplicate = if let Some(locals) = &mut self.local_declarations {
                let duplicate = locals
                    .insert(name.to_owned(), (ty, span(line, 1)))
                    .is_some();
                if let Some(spec) = &array_spec {
                    self.local_arrays
                        .get_or_insert_with(HashMap::new)
                        .insert(name.to_owned(), spec.clone());
                }
                duplicate
            } else {
                let duplicate = self
                    .declarations
                    .insert(name.to_owned(), (ty, span(line, 1)))
                    .is_some();
                if let Some(spec) = &array_spec {
                    self.arrays.insert(name.to_owned(), spec.clone());
                }
                duplicate
            };
            if collision || duplicate {
                return Err(diagnostic(
                    span(line, 1),
                    format!("duplicate variable declaration `{name}`"),
                ));
            }
        }
        Ok(())
    }

    fn declare_constant(&mut self, line: &SourceLine, declaration: &str) -> Result<(), Diagnostic> {
        let Some((name, value_source)) = declaration.split_once('=') else {
            return Err(diagnostic(
                span(line, 1),
                "expected `=` in constant declaration",
            ));
        };
        let name = name.trim();
        if !valid_name(name) {
            return Err(diagnostic(span(line, 1), "invalid Arabic constant name"));
        }
        if self.declarations.contains_key(name)
            || self.record_names.contains_key(name)
            || self.type_aliases.contains_key(name)
            || self
                .local_declarations
                .as_ref()
                .is_some_and(|locals| locals.contains_key(name))
            || self.constants.contains_key(name)
            || self
                .local_constants
                .as_ref()
                .is_some_and(|constants| constants.contains_key(name))
            || self.routines.contains_key(name)
        {
            return Err(diagnostic(
                span(line, 1),
                format!("duplicate declaration `{name}`"),
            ));
        }
        let expression = parse_expr(line, value_source.trim())?;
        let mut visible_constants = self.constants.clone();
        if let Some(local_constants) = &self.local_constants {
            visible_constants.extend(local_constants.clone());
        }
        let value = eval_constant_expression(&expression, &visible_constants)
            .map_err(|error| diagnostic(span(line, 1), error))?;
        if let Some(local_constants) = &mut self.local_constants {
            local_constants.insert(name.to_owned(), value);
        } else {
            self.constants.insert(name.to_owned(), value);
        }
        Ok(())
    }

    fn skip_ignored(&mut self) {
        while let Some(line) = self.lines.get(self.at) {
            let text = line.text.trim();
            if text.is_empty() || text.starts_with("!!") {
                self.at += 1;
            } else {
                break;
            }
        }
    }

    fn visible_constants(&self) -> HashMap<String, Value> {
        let mut visible = self.constants.clone();
        if let Some(local) = &self.local_constants {
            visible.extend(local.clone());
        }
        visible
    }

    fn open_brace(&mut self) -> Result<(), Diagnostic> {
        while self.at < self.lines.len() {
            let line = &self.lines[self.at];
            let text = line.text.trim();
            if text.is_empty() || text.starts_with("!!") {
                self.at += 1;
                continue;
            }
            if text == "{" {
                self.at += 1;
                return Ok(());
            }
            return Err(diagnostic(
                span(line, 1),
                "expected `{` on a separate line after the block header",
            ));
        }
        Err(Diagnostic {
            span: Span {
                line: self.lines.last().map_or(1, |line| line.number),
                column: 1,
            },
            message: "expected `{` after block header".to_owned(),
        })
    }
}

fn parse_assignment(line: &SourceLine, text: &str) -> Result<Stmt, Diagnostic> {
    let Some((name, expression)) = text.split_once('=') else {
        return Err(diagnostic(
            span(line, 1),
            "expected `=` in `أجعل` assignment",
        ));
    };
    let target = parse_lvalue(line, name.trim())?;
    Ok(Stmt::Assign {
        target,
        value: parse_expr(line, expression)?,
        span: span(line, 1),
    })
}

fn parse_lvalue(line: &SourceLine, source: &str) -> Result<LValue, Diagnostic> {
    let source = source.trim();
    if let Some(open) = source.find('[') {
        let Some(close) = matching_delimiter(source, open, '[', ']') else {
            return Err(diagnostic(span(line, 1), "array index is not closed"));
        };
        let name = source[..open].trim();
        let suffix = source[close + 1..].trim();
        if !valid_name(name) {
            return Err(diagnostic(span(line, 1), "invalid array element reference"));
        }
        let indexes = split_output_parts(&source[open + 1..close])
            .into_iter()
            .map(|index| parse_expr(line, index.trim()))
            .collect::<Result<Vec<_>, _>>()?;
        if indexes.is_empty() {
            return Err(diagnostic(span(line, 1), "array reference needs an index"));
        }
        if !suffix.is_empty() {
            let field_source = suffix
                .strip_prefix('.')
                .ok_or_else(|| diagnostic(span(line, 1), "invalid indexed field reference"))?;
            let fields = parse_field_suffix(field_source)
                .ok_or_else(|| diagnostic(span(line, 1), "invalid indexed field path"))?;
            return Ok(LValue::IndexedField {
                name: name.to_owned(),
                indexes,
                fields,
                span: span(line, 1),
            });
        }
        return Ok(LValue::Index {
            name: name.to_owned(),
            indexes,
            span: span(line, 1),
        });
    }
    if let Some((name, fields)) = parse_field_path(source)
        && !fields.is_empty()
    {
        return Ok(LValue::Field {
            name,
            fields,
            span: span(line, 1),
        });
    }
    if !valid_name(source) {
        return Err(diagnostic(
            span(line, 1),
            "expected an Arabic variable name",
        ));
    }
    Ok(LValue::Variable {
        name: source.to_owned(),
        span: span(line, 1),
    })
}

fn parse_for_header(
    line: &SourceLine,
    source: &str,
) -> Result<(String, Expr, Expr, Option<Expr>), Diagnostic> {
    let Some((initialization, range)) = source.split_once("إلى") else {
        return Err(diagnostic(
            span(line, 1),
            "expected `إلى` in a range-loop header",
        ));
    };
    let Some((name, start)) = initialization.split_once('=') else {
        return Err(diagnostic(
            span(line, 1),
            "expected `<variable> = <start>` after `أكرر من`",
        ));
    };
    let name = name.trim();
    if !valid_name(name) {
        return Err(diagnostic(span(line, 1), "invalid range-loop variable"));
    }
    let (end, step) = match range.split_once("بخطوة") {
        Some((end, step)) => (end.trim(), Some(parse_expr(line, step.trim())?)),
        None => (range.trim(), None),
    };
    if end.is_empty() {
        return Err(diagnostic(span(line, 1), "expected an inclusive range end"));
    }
    Ok((
        name.to_owned(),
        parse_expr(line, start.trim())?,
        parse_expr(line, end)?,
        step,
    ))
}

fn parse_routine_header(
    line: &SourceLine,
    source: &str,
    is_function: bool,
    record_names: &HashMap<String, u16>,
    type_aliases: &HashMap<String, TypeAlias>,
) -> Result<(String, Vec<Parameter>, Option<Type>), Diagnostic> {
    let Some(open) = source.find('(') else {
        return Err(diagnostic(
            span(line, 1),
            "routine header needs a parameter list",
        ));
    };
    let Some(close) = matching_paren(source, open) else {
        return Err(diagnostic(
            span(line, 1),
            "routine parameter list is not closed",
        ));
    };
    let name = source[..open].trim();
    if !valid_routine_name(name) {
        return Err(diagnostic(span(line, 1), "invalid routine name"));
    }
    let suffix = source[close + 1..].trim();
    let return_type = if is_function {
        let (_, ty) = suffix
            .split_once("-->")
            .or_else(|| suffix.split_once("->"))
            .or_else(|| suffix.split_once('→'))
            .ok_or_else(|| diagnostic(span(line, 1), "function header needs `-> <type>`"))?;
        let ty = parse_type(line, ty.trim(), record_names, type_aliases)?;
        if !matches!(
            ty,
            Type::Integer
                | Type::SmallInteger
                | Type::Real
                | Type::Logical
                | Type::Character
                | Type::Record(_)
        ) {
            return Err(diagnostic(
                span(line, 1),
                "function return type must be scalar",
            ));
        }
        Some(ty)
    } else {
        if !suffix.is_empty() {
            return Err(diagnostic(
                span(line, 1),
                "algorithm header cannot have a return type",
            ));
        }
        None
    };
    let mut parameters = Vec::new();
    let mut pending_names = Vec::new();
    let normalized = source[open + 1..close]
        .replace(" – ", ";")
        .replace(" - ", ";");
    for group in normalized.split(';') {
        for part in group.split(['،', ',']).map(str::trim) {
            if part.is_empty() {
                continue;
            }
            if let Some((names, ty)) = part.split_once(':') {
                let ty = parse_parameter_type(line, ty.trim(), record_names, type_aliases)?;
                let mut all_names = std::mem::take(&mut pending_names);
                all_names.extend(names.split(['،', ',']).map(str::trim).map(str::to_owned));
                for raw_name in all_names {
                    let (constant, name) = match raw_name.strip_prefix("الثابت ") {
                        Some(name) => (true, name.trim()),
                        None => (false, raw_name.trim()),
                    };
                    if !valid_name(name) {
                        return Err(diagnostic(span(line, 1), "invalid routine parameter name"));
                    }
                    parameters.push(Parameter {
                        name: name.to_owned(),
                        ty,
                        constant,
                    });
                }
            } else {
                pending_names.push(part.to_owned());
            }
        }
    }
    if !pending_names.is_empty() {
        return Err(diagnostic(
            span(line, 1),
            "routine parameter group needs a type",
        ));
    }
    let mut seen = HashMap::new();
    for parameter in &parameters {
        if seen.insert(parameter.name.as_str(), ()).is_some() {
            return Err(diagnostic(span(line, 1), "duplicate routine parameter"));
        }
    }
    Ok((name.to_owned(), parameters, return_type))
}

fn parse_parameter_type(
    line: &SourceLine,
    source: &str,
    record_names: &HashMap<String, u16>,
    type_aliases: &HashMap<String, TypeAlias>,
) -> Result<Type, Diagnostic> {
    if let Some(rest) = source.strip_prefix("صفيفة") {
        let element_type = rest.trim().strip_prefix("من ").ok_or_else(|| {
            diagnostic(
                span(line, 1),
                "array parameter type needs `صفيفة من <element type>`",
            )
        })?;
        let element_type = parse_type(line, element_type.trim(), record_names, type_aliases)?;
        return array_type(element_type).ok_or_else(|| {
            diagnostic(
                span(line, 1),
                "array parameters need a supported scalar element type",
            )
        });
    }
    parse_type(line, source, record_names, type_aliases)
}

fn parse_type(
    line: &SourceLine,
    name: &str,
    record_names: &HashMap<String, u16>,
    type_aliases: &HashMap<String, TypeAlias>,
) -> Result<Type, Diagnostic> {
    if let Some(type_id) = record_names.get(name) {
        return Ok(Type::Record(*type_id));
    }
    if let Some(alias) = type_aliases.get(name) {
        return Ok(alias.ty);
    }
    match name {
        "صحيح" => Ok(Type::Integer),
        "صغير" => Ok(Type::SmallInteger),
        "حقيقي" => Ok(Type::Real),
        "منطقي" => Ok(Type::Logical),
        "حرف" => Ok(Type::Character),
        "مؤشر" => Ok(Type::Pointer),
        "ملف" => Ok(Type::File),
        other => Err(diagnostic(
            span(line, 1),
            format!("type `{other}` has no executable definition in this profile"),
        )),
    }
}

fn parse_declaration_type(
    line: &SourceLine,
    source: &str,
    record_names: &HashMap<String, u16>,
    type_aliases: &HashMap<String, TypeAlias>,
    constants: &HashMap<String, Value>,
) -> Result<(Type, Option<ArraySpec>), Diagnostic> {
    if let Some(alias) = type_aliases.get(source) {
        return Ok((alias.ty, alias.array_spec.clone()));
    }
    if let Some(rest) = source.strip_prefix("صفيفة") {
        let rest = rest.trim_start();
        if !rest.starts_with('[') {
            return Err(diagnostic(
                span(line, 1),
                "array declaration needs a size in square brackets",
            ));
        }
        let Some(close) = matching_delimiter(rest, 0, '[', ']') else {
            return Err(diagnostic(span(line, 1), "array size list is not closed"));
        };
        let dimensions = split_output_parts(&rest[1..close])
            .into_iter()
            .map(|size| {
                let expression = parse_expr(line, size.trim())?;
                let dimension = eval_constant_expression(&expression, constants)
                    .map_err(|message| diagnostic(span(line, 1), message))?;
                match dimension {
                    Value::Integer(size) => usize::try_from(size)
                        .ok()
                        .filter(|size| *size > 0)
                        .ok_or_else(|| {
                            diagnostic(span(line, 1), "array sizes must be positive integers")
                        }),
                    _ => Err(diagnostic(
                        span(line, 1),
                        "array sizes must be integer constant expressions",
                    )),
                }
            })
            .collect::<Result<Vec<_>, _>>()?;
        let element_source = rest[close + 1..]
            .trim()
            .strip_prefix("من ")
            .ok_or_else(|| diagnostic(span(line, 1), "array type needs `من <element type>`"))?;
        let element_type = parse_type(line, element_source.trim(), record_names, type_aliases)?;
        let ty = array_type(element_type).ok_or_else(|| {
            diagnostic(span(line, 1), "arrays of this element type are not defined")
        })?;
        let size = dimensions
            .iter()
            .try_fold(1usize, |product, dimension| product.checked_mul(*dimension));
        if size.is_none_or(|size| size > 1_000_000) {
            return Err(diagnostic(
                span(line, 1),
                "array allocation size is too large",
            ));
        }
        return Ok((
            ty,
            Some(ArraySpec {
                element_type,
                dimensions,
            }),
        ));
    }
    let ty = match source {
        "صحيح" => Type::Integer,
        "صغير" => Type::SmallInteger,
        "حقيقي" => Type::Real,
        "منطقي" => Type::Logical,
        "حرف" => Type::Character,
        "مؤشر" => Type::Pointer,
        "ملف" => Type::File,
        other => {
            return record_names
                .get(other)
                .copied()
                .map(|type_id| (Type::Record(type_id), None))
                .ok_or_else(|| {
                    diagnostic(
                        span(line, 1),
                        format!("type `{other}` has no source-backed declaration form"),
                    )
                });
        }
    };
    Ok((ty, None))
}

fn parse_call(line: &SourceLine, source: &str) -> Result<Option<(String, Vec<Expr>)>, Diagnostic> {
    let source = source.trim();
    let Some(open) = source.find('(') else {
        return Ok(None);
    };
    let Some(close) = matching_paren(source, open) else {
        return Err(diagnostic(
            span(line, 1),
            "call argument list is not closed",
        ));
    };
    if !source[close + 1..].trim().is_empty() {
        return Ok(None);
    }
    let name = source[..open].trim();
    if !valid_routine_name(name) && !is_builtin_name(name) {
        return Ok(None);
    }
    let arguments = split_output_parts(&source[open + 1..close])
        .into_iter()
        .map(str::trim)
        .filter(|argument| !argument.is_empty())
        .map(|argument| parse_expr(line, argument))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Some((name.to_owned(), arguments)))
}

fn valid_routine_name(source: &str) -> bool {
    if valid_identifier(source) {
        return true;
    }
    let mut has_identifier = false;
    for word in source.split_whitespace() {
        if valid_identifier(word) {
            has_identifier = true;
        } else if normalize_digits(word).parse::<u64>().is_err() {
            return false;
        }
    }
    has_identifier && !source.trim().is_empty()
}

fn valid_name(source: &str) -> bool {
    valid_identifier(source) || valid_routine_name(source)
}

fn is_builtin_name(name: &str) -> bool {
    matches!(
        name,
        "جب" | "تجب"
            | "جذر"
            | "لغ"
            | "ظل"
            | "تظل"
            | "باقي"
            | "تدوير"
            | "عجب"
            | "عتجب"
            | "عظل"
            | "حدس"
            | "حدع"
            | "جديد"
            | "صحيح"
            | "أبجدي"
            | "عكس"
            | "طول_الكلمة"
            | "أنسخ_كلمة"
            | "نسخ_كلمة"
            | "أقارن_كلمتين"
            | "أقرأ_لوحة_ألوان"
            | "أنتقي_اللون"
            | "أجعل_عقدي"
            | "أجمع_عقدي"
            | "أضرب_عقدي"
            | "مرافق_عقدي"
            | "طويلة_عقدي"
            | "أرسم_عقدي"
            | "أقرأ_عقدي"
            | "أكتب_عقدي"
    )
}

fn parse_draw_geometries(line: &SourceLine, source: &str) -> Result<Vec<DrawGeometry>, Diagnostic> {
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

fn strip_drawing_separator(source: &str) -> &str {
    source
        .trim_start()
        .strip_prefix('،')
        .or_else(|| source.trim_start().strip_prefix(','))
        .map(str::trim_start)
        .unwrap_or_else(|| source.trim_start())
}

fn parse_draw_geometry(line: &SourceLine, source: &str) -> Result<DrawGeometry, Diagnostic> {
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

fn parse_coordinate_pair(line: &SourceLine, source: &str) -> Result<(Expr, Expr), Diagnostic> {
    let (pair, rest) = parse_coordinate_pair_prefix(line, source)?;
    if !rest.is_empty() {
        return Err(diagnostic(
            span(line, 1),
            "unexpected text after coordinates",
        ));
    }
    Ok(pair)
}

fn parse_coordinate_pair_prefix<'a>(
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

fn parse_coordinate_pair_after_connector(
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

fn parse_three_points(line: &SourceLine, source: &str) -> Result<[(Expr, Expr); 3], Diagnostic> {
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

fn parse_color_triplet_prefix<'a>(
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

fn parse_write(line: &SourceLine, text: &str) -> Result<Stmt, Diagnostic> {
    let parts = parse_output_parts(line, text)?;
    Ok(Stmt::Write {
        parts,
        span: span(line, 1),
    })
}

fn parse_output_parts(line: &SourceLine, text: &str) -> Result<Vec<OutputPart>, Diagnostic> {
    let mut parts = Vec::new();
    for part in split_output_parts(text) {
        let part = part.trim();
        if part == "سطر" {
            parts.push(OutputPart::Newline);
        } else if part.starts_with('"') && part.ends_with('"') && part.len() >= 2 {
            let text = parse_text_constant(part).ok_or_else(|| {
                diagnostic(
                    span(line, 1),
                    "nested quotes are unsupported in output statements",
                )
            })?;
            parts.push(OutputPart::Text(text));
        } else {
            parts.push(OutputPart::Expression(parse_expr(line, part)?));
        }
    }
    if parts.is_empty() {
        return Err(diagnostic(
            span(line, 1),
            "output statement needs at least one item",
        ));
    }
    Ok(parts)
}

fn split_output_parts(text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut parenthesis_depth = 0usize;
    let mut bracket_depth = 0usize;
    let mut quoted = false;
    for (index, character) in text.char_indices() {
        if character == '"' && !is_escaped_quote(text, index) {
            quoted = !quoted;
        } else if !quoted && character == '(' {
            parenthesis_depth += 1;
        } else if !quoted && character == ')' {
            parenthesis_depth = parenthesis_depth.saturating_sub(1);
        } else if !quoted && character == '[' {
            bracket_depth += 1;
        } else if !quoted && character == ']' {
            bracket_depth = bracket_depth.saturating_sub(1);
        } else if !quoted
            && parenthesis_depth == 0
            && bracket_depth == 0
            && matches!(character, ',' | '،')
        {
            parts.push(&text[start..index]);
            start = index + character.len_utf8();
        }
    }
    parts.push(&text[start..]);
    parts
}

fn parse_expr(line: &SourceLine, source: &str) -> Result<Expr, Diagnostic> {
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

fn parse_atom(line: &SourceLine, source: &str) -> Result<Expr, Diagnostic> {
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

fn parse_field_path(source: &str) -> Option<(String, Vec<String>)> {
    let parts = source.split('.').map(str::trim).collect::<Vec<_>>();
    if parts.len() < 2 || !valid_name(parts[0]) {
        return None;
    }
    Some((
        parts[0].to_owned(),
        parse_field_suffix(&source[source.find('.')? + 1..])?,
    ))
}

fn parse_field_suffix(source: &str) -> Option<Vec<String>> {
    let fields = source.split('.').map(str::trim).collect::<Vec<_>>();
    if fields.is_empty() || fields.iter().any(|field| !valid_name(field)) {
        return None;
    }
    Some(fields.into_iter().map(str::to_owned).collect())
}

fn parse_condition(line: &SourceLine, source: &str) -> Result<Condition, Diagnostic> {
    Ok(Condition::Expression(parse_expr(line, source)?))
}

fn find_top_level_operator(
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

fn has_word_boundaries(source: &str, start: usize, width: usize) -> bool {
    let before = source[..start].chars().next_back();
    let after = source[start + width..].chars().next();
    before.is_none_or(char::is_whitespace) && after.is_none_or(char::is_whitespace)
}

fn matching_paren(source: &str, open: usize) -> Option<usize> {
    matching_delimiter(source, open, '(', ')')
}

fn matching_delimiter(source: &str, open: usize, opening: char, closing: char) -> Option<usize> {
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

fn valid_identifier(source: &str) -> bool {
    const RESERVED: &[&str] = &[
        "النوع",
        "المتحول",
        "الثابت",
        "الخوارزمية",
        "التابع",
        "أجعل",
        "أكتب",
        "أقرأ",
        "أرسم",
        "ألون",
        "أنقش",
        "أنفذ",
        "أكرر",
        "إذا",
        "أرجع",
        "أنتهي",
        "أفتح",
        "أغلق",
        "أدرج",
        "بدل",
        "في",
        "عند",
        "طالما",
        "من",
        "إلى",
        "حتى",
        "وإلا",
        "صحيح",
        "حقيقي",
        "صغير",
        "منطقي",
        "حرف",
        "ملف",
        "صفيفة",
        "مركب",
        "صنف",
        "وحدة",
        "مؤشر",
        "نفي",
        "صواب",
        "خطأ",
        "سطر",
        "الورقة",
        "مرة",
        "بخطوة",
        "للقراءة",
        "للكتابة",
        "النقطة",
        "مستقيم",
        "دائرة",
        "مستطيل",
        "مثلث",
        "إهليلج",
        "مركزها",
        "قطرها",
        "مركزه",
        "قطريه",
        "رؤوسه",
        "باللون",
        "بدقة",
        "جب",
        "تجب",
        "جذر",
        "لغ",
        "عجب",
        "عتجب",
        "عظل",
        "حدس",
        "حدع",
        "جديد",
        "صحيح",
    ];
    if RESERVED.contains(&source) {
        return false;
    }
    let mut characters = source.chars();
    let Some(first) = characters.next() else {
        return false;
    };
    is_arabic_letter(first)
        && characters.all(|character| {
            is_arabic_letter(character)
                || is_arabic_mark(character)
                || character == '_'
                || character.is_ascii_digit()
                || is_arabic_digit(character)
        })
}

fn is_arabic_letter(character: char) -> bool {
    matches!(
        character as u32,
        0x0621..=0x063A
            | 0x0641..=0x064A
            | 0x066E..=0x066F
            | 0x0671..=0x06D3
            | 0x06D5
            | 0x06EE..=0x06EF
            | 0x0750..=0x077F
            | 0x08A0..=0x08C9
    )
}

fn is_jeem_alphabetic_letter(character: char) -> bool {
    matches!(character as u32, 0x0621..=0x063A | 0x0641..=0x064A)
}

fn is_arabic_mark(character: char) -> bool {
    matches!(character as u32, 0x064B..=0x065F | 0x0670 | 0x06D6..=0x06ED)
}

fn is_arabic_digit(character: char) -> bool {
    matches!(character as u32, 0x0660..=0x0669 | 0x06F0..=0x06F9)
}

fn normalize_digits(source: &str) -> String {
    source
        .chars()
        .map(|character| match character as u32 {
            0x0660..=0x0669 => char::from(b'0' + (character as u32 - 0x0660) as u8),
            0x06F0..=0x06F9 => char::from(b'0' + (character as u32 - 0x06F0) as u8),
            _ => character,
        })
        .collect()
}

fn span(line: &SourceLine, column: usize) -> Span {
    Span {
        line: line.number,
        column,
    }
}

fn diagnostic(span: Span, message: impl Into<String>) -> Diagnostic {
    Diagnostic {
        span,
        message: message.into(),
    }
}
