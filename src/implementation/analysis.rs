pub fn check(program: &Program) -> Result<(), Vec<Diagnostic>> {
    let mut diagnostics = Vec::new();
    check_statements(
        &program.statements,
        &program.declarations,
        &program.constants,
        &program.routines,
        &program.record_types,
        &mut diagnostics,
    );
    for routine in program.routines.values() {
        let mut declarations = routine.visible_globals.clone();
        declarations.extend(routine.declarations.clone());
        let mut constants = routine.visible_constants.clone();
        constants.extend(routine.constants.clone());
        check_statements(
            &routine.statements,
            &declarations,
            &constants,
            &program.routines,
            &program.record_types,
            &mut diagnostics,
        );
        check_return_types(
            &routine.statements,
            routine.return_type,
            &declarations,
            &constants,
            &program.routines,
            &program.record_types,
            &mut diagnostics,
        );
    }
    if diagnostics.is_empty() {
        Ok(())
    } else {
        Err(diagnostics)
    }
}

fn check_statements(
    statements: &[Stmt],
    declarations: &HashMap<String, (Type, Span)>,
    constants: &HashMap<String, Value>,
    routines: &HashMap<String, Routine>,
    record_types: &HashMap<u16, RecordDefinition>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    for statement in statements {
        match statement {
            Stmt::Assign {
                target,
                value,
                span,
            } => {
                let expected = lvalue_type(
                    target,
                    declarations,
                    constants,
                    routines,
                    record_types,
                    diagnostics,
                );
                if matches!(target, LValue::Variable { name, .. } if constants.contains_key(name)) {
                    let name = match target {
                        LValue::Variable { name, .. } => name,
                        LValue::Index { .. }
                        | LValue::IndexedField { .. }
                        | LValue::Field { .. } => unreachable!(),
                    };
                    diagnostics.push(diagnostic(
                        *span,
                        format!("cannot assign to constant `{name}`"),
                    ));
                } else if let Some(expected) = expected {
                    if array_element_type(expected).is_some() || expected == Type::Array {
                        diagnostics
                            .push(diagnostic(*span, "whole-array assignment is not defined"));
                    }
                    if let Some(actual) = expression_type(
                        value,
                        declarations,
                        constants,
                        routines,
                        record_types,
                        diagnostics,
                    ) && !assignment_compatible(expected, actual)
                    {
                        diagnostics.push(diagnostic(
                            *span,
                            format!("cannot assign {actual:?} to {expected:?} target"),
                        ));
                    }
                } else {
                    check_expr(
                        value,
                        declarations,
                        constants,
                        routines,
                        record_types,
                        diagnostics,
                    );
                }
            }
            Stmt::Read { targets, span } => {
                for target in targets {
                    match lvalue_type(target, declarations, constants, routines, record_types, diagnostics) {
                        Some(Type::Pointer) => diagnostics.push(diagnostic(
                            *span,
                            "pointer input and file-reference syntax are not defined by the paper",
                        )),
                        Some(Type::File) => diagnostics.push(diagnostic(
                            *span,
                            "file input commands are mentioned, but their syntax and behavior are not specified",
                        )),
                        Some(Type::Logical) => diagnostics.push(diagnostic(
                            *span,
                            "the source defines input for numeric and text values, not logical values",
                        )),
                        Some(ty) if array_element_type(ty).is_some() => {
                            if ty != Type::CharacterArray {
                                diagnostics.push(diagnostic(
                                    *span,
                                    "only character arrays have a documented text-input form",
                                ));
                            }
                        }
                        Some(_) => {}
                        None => {}
                    }
                }
            }
            Stmt::Write { parts, .. } => {
                for part in parts {
                    if let OutputPart::Expression(expression) = part {
                        if let Some(ty) = expression_type(
                            expression,
                            declarations,
                            constants,
                            routines,
                            record_types,
                            diagnostics,
                        ) && (ty == Type::Logical
                            || array_element_type(ty).is_some()
                            || matches!(
                                ty,
                                Type::Array | Type::Record(_) | Type::File | Type::Pointer
                            ))
                        {
                            diagnostics.push(diagnostic(
                                expression_span(expression),
                                "this value type cannot be written directly in the source language",
                            ));
                        }
                    }
                }
            }
            Stmt::While {
                condition, body, ..
            } => {
                check_condition(
                    condition,
                    declarations,
                    constants,
                    routines,
                    record_types,
                    diagnostics,
                );
                check_statements(
                    body,
                    declarations,
                    constants,
                    routines,
                    record_types,
                    diagnostics,
                );
            }
            Stmt::RepeatUntil {
                condition, body, ..
            } => {
                check_statements(
                    body,
                    declarations,
                    constants,
                    routines,
                    record_types,
                    diagnostics,
                );
                check_condition(
                    condition,
                    declarations,
                    constants,
                    routines,
                    record_types,
                    diagnostics,
                );
            }
            Stmt::Counted { count, body, span } => {
                if let Some(actual) = expression_type(
                    count,
                    declarations,
                    constants,
                    routines,
                    record_types,
                    diagnostics,
                ) && !matches!(actual, Type::Integer | Type::SmallInteger)
                {
                    diagnostics.push(diagnostic(*span, "a counted loop needs an integer count"));
                }
                check_statements(
                    body,
                    declarations,
                    constants,
                    routines,
                    record_types,
                    diagnostics,
                );
            }
            Stmt::For {
                name,
                start,
                end,
                step,
                body,
                span,
            } => {
                match declarations.get(name) {
                    Some((Type::Integer | Type::SmallInteger, declared_at))
                        if declared_at.line <= span.line => {}
                    Some((Type::Integer | Type::SmallInteger, _)) => diagnostics.push(diagnostic(
                        *span,
                        format!("variable {name} is not declared yet"),
                    )),
                    Some(_) => diagnostics.push(diagnostic(
                        *span,
                        "a range-loop variable must have an integer type",
                    )),
                    None => diagnostics.push(diagnostic(
                        *span,
                        format!("undeclared range-loop variable `{name}`"),
                    )),
                }
                for expression in [Some(start), Some(end), step.as_ref()]
                    .into_iter()
                    .flatten()
                {
                    if let Some(actual) = expression_type(
                        expression,
                        declarations,
                        constants,
                        routines,
                        record_types,
                        diagnostics,
                    ) && !matches!(actual, Type::Integer | Type::SmallInteger)
                    {
                        diagnostics.push(diagnostic(
                            *span,
                            "range-loop bounds and step must be integers",
                        ));
                    }
                }
                check_statements(
                    body,
                    declarations,
                    constants,
                    routines,
                    record_types,
                    diagnostics,
                );
            }
            Stmt::If {
                condition,
                then_body,
                else_body,
                ..
            } => {
                check_condition(
                    condition,
                    declarations,
                    constants,
                    routines,
                    record_types,
                    diagnostics,
                );
                check_statements(
                    then_body,
                    declarations,
                    constants,
                    routines,
                    record_types,
                    diagnostics,
                );
                check_statements(
                    else_body,
                    declarations,
                    constants,
                    routines,
                    record_types,
                    diagnostics,
                );
            }
            Stmt::Draw { geometry, span } => {
                for expression in drawing_numeric_expressions(geometry) {
                    if let Some(actual) = expression_type(
                        expression,
                        declarations,
                        constants,
                        routines,
                        record_types,
                        diagnostics,
                    ) && !matches!(actual, Type::Integer | Type::SmallInteger | Type::Real)
                    {
                        diagnostics.push(diagnostic(
                            *span,
                            "drawing coordinates, sizes, and color channels must be numeric",
                        ));
                    }
                }
            }
            Stmt::OpenFile {
                name, path, span, ..
            } => {
                match declarations.get(name) {
                    Some((Type::File, declared_at)) if declared_at.line <= span.line => {}
                    Some((Type::File, _)) => diagnostics.push(diagnostic(
                        *span,
                        format!("file variable {name} is not declared yet"),
                    )),
                    Some(_) => diagnostics.push(diagnostic(
                        *span,
                        format!("`{name}` is not declared as a file"),
                    )),
                    None => diagnostics.push(diagnostic(
                        *span,
                        format!("undeclared file variable `{name}`"),
                    )),
                }
                if let Some(actual) = expression_type(
                    path,
                    declarations,
                    constants,
                    routines,
                    record_types,
                    diagnostics,
                ) && actual != Type::Text
                {
                    diagnostics.push(diagnostic(
                        expression_span(path),
                        "file path must be a quoted text value",
                    ));
                }
            }
            Stmt::ReadFile {
                name,
                targets,
                span,
            } => {
                check_file_variable(name, *span, declarations, diagnostics);
                for target in targets {
                    match lvalue_type(
                        target,
                        declarations,
                        constants,
                        routines,
                        record_types,
                        diagnostics,
                    ) {
                        Some(Type::Pointer | Type::File | Type::Record(_) | Type::Array) => {
                            diagnostics.push(diagnostic(
                                *span,
                                "file input requires a scalar target or a character array",
                            ));
                        }
                        Some(ty)
                            if array_element_type(ty).is_some() && ty != Type::CharacterArray =>
                        {
                            diagnostics.push(diagnostic(
                                *span,
                                "file text input requires a character array",
                            ));
                        }
                        Some(_) | None => {}
                    }
                }
            }
            Stmt::WriteFile { name, parts, span } => {
                check_file_variable(name, *span, declarations, diagnostics);
                for part in parts {
                    if let OutputPart::Expression(expression) = part {
                        if let Some(ty) = expression_type(
                            expression,
                            declarations,
                            constants,
                            routines,
                            record_types,
                            diagnostics,
                        ) && (array_element_type(ty).is_some()
                            || matches!(
                                ty,
                                Type::Array | Type::Record(_) | Type::File | Type::Pointer
                            ))
                        {
                            diagnostics.push(diagnostic(
                                expression_span(expression),
                                "this value type cannot be written directly to a file",
                            ));
                        }
                    }
                }
            }
            Stmt::CloseFile { name, span } => {
                check_file_variable(name, *span, declarations, diagnostics);
            }
            Stmt::Call {
                name,
                arguments,
                span,
            } => {
                check_call_arguments(
                    name,
                    arguments,
                    *span,
                    declarations,
                    constants,
                    routines,
                    record_types,
                    diagnostics,
                );
            }
            Stmt::Return { value, .. } => {
                if let Some(value) = value {
                    check_expr(
                        value,
                        declarations,
                        constants,
                        routines,
                        record_types,
                        diagnostics,
                    );
                }
            }
            Stmt::Terminate { .. } => {}
        }
    }
}

