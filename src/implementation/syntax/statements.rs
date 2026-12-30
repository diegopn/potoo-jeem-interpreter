use super::drawing::parse_draw_geometries;
use super::expressions::*;
use super::grammar::*;
use super::output::{parse_output_parts, parse_write, split_output_parts};
use super::*;

impl Parser<'_> {
    pub(super) fn block(&mut self, nested: bool) -> Result<Vec<Stmt>, Diagnostic> {
        self.block_until(nested, false)
    }

    fn block_until(
        &mut self,
        nested: bool,
        accepts_postcondition: bool,
    ) -> Result<Vec<Stmt>, Diagnostic> {
        if self.block_depth >= MAX_BLOCK_DEPTH {
            return Err(diagnostic(
                Span {
                    line: self.at + 1,
                    column: 1,
                },
                "block nesting limit exceeded",
            ));
        }
        self.block_depth += 1;
        let result = self.block_until_inner(nested, accepts_postcondition);
        self.block_depth -= 1;
        result
    }

    fn block_until_inner(
        &mut self,
        nested: bool,
        accepts_postcondition: bool,
    ) -> Result<Vec<Stmt>, Diagnostic> {
        let mut statements = Vec::new();
        while self.at < self.lines.len() {
            let mut line = self.lines[self.at].clone();
            line.nesting = self.block_depth - 1;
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
                if !accepts_postcondition {
                    return Err(diagnostic(
                        span(&line, 1),
                        "postcondition can only close a repeat block",
                    ));
                }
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
            if let Some(rest) = text.strip_prefix("أدرج ") {
                let library = parse_text_constant(rest.trim()).ok_or_else(|| {
                    diagnostic(
                        span(&line, 1),
                        "library inclusion needs a quoted library name",
                    )
                })?;
                self.register_builtin_library(&line, &library)?;
                if library == "ألوان" {
                    self.constant_spans
                        .entry("عدد_الألوان_الأعظمي".to_owned())
                        .or_insert(span(&line, 1));
                }
                self.library_spans
                    .entry(library.clone())
                    .or_insert(span(&line, 1));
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
                if let Some((condition, then_body, else_body)) =
                    parse_inline_if(&line, rest, self.in_routine)?
                {
                    statements.push(Stmt::If {
                        condition,
                        then_body,
                        else_body,
                        span: span(&line, 1),
                    });
                    self.at += 1;
                    continue;
                }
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
                let body = self.block_until(true, true)?;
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
            if let Some((name, arguments)) = parse_call(&line, call_source, 0)? {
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
                source: None,
                span: Span {
                    line: self.lines.last().map_or(1, |line| line.number),
                    column: 1,
                },
                message: "expected `}` to close `أكرر طالما`".to_owned(),
            });
        }
        Ok(statements)
    }
}

fn top_level_word<'a>(source: &'a str, words: &[&str]) -> Option<(usize, &'a str)> {
    let mut quoted = false;
    let mut depth = 0usize;
    let mut literal_end = 0;
    for (index, character) in source.char_indices() {
        if index < literal_end {
            continue;
        }
        if !quoted && let Some(end) = character_literal_end(source, index) {
            literal_end = end;
            continue;
        }
        if character == '"' && !is_escaped_quote(source, index) {
            quoted = !quoted;
        } else if !quoted {
            match character {
                '(' | '[' => depth += 1,
                ')' | ']' => depth = depth.saturating_sub(1),
                _ if depth == 0 && index > 0 && source[..index].ends_with(char::is_whitespace) => {
                    for &word in words {
                        if let Some(rest) = source[index..].strip_prefix(word)
                            && (rest.is_empty() || rest.starts_with(char::is_whitespace))
                        {
                            return Some((index, &source[index..index + word.len()]));
                        }
                    }
                }
                _ => {}
            }
        }
    }
    None
}

fn parse_inline_if(
    line: &SourceLine,
    source: &str,
    in_routine: bool,
) -> Result<Option<(Condition, Vec<Stmt>, Vec<Stmt>)>, Diagnostic> {
    let Some((at, _)) = top_level_word(source, &["أكتب", "أجعل", "أقرأ", "أنفذ", "أرجع", "أنتهي"])
    else {
        return Ok(None);
    };
    let condition = parse_condition(line, source[..at].trim())?;
    let body = source[at..].trim();
    let (then_source, else_source) = match top_level_word(body, &["وإلا"]) {
        Some((at, word)) => (body[..at].trim(), Some(body[at + word.len()..].trim())),
        None => (body, None),
    };
    let then_body = vec![parse_inline_statement(line, then_source, in_routine)?];
    let else_body = else_source
        .map(|source| {
            parse_inline_statement(line, source, in_routine).map(|statement| vec![statement])
        })
        .transpose()?
        .unwrap_or_default();
    Ok(Some((condition, then_body, else_body)))
}

fn parse_inline_statement(
    line: &SourceLine,
    source: &str,
    in_routine: bool,
) -> Result<Stmt, Diagnostic> {
    if let Some(rest) = source.strip_prefix("أكتب ") {
        return parse_write(line, rest);
    }
    if let Some(rest) = source.strip_prefix("أجعل ") {
        return parse_assignment(line, rest);
    }
    if let Some(rest) = source.strip_prefix("أقرأ ") {
        let targets = split_output_parts(rest)
            .into_iter()
            .map(|target| parse_lvalue(line, target.trim()))
            .collect::<Result<Vec<_>, _>>()?;
        return Ok(Stmt::Read {
            targets,
            span: span(line, 1),
        });
    }
    if source == "أنتهي" {
        return Ok(Stmt::Terminate {
            span: span(line, 1),
        });
    }
    if in_routine && (source == "أرجع" || source.starts_with("أرجع ")) {
        let value = source
            .strip_prefix("أرجع")
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(|value| parse_expr(line, value))
            .transpose()?;
        return Ok(Stmt::Return {
            value,
            span: span(line, 1),
        });
    }
    let call = source.strip_prefix("أنفذ ").unwrap_or(source);
    if let Some((name, arguments)) = parse_call(line, call, 0)? {
        return Ok(Stmt::Call {
            name,
            arguments,
            span: span(line, 1),
        });
    }
    Err(diagnostic(
        span(line, 1),
        "unsupported inline conditional statement",
    ))
}
