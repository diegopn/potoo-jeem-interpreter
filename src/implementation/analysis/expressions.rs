use super::*;

pub(super) fn expression_type(
    expression: &Expr,
    declarations: &HashMap<String, (Type, Span)>,
    constants: &HashMap<String, Value>,
    routines: &HashMap<String, Routine>,
    record_types: &HashMap<u16, RecordDefinition>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<Type> {
    match expression {
        Expr::Integer(_, _) => Some(Type::Integer),
        Expr::Real(_, _) => Some(Type::Real),
        Expr::Logical(_, _) => Some(Type::Logical),
        Expr::Text(_, _) => Some(Type::Text),
        Expr::Character(_, _) => Some(Type::Character),
        Expr::Variable(name, span) => declarations
            .get(name)
            .filter(|(_, declared_at)| declared_at.line <= span.line)
            .map(|(ty, _)| *ty)
            .or_else(|| constants.get(name).map(value_type))
            .or_else(|| {
                diagnostics.push(diagnostic(*span, format!("undeclared name `{name}`")));
                None
            }),
        Expr::Index(name, indexes, span) => {
            let Some((array_type, declared_at)) = declarations.get(name) else {
                diagnostics.push(diagnostic(*span, format!("undeclared array `{name}`")));
                return None;
            };
            if declared_at.line > span.line {
                diagnostics.push(diagnostic(
                    *span,
                    format!("array {name} is not declared yet"),
                ));
            }
            let Some(element_type) = array_element_type(*array_type) else {
                diagnostics.push(diagnostic(*span, format!("`{name}` is not an array")));
                return None;
            };
            for index in indexes {
                if let Some(actual) = expression_type(
                    index,
                    declarations,
                    constants,
                    routines,
                    record_types,
                    diagnostics,
                ) && !matches!(actual, Type::Integer | Type::SmallInteger)
                {
                    diagnostics.push(diagnostic(
                        expression_span(index),
                        "array index must be an integer",
                    ));
                }
            }
            Some(element_type)
        }
        Expr::IndexedField(name, indexes, fields, span) => {
            let Some((Type::RecordArray(type_id), declared_at)) = declarations.get(name) else {
                diagnostics.push(diagnostic(
                    *span,
                    format!("`{name}` is not an array of records"),
                ));
                return None;
            };
            if declared_at.line > span.line {
                diagnostics.push(diagnostic(
                    *span,
                    format!("array {name} is not declared yet"),
                ));
            }
            for index in indexes {
                if let Some(actual) = expression_type(
                    index,
                    declarations,
                    constants,
                    routines,
                    record_types,
                    diagnostics,
                ) && !matches!(actual, Type::Integer | Type::SmallInteger)
                {
                    diagnostics.push(diagnostic(
                        expression_span(index),
                        "array index must be an integer",
                    ));
                }
            }
            resolve_record_field_type(
                Type::Record(*type_id),
                fields,
                record_types,
                *span,
                diagnostics,
            )
        }
        Expr::FieldIndex(name, record_indexes, fields, indexes, span) => {
            let target = LValue::FieldIndex {
                name: name.clone(),
                record_indexes: record_indexes.clone(),
                fields: fields.clone(),
                indexes: indexes.clone(),
                span: *span,
            };
            lvalue_type(
                &target,
                declarations,
                constants,
                routines,
                record_types,
                diagnostics,
            )
        }
        Expr::Field(name, fields, span) => {
            let root_type = declarations
                .get(name)
                .filter(|(_, declared_at)| declared_at.line <= span.line)
                .map(|(ty, _)| *ty)
                .or_else(|| constants.get(name).map(value_type));
            let Some(root_type) = root_type else {
                diagnostics.push(diagnostic(*span, format!("undeclared name `{name}`")));
                return None;
            };
            resolve_record_field_type(root_type, fields, record_types, *span, diagnostics)
        }
        Expr::Call(name, arguments, span) => {
            let return_type = check_call_arguments(
                name,
                arguments,
                *span,
                declarations,
                constants,
                routines,
                record_types,
                diagnostics,
            );
            if routines
                .get(name)
                .is_some_and(|routine| routine.return_type.is_none())
                || builtin_is_procedure(name)
            {
                diagnostics.push(diagnostic(
                    *span,
                    "an algorithm without a return value cannot be used in an expression",
                ));
                None
            } else {
                return_type
            }
        }
        Expr::Unary(operand, operator, span) => {
            let Some(operand_type) = expression_type(
                operand,
                declarations,
                constants,
                routines,
                record_types,
                diagnostics,
            ) else {
                return None;
            };
            match operator {
                Unary::Positive | Unary::Negate | Unary::Absolute
                    if matches!(
                        operand_type,
                        Type::Integer | Type::SmallInteger | Type::Real | Type::Character
                    ) =>
                {
                    Some(if operand_type == Type::Character {
                        Type::Integer
                    } else {
                        operand_type
                    })
                }
                Unary::Not if operand_type == Type::Logical => Some(Type::Logical),
                Unary::Positive | Unary::Negate | Unary::Absolute => {
                    diagnostics.push(diagnostic(*span, "numeric unary operator needs a number"));
                    None
                }
                Unary::Not => {
                    diagnostics.push(diagnostic(*span, "`نفي` needs a logical value"));
                    None
                }
            }
        }
        Expr::Binary(left, operator, right, span) => {
            let left_type = expression_type(
                left,
                declarations,
                constants,
                routines,
                record_types,
                diagnostics,
            )?;
            let right_type = expression_type(
                right,
                declarations,
                constants,
                routines,
                record_types,
                diagnostics,
            )?;
            match operator {
                Arithmetic::Greater
                | Arithmetic::GreaterOrEqual
                | Arithmetic::Less
                | Arithmetic::LessOrEqual
                    if matches!(
                        left_type,
                        Type::Integer | Type::SmallInteger | Type::Real | Type::Character
                    ) && matches!(
                        right_type,
                        Type::Integer | Type::SmallInteger | Type::Real | Type::Character
                    ) =>
                {
                    Some(Type::Logical)
                }
                Arithmetic::Greater
                | Arithmetic::GreaterOrEqual
                | Arithmetic::Less
                | Arithmetic::LessOrEqual => {
                    diagnostics.push(diagnostic(*span, "comparison needs two numeric values"));
                    None
                }
                Arithmetic::Equal | Arithmetic::NotEqual
                    if left_type == right_type
                        || matches!(
                            left_type,
                            Type::Integer | Type::SmallInteger | Type::Real | Type::Character
                        ) && matches!(
                            right_type,
                            Type::Integer | Type::SmallInteger | Type::Real | Type::Character
                        ) =>
                {
                    Some(Type::Logical)
                }
                Arithmetic::Equal | Arithmetic::NotEqual => {
                    diagnostics.push(diagnostic(*span, "equality needs values of the same type"));
                    None
                }
                Arithmetic::And | Arithmetic::Or
                    if left_type == Type::Logical && right_type == Type::Logical =>
                {
                    Some(Type::Logical)
                }
                Arithmetic::And | Arithmetic::Or => {
                    diagnostics.push(diagnostic(*span, "logical operators need logical values"));
                    None
                }
                Arithmetic::Add
                | Arithmetic::Subtract
                | Arithmetic::Multiply
                | Arithmetic::Power
                    if matches!(
                        left_type,
                        Type::Integer | Type::SmallInteger | Type::Real | Type::Character
                    ) && matches!(
                        right_type,
                        Type::Integer | Type::SmallInteger | Type::Real | Type::Character
                    ) =>
                {
                    if *operator == Arithmetic::Power {
                        if matches!(right.as_ref(), Expr::Integer(value, _) if *value >= 0)
                            && matches!(
                                left_type,
                                Type::Integer | Type::SmallInteger | Type::Character
                            )
                            && matches!(
                                right_type,
                                Type::Integer | Type::SmallInteger | Type::Character
                            )
                        {
                            Some(Type::Integer)
                        } else {
                            Some(Type::Real)
                        }
                    } else if *operator == Arithmetic::Divide
                        || left_type == Type::Real
                        || right_type == Type::Real
                    {
                        Some(Type::Real)
                    } else if left_type == Type::SmallInteger && right_type == Type::SmallInteger {
                        Some(Type::SmallInteger)
                    } else {
                        Some(Type::Integer)
                    }
                }
                Arithmetic::IntegerDivide
                    if matches!(
                        left_type,
                        Type::Integer | Type::SmallInteger | Type::Character
                    ) && matches!(
                        right_type,
                        Type::Integer | Type::SmallInteger | Type::Character
                    ) =>
                {
                    Some(Type::Integer)
                }
                Arithmetic::IntegerDivide => {
                    diagnostics.push(diagnostic(
                        *span,
                        "integer quotient operator needs integer values",
                    ));
                    None
                }
                Arithmetic::Divide
                    if matches!(
                        left_type,
                        Type::Integer | Type::SmallInteger | Type::Real | Type::Character
                    ) && matches!(
                        right_type,
                        Type::Integer | Type::SmallInteger | Type::Real | Type::Character
                    ) =>
                {
                    Some(Type::Real)
                }
                Arithmetic::Divide => {
                    diagnostics.push(diagnostic(*span, "division needs numeric values"));
                    None
                }
                _ => {
                    diagnostics.push(diagnostic(
                        *span,
                        "arithmetic operator needs numeric values",
                    ));
                    None
                }
            }
        }
    }
}

pub(super) fn check_expr(
    expression: &Expr,
    declarations: &HashMap<String, (Type, Span)>,
    constants: &HashMap<String, Value>,
    routines: &HashMap<String, Routine>,
    record_types: &HashMap<u16, RecordDefinition>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let _ = expression_type(
        expression,
        declarations,
        constants,
        routines,
        record_types,
        diagnostics,
    );
}

pub(super) fn lvalue_type(
    target: &LValue,
    declarations: &HashMap<String, (Type, Span)>,
    constants: &HashMap<String, Value>,
    routines: &HashMap<String, Routine>,
    record_types: &HashMap<u16, RecordDefinition>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<Type> {
    match target {
        LValue::Variable { name, span } => {
            if constants.contains_key(name) {
                diagnostics.push(diagnostic(
                    *span,
                    format!("cannot write to constant `{name}`"),
                ));
                return None;
            }
            match declarations.get(name) {
                Some((ty, declared_at)) if declared_at.line <= span.line => Some(*ty),
                Some(_) => {
                    diagnostics.push(diagnostic(
                        *span,
                        format!("variable {name} is not declared yet"),
                    ));
                    None
                }
                None => {
                    diagnostics.push(diagnostic(*span, format!("undeclared variable `{name}`")));
                    None
                }
            }
        }
        LValue::Index {
            name,
            indexes,
            span,
        } => {
            let Some((ty, declared_at)) = declarations.get(name) else {
                diagnostics.push(diagnostic(*span, format!("undeclared array `{name}`")));
                for index in indexes {
                    check_expr(
                        index,
                        declarations,
                        constants,
                        routines,
                        record_types,
                        diagnostics,
                    );
                }
                return None;
            };
            if declared_at.line > span.line {
                diagnostics.push(diagnostic(
                    *span,
                    format!("array {name} is not declared yet"),
                ));
            }
            let Some(element_type) = array_element_type(*ty) else {
                diagnostics.push(diagnostic(*span, format!("`{name}` is not an array")));
                return None;
            };
            for index in indexes {
                if let Some(actual) = expression_type(
                    index,
                    declarations,
                    constants,
                    routines,
                    record_types,
                    diagnostics,
                ) && !matches!(actual, Type::Integer | Type::SmallInteger)
                {
                    diagnostics.push(diagnostic(
                        expression_span(index),
                        "array index must be an integer",
                    ));
                }
            }
            Some(element_type)
        }
        LValue::IndexedField {
            name,
            indexes,
            fields,
            span,
        } => {
            if constants.contains_key(name) {
                diagnostics.push(diagnostic(
                    *span,
                    format!("cannot write to constant `{name}`"),
                ));
                return None;
            }
            let Some((Type::RecordArray(type_id), declared_at)) = declarations.get(name) else {
                diagnostics.push(diagnostic(
                    *span,
                    format!("`{name}` is not an array of records"),
                ));
                return None;
            };
            if declared_at.line > span.line {
                diagnostics.push(diagnostic(
                    *span,
                    format!("array {name} is not declared yet"),
                ));
            }
            for index in indexes {
                if let Some(actual) = expression_type(
                    index,
                    declarations,
                    constants,
                    routines,
                    record_types,
                    diagnostics,
                ) && !matches!(actual, Type::Integer | Type::SmallInteger)
                {
                    diagnostics.push(diagnostic(
                        expression_span(index),
                        "array index must be an integer",
                    ));
                }
            }
            resolve_record_field_type(
                Type::Record(*type_id),
                fields,
                record_types,
                *span,
                diagnostics,
            )
        }
        LValue::FieldIndex {
            name,
            record_indexes,
            fields,
            indexes,
            span,
        } => {
            let base = if let Some(record_indexes) = record_indexes {
                LValue::IndexedField {
                    name: name.clone(),
                    indexes: record_indexes.clone(),
                    fields: fields.clone(),
                    span: *span,
                }
            } else {
                LValue::Field {
                    name: name.clone(),
                    fields: fields.clone(),
                    span: *span,
                }
            };
            let ty = lvalue_type(
                &base,
                declarations,
                constants,
                routines,
                record_types,
                diagnostics,
            )?;
            let Some(element) = array_element_type(ty) else {
                diagnostics.push(diagnostic(*span, "record field is not an array"));
                return None;
            };
            for index in indexes {
                if let Some(actual) = expression_type(
                    index,
                    declarations,
                    constants,
                    routines,
                    record_types,
                    diagnostics,
                ) && !matches!(actual, Type::Integer | Type::SmallInteger)
                {
                    diagnostics.push(diagnostic(
                        expression_span(index),
                        "array index must be an integer",
                    ));
                }
            }
            Some(element)
        }
        LValue::Field { name, fields, span } => {
            if constants.contains_key(name) {
                diagnostics.push(diagnostic(
                    *span,
                    format!("cannot write to constant `{name}`"),
                ));
                return None;
            }
            let Some((root_type, declared_at)) = declarations.get(name) else {
                diagnostics.push(diagnostic(*span, format!("undeclared record `{name}`")));
                return None;
            };
            if declared_at.line > span.line {
                diagnostics.push(diagnostic(
                    *span,
                    format!("record {name} is not declared yet"),
                ));
            }
            resolve_record_field_type(*root_type, fields, record_types, *span, diagnostics)
        }
    }
}

pub(super) fn check_call_arguments(
    name: &str,
    arguments: &[Expr],
    call_span: Span,
    declarations: &HashMap<String, (Type, Span)>,
    constants: &HashMap<String, Value>,
    routines: &HashMap<String, Routine>,
    record_types: &HashMap<u16, RecordDefinition>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<Type> {
    if let Some(routine) = routines.get(name) {
        if call_span.line < routine.span.line {
            diagnostics.push(diagnostic(
                call_span,
                format!("routine {name} is not defined yet"),
            ));
        }
        if arguments.len() != routine.parameters.len() {
            diagnostics.push(diagnostic(
                call_span,
                format!(
                    "`{name}` expects {} arguments but received {}",
                    routine.parameters.len(),
                    arguments.len()
                ),
            ));
        }
        for (argument, parameter) in arguments.iter().zip(&routine.parameters) {
            if parameter.ty == Type::File
                && (parameter.constant || !matches!(argument, Expr::Variable(_, _)))
            {
                diagnostics.push(diagnostic(
                    expression_span(argument),
                    "file parameters require a writable file variable",
                ));
            }
            if let Some(actual) = expression_type(
                argument,
                declarations,
                constants,
                routines,
                record_types,
                diagnostics,
            ) && !parameter_compatible(parameter.ty, actual)
            {
                diagnostics.push(diagnostic(
                    expression_span(argument),
                    format!(
                        "argument type does not match parameter `{}`",
                        parameter.name
                    ),
                ));
            }
        }
        routine.return_type
    } else if is_builtin_name(name) {
        check_builtin_call(
            name,
            arguments,
            call_span,
            declarations,
            constants,
            routines,
            record_types,
            diagnostics,
        )
    } else {
        diagnostics.push(diagnostic(
            call_span,
            format!("unknown routine or built-in `{name}`"),
        ));
        None
    }
}

pub(super) fn builtin_is_procedure(name: &str) -> bool {
    matches!(
        name,
        "أنسخ_كلمة"
            | "نسخ_كلمة"
            | "أنتقي_اللون"
            | "أجعل_عقدي"
            | "أجمع_عقدي"
            | "أضرب_عقدي"
            | "مرافق_عقدي"
            | "أرسم_عقدي"
            | "أقرأ_عقدي"
            | "أكتب_عقدي"
    )
}

pub(super) fn check_builtin_call(
    name: &str,
    arguments: &[Expr],
    call_span: Span,
    declarations: &HashMap<String, (Type, Span)>,
    constants: &HashMap<String, Value>,
    routines: &HashMap<String, Routine>,
    record_types: &HashMap<u16, RecordDefinition>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<Type> {
    let expected_types: &[&[Type]] = match name {
        "حدس" | "حدع" => &[],
        "جذر" | "صحيح" | "جب" | "تجب" | "لغ" | "ظل" | "تظل" => &[&[
            Type::Integer,
            Type::SmallInteger,
            Type::Real,
            Type::Character,
        ]],
        "باقي" | "تدوير" => &[
            &[Type::Integer, Type::SmallInteger, Type::Character],
            &[Type::Integer, Type::SmallInteger, Type::Character],
        ],
        "أبجدي" => &[&[Type::Character]],
        "عكس" => &[&[Type::Logical]],
        "طول_الكلمة" => &[&[Type::CharacterArray]],
        "أنسخ_كلمة" | "نسخ_كلمة" => {
            &[&[Type::CharacterArray], &[Type::CharacterArray]]
        }
        "أقارن_كلمتين" => &[&[Type::CharacterArray], &[Type::CharacterArray]],
        "أقرأ_لوحة_ألوان" => &[&[Type::RecordArray(0)], &[Type::CharacterArray]],
        "أنتقي_اللون" => &[&[Type::Integer, Type::SmallInteger]],
        "أجعل_عقدي" => &[
            &[Type::Record(0)],
            &[Type::Integer, Type::SmallInteger, Type::Real],
            &[Type::Integer, Type::SmallInteger, Type::Real],
        ],
        "أجمع_عقدي" | "أضرب_عقدي" => {
            &[&[Type::Record(0)], &[Type::Record(0)], &[Type::Record(0)]]
        }
        "مرافق_عقدي" => &[&[Type::Record(0)], &[Type::Record(0)]],
        "طويلة_عقدي" | "أرسم_عقدي" | "أقرأ_عقدي" | "أكتب_عقدي" => {
            &[&[Type::Record(0)]]
        }
        _ => {
            diagnostics.push(diagnostic(
                call_span,
                format!(
                    "predefined name `{name}` is listed by the source, but its callable contract is unavailable"
                ),
            ));
            return None;
        }
    };
    if arguments.len() != expected_types.len() {
        diagnostics.push(diagnostic(
            call_span,
            format!(
                "built-in `{name}` expects {} arguments but received {}",
                expected_types.len(),
                arguments.len()
            ),
        ));
    }
    let mut argument_types = Vec::with_capacity(arguments.len());
    for argument in arguments {
        argument_types.push(expression_type(
            argument,
            declarations,
            constants,
            routines,
            record_types,
            diagnostics,
        ));
    }
    for (index, (actual, accepted)) in argument_types.iter().zip(expected_types).enumerate() {
        let Some(actual) = actual else {
            continue;
        };
        let matches = accepted.iter().any(|expected| match (expected, actual) {
            (Type::Record(0), Type::Record(_)) => true,
            (Type::RecordArray(0), Type::RecordArray(_)) => true,
            (Type::CharacterArray, Type::Text)
                if matches!(name, "طول_الكلمة" | "أقارن_كلمتين")
                    || (matches!(name, "أنسخ_كلمة" | "نسخ_كلمة") && index == 0)
                    || (name == "أقرأ_لوحة_ألوان" && index == 1) =>
            {
                true
            }
            (expected, actual) => expected == actual,
        });
        if !matches {
            diagnostics.push(diagnostic(
                expression_span(&arguments[index]),
                format!("argument type is invalid for built-in `{name}`"),
            ));
        }
    }
    match name {
        "حدس"
        | "حدع"
        | "باقي"
        | "تدوير"
        | "صحيح"
        | "طول_الكلمة"
        | "أقارن_كلمتين"
        | "أقرأ_لوحة_ألوان" => Some(Type::Integer),
        "أبجدي" | "عكس" => Some(Type::Logical),
        "جذر" | "جب" | "تجب" | "لغ" | "ظل" | "تظل" | "طويلة_عقدي" => {
            Some(Type::Real)
        }
        _ => None,
    }
}