fn add_point_expressions<'a>(expressions: &mut Vec<&'a Expr>, point: &'a (Expr, Expr)) {
    expressions.push(&point.0);
    expressions.push(&point.1);
}

fn drawing_numeric_expressions(geometry: &DrawGeometry) -> Vec<&Expr> {
    let mut expressions = Vec::new();
    match geometry {
        DrawGeometry::Point(x, y) => {
            expressions.extend([x, y]);
        }
        DrawGeometry::Line(points) => {
            for point in points {
                add_point_expressions(&mut expressions, point);
            }
        }
        DrawGeometry::Triangle(points) => {
            for point in points {
                add_point_expressions(&mut expressions, point);
            }
        }
        DrawGeometry::Circle { center, diameter }
        | DrawGeometry::FillCircle { center, diameter } => {
            add_point_expressions(&mut expressions, center);
            expressions.push(diameter);
        }
        DrawGeometry::Ellipse { center, diameters }
        | DrawGeometry::FillEllipse { center, diameters } => {
            add_point_expressions(&mut expressions, center);
            add_point_expressions(&mut expressions, diameters);
        }
        DrawGeometry::Rectangle { from, to } | DrawGeometry::FillRectangle { from, to } => {
            add_point_expressions(&mut expressions, from);
            add_point_expressions(&mut expressions, to);
        }
        DrawGeometry::StrokeColor(channels) | DrawGeometry::FillColor(channels) => {
            expressions.extend(channels.iter());
        }
        DrawGeometry::FillTriangle(points) => {
            for point in points {
                add_point_expressions(&mut expressions, point);
            }
        }
        DrawGeometry::FillCanvas(Some(channels)) => expressions.extend(channels.iter()),
        DrawGeometry::FillCanvas(None) => {}
        DrawGeometry::Label { position, .. } => {
            if let Some(position) = position {
                add_point_expressions(&mut expressions, position);
            }
        }
    }
    expressions
}

