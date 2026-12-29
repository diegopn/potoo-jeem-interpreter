use super::*;

pub(super) fn check_statements(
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
                        | LValue::Field { .. }
                        | LValue::FieldIndex { .. } => unreachable!(),
                    };
                    diagnostics.push(diagnostic(
                        *span,
                        format!("cannot assign to constant `{name}`"),
                    ));
                } else if let Some(expected) = expected {
                    if expected == Type::File {
                        diagnostics.push(diagnostic(*span, "file assignment is not supported"));
                    }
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
                        Some(Type::Record(_) | Type::RecordArray(_) | Type::Array | Type::Text) => diagnostics.push(diagnostic(
                            *span, "input requires a numeric or character target",
                        )),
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
                if let DrawGeometry::Label { values, .. } = geometry {
                    for value in values {
                        if let OutputPart::Expression(expression) = value {
                            check_expr(
                                expression,
                                declarations,
                                constants,
                                routines,
                                record_types,
                                diagnostics,
                            );
                        } else if matches!(value, OutputPart::Newline) {
                            diagnostics
                                .push(diagnostic(*span, "newline is not a drawing-label value"));
                        }
                    }
                }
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
                        Some(
                            Type::Pointer
                            | Type::File
                            | Type::Logical
                            | Type::Record(_)
                            | Type::Array,
                        ) => {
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
            Stmt::Return { .. } => {}
            Stmt::Terminate { .. } => {}
        }
    }
}
