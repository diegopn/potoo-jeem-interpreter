use super::expressions::*;
use super::output::split_output_parts;
use super::*;

pub(super) fn parse_assignment(line: &SourceLine, text: &str) -> Result<Stmt, Diagnostic> {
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

pub(super) fn parse_lvalue(line: &SourceLine, source: &str) -> Result<LValue, Diagnostic> {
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

pub(super) fn parse_for_header(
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

pub(super) fn parse_routine_header(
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

pub(super) fn parse_parameter_type(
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

pub(super) fn parse_type(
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

pub(super) fn parse_declaration_type(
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

pub(super) fn parse_call(
    line: &SourceLine,
    source: &str,
) -> Result<Option<(String, Vec<Expr>)>, Diagnostic> {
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

pub(super) fn valid_routine_name(source: &str) -> bool {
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

pub(super) fn valid_name(source: &str) -> bool {
    valid_identifier(source) || valid_routine_name(source)
}

pub(super) fn valid_identifier(source: &str) -> bool {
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

pub(super) fn is_arabic_letter(character: char) -> bool {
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

pub(super) fn is_arabic_mark(character: char) -> bool {
    matches!(character as u32, 0x064B..=0x065F | 0x0670 | 0x06D6..=0x06ED)
}

pub(super) fn is_arabic_digit(character: char) -> bool {
    matches!(character as u32, 0x0660..=0x0669 | 0x06F0..=0x06F9)
}

pub(super) fn span(line: &SourceLine, column: usize) -> Span {
    Span {
        line: line.number,
        column,
    }
}