fn check_file_variable(
    name: &str,
    at: Span,
    declarations: &HashMap<String, (Type, Span)>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    match declarations.get(name) {
        Some((Type::File, declared_at)) if declared_at.line <= at.line => {}
        Some((Type::File, _)) => diagnostics.push(diagnostic(
            at,
            format!("file variable {name} is not declared yet"),
        )),
        Some(_) => diagnostics.push(diagnostic(at, format!("`{name}` is not a file"))),
        None => diagnostics.push(diagnostic(at, format!("undeclared file variable `{name}`"))),
    }
}

fn check_condition(
    condition: &Condition,
    declarations: &HashMap<String, (Type, Span)>,
    constants: &HashMap<String, Value>,
    routines: &HashMap<String, Routine>,
    record_types: &HashMap<u16, RecordDefinition>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let Condition::Expression(expression) = condition;
    if let Some(actual) = expression_type(
        expression,
        declarations,
        constants,
        routines,
        record_types,
        diagnostics,
    ) && actual != Type::Logical
    {
        diagnostics.push(diagnostic(
            expression_span(expression),
            "condition must be logical",
        ));
    }
}

fn assignment_compatible(expected: Type, actual: Type) -> bool {
    expected == actual
        || matches!(expected, Type::Real) && matches!(actual, Type::Integer | Type::SmallInteger)
        || expected == Type::SmallInteger && actual == Type::Integer
        || matches!(expected, Type::Integer) && actual == Type::SmallInteger
}

fn parameter_compatible(expected: Type, actual: Type) -> bool {
    if expected == Type::CharacterArray && actual == Type::Text {
        return true;
    }
    if expected == Type::Real {
        return matches!(
            actual,
            Type::Integer | Type::SmallInteger | Type::Real | Type::Character
        );
    }
    if matches!(
        expected,
        Type::Integer | Type::SmallInteger | Type::Character
    ) {
        return matches!(actual, Type::Integer | Type::SmallInteger | Type::Character);
    }
    assignment_compatible(expected, actual)
}

fn array_type(element_type: Type) -> Option<Type> {
    match element_type {
        Type::Integer => Some(Type::IntegerArray),
        Type::SmallInteger => Some(Type::SmallIntegerArray),
        Type::Real => Some(Type::RealArray),
        Type::Logical => Some(Type::LogicalArray),
        Type::Character => Some(Type::CharacterArray),
        Type::Record(type_id) => Some(Type::RecordArray(type_id)),
        _ => None,
    }
}

fn array_element_type(array_type: Type) -> Option<Type> {
    match array_type {
        Type::IntegerArray => Some(Type::Integer),
        Type::SmallIntegerArray => Some(Type::SmallInteger),
        Type::RealArray => Some(Type::Real),
        Type::LogicalArray => Some(Type::Logical),
        Type::CharacterArray => Some(Type::Character),
        Type::RecordArray(type_id) => Some(Type::Record(type_id)),
        _ => None,
    }
}

fn resolve_record_field_type(
    mut current: Type,
    fields: &[String],
    record_types: &HashMap<u16, RecordDefinition>,
    span: Span,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<Type> {
    for (index, field_name) in fields.iter().enumerate() {
        let Type::Record(type_id) = current else {
            diagnostics.push(diagnostic(
                span,
                format!("`{field_name}` is selected from a non-record value"),
            ));
            return None;
        };
        let Some(record) = record_types.get(&type_id) else {
            diagnostics.push(diagnostic(
                span,
                format!("record type {type_id} is unavailable"),
            ));
            return None;
        };
        let Some(field) = record.fields.get(field_name) else {
            diagnostics.push(diagnostic(
                span,
                format!("record `{}` has no field `{field_name}`", record.name),
            ));
            return None;
        };
        if index + 1 < fields.len() && field.array_spec.is_some() {
            diagnostics.push(diagnostic(
                span,
                "an array record field must be indexed before selecting a nested field",
            ));
            return None;
        }
        current = field
            .array_spec
            .as_ref()
            .and_then(|spec| array_type(spec.element_type))
            .unwrap_or(field.ty);
    }
    Some(current)
}

fn check_return_types(
    statements: &[Stmt],
    return_type: Option<Type>,
    declarations: &HashMap<String, (Type, Span)>,
    constants: &HashMap<String, Value>,
    routines: &HashMap<String, Routine>,
    record_types: &HashMap<u16, RecordDefinition>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    for statement in statements {
        match statement {
            Stmt::Return { value, span } => match (return_type, value) {
                (None, Some(_)) => {
                    diagnostics.push(diagnostic(*span, "algorithm cannot return a value"))
                }
                (Some(_), None) => {
                    diagnostics.push(diagnostic(*span, "function return needs a value"))
                }
                (Some(expected), Some(value)) => {
                    if let Some(actual) = expression_type(
                        value,
                        declarations,
                        constants,
                        routines,
                        record_types,
                        diagnostics,
                    ) && !assignment_compatible(expected, actual)
                    {
                        diagnostics.push(diagnostic(
                            *span,
                            "function return type does not match its declaration",
                        ));
                    }
                }
                (None, None) => {}
            },
            Stmt::If {
                then_body,
                else_body,
                ..
            } => {
                check_return_types(
                    then_body,
                    return_type,
                    declarations,
                    constants,
                    routines,
                    record_types,
                    diagnostics,
                );
                check_return_types(
                    else_body,
                    return_type,
                    declarations,
                    constants,
                    routines,
                    record_types,
                    diagnostics,
                );
            }
            Stmt::While { body, .. }
            | Stmt::RepeatUntil { body, .. }
            | Stmt::Counted { body, .. }
            | Stmt::For { body, .. } => {
                check_return_types(
                    body,
                    return_type,
                    declarations,
                    constants,
                    routines,
                    record_types,
                    diagnostics,
                );
            }
            _ => {}
        }
    }
}

fn value_type(value: &Value) -> Type {
    match value {
        Value::Integer(_) => Type::Integer,
        Value::Real(_) => Type::Real,
        Value::Logical(_) => Type::Logical,
        Value::Character(_) => Type::Character,
        Value::Text(_) => Type::Text,
        Value::Array(_) => Type::Array,
        Value::Record { type_id, .. } => Type::Record(*type_id),
        Value::File(_) => Type::File,
        Value::Pointer(_) => Type::Pointer,
    }
}

fn expression_type(
    expression: &Expr,
    declarations: &HashMap<String, (Type, Span)>,
    constants: &HashMap<String, Value>,
    routines: &HashMap<String, Routine>,
    record_types: &HashMap<u16, RecordDefinition>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<Type> {
    match expression {
        Expr::Integer(_) => Some(Type::Integer),
        Expr::Real(_) => Some(Type::Real),
        Expr::Logical(_) => Some(Type::Logical),
        Expr::Text(_) => Some(Type::Text),
        Expr::Character(_) => Some(Type::Character),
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
                Unary::Negate | Unary::Absolute
                    if matches!(
                        operand_type,
                        Type::Integer | Type::SmallInteger | Type::Real
                    ) =>
                {
                    Some(operand_type)
                }
                Unary::Not if operand_type == Type::Logical => Some(Type::Logical),
                Unary::Negate | Unary::Absolute => {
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
                    if matches!(left_type, Type::Integer | Type::SmallInteger | Type::Real)
                        && matches!(
                            right_type,
                            Type::Integer | Type::SmallInteger | Type::Real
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
                        || matches!(left_type, Type::Integer | Type::SmallInteger | Type::Real)
                            && matches!(
                                right_type,
                                Type::Integer | Type::SmallInteger | Type::Real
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
                    if matches!(left_type, Type::Integer | Type::SmallInteger | Type::Real)
                        && matches!(
                            right_type,
                            Type::Integer | Type::SmallInteger | Type::Real
                        ) =>
                {
                    if *operator == Arithmetic::Power
                        && left_type == Type::Integer
                        && right_type == Type::Integer
                    {
                        Some(Type::Integer)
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
                    if matches!(left_type, Type::Integer | Type::SmallInteger)
                        && matches!(right_type, Type::Integer | Type::SmallInteger) =>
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
                    if matches!(left_type, Type::Integer | Type::SmallInteger | Type::Real)
                        && matches!(
                            right_type,
                            Type::Integer | Type::SmallInteger | Type::Real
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

fn expression_span(expression: &Expr) -> Span {
    match expression {
        Expr::Variable(_, span)
        | Expr::Index(_, _, span)
        | Expr::IndexedField(_, _, _, span)
        | Expr::Field(_, _, span)
        | Expr::Call(_, _, span)
        | Expr::Unary(_, _, span)
        | Expr::Binary(_, _, _, span) => *span,
        Expr::Integer(_)
        | Expr::Real(_)
        | Expr::Logical(_)
        | Expr::Text(_)
        | Expr::Character(_) => Span::default(),
    }
}

fn check_expr(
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

fn lvalue_type(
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

fn check_call_arguments(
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

fn builtin_is_procedure(name: &str) -> bool {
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

fn check_builtin_call(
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
        "جذر" | "صحيح" | "جب" | "تجب" | "لغ" | "ظل" | "تظل" => {
            &[&[Type::Integer, Type::SmallInteger, Type::Real]]
        }
        "باقي" | "تدوير" => &[
            &[Type::Integer, Type::SmallInteger],
            &[Type::Integer, Type::SmallInteger],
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
