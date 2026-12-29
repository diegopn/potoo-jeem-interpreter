use super::*;

mod expressions;
mod statements;

use expressions::{check_call_arguments, check_expr, expression_type, lvalue_type};
use statements::check_statements;

pub fn check(program: &Program) -> Result<(), Vec<Diagnostic>> {
    let mut diagnostics = Vec::new();
    check_input_shapes(
        &program.statements,
        &program.declarations,
        &program.arrays,
        &program.record_types,
        &mut diagnostics,
    );
    check_source_order(
        &program.statements,
        &program.constant_spans,
        &program.library_spans,
        &program.routines,
        &mut diagnostics,
    );
    check_statements(
        &program.statements,
        &program.declarations,
        &program.constants,
        &program.routines,
        &program.record_types,
        &mut diagnostics,
    );
    for routine in program.routines.values() {
        let mut spans = program.constant_spans.clone();
        spans.extend(routine.constant_spans.clone());
        check_source_order(
            &routine.statements,
            &spans,
            &program.library_spans,
            &program.routines,
            &mut diagnostics,
        );
        let mut declarations = routine.visible_globals.clone();
        declarations.extend(routine.declarations.clone());
        let mut arrays = routine.visible_arrays.clone();
        arrays.retain(|name, _| !routine.declarations.contains_key(name));
        arrays.extend(routine.arrays.clone());
        check_input_shapes(
            &routine.statements,
            &declarations,
            &arrays,
            &program.record_types,
            &mut diagnostics,
        );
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
        for error in &mut diagnostics {
            (error.span, error.source) = program.locate(error.span);
        }
        Err(diagnostics)
    }
}

fn check_input_shapes(
    statements: &[Stmt],
    declarations: &HashMap<String, (Type, Span)>,
    arrays: &HashMap<String, ArraySpec>,
    records: &HashMap<u16, RecordDefinition>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    for statement in statements {
        match statement {
            Stmt::Read { targets, span } | Stmt::ReadFile { targets, span, .. } => {
                for target in targets {
                    let (name, fields) = match target {
                        LValue::Variable { name, .. } => (name.as_str(), &[][..]),
                        LValue::Field { name, fields, .. }
                        | LValue::IndexedField { name, fields, .. } => {
                            (name.as_str(), fields.as_slice())
                        }
                        _ => continue,
                    };
                    if let Some(spec) =
                        array_spec_for_path(name, fields, declarations, arrays, records)
                        && spec.element_type == Type::Character
                        && spec.dimensions.len() != 1
                    {
                        diagnostics.push(diagnostic(
                            *span,
                            "text input requires a one-dimensional character array",
                        ));
                    }
                }
            }
            Stmt::While { body, .. }
            | Stmt::RepeatUntil { body, .. }
            | Stmt::Counted { body, .. }
            | Stmt::For { body, .. } => {
                check_input_shapes(body, declarations, arrays, records, diagnostics)
            }
            Stmt::If {
                then_body,
                else_body,
                ..
            } => {
                check_input_shapes(then_body, declarations, arrays, records, diagnostics);
                check_input_shapes(else_body, declarations, arrays, records, diagnostics);
            }
            _ => {}
        }
    }
}

fn check_source_order(
    statements: &[Stmt],
    constants: &HashMap<String, Span>,
    libraries: &HashMap<String, Span>,
    routines: &HashMap<String, Routine>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    visit_statements(statements, &mut |expression| match expression {
        Expr::Variable(name, at)
            if constants
                .get(name)
                .is_some_and(|declared| declared.line > at.line) =>
        {
            diagnostics.push(diagnostic(
                *at,
                format!("constant `{name}` is not declared yet"),
            ));
        }
        Expr::Call(name, _, at) => {
            if !routines.contains_key(name)
                && let Some(library) = builtin_library(name)
                && libraries
                    .get(library)
                    .is_none_or(|declared| declared.line > at.line)
            {
                diagnostics.push(diagnostic(
                    *at,
                    format!("`{name}` requires prior inclusion of `{library}`"),
                ));
            }
        }
        _ => {}
    });
}

fn add_point_expressions<'a>(expressions: &mut Vec<&'a Expr>, point: &'a (Expr, Expr)) {
    expressions.push(&point.0);
    expressions.push(&point.1);
}

pub(super) fn drawing_numeric_expressions(geometry: &DrawGeometry) -> Vec<&Expr> {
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
        || matches!(expected, Type::Integer | Type::SmallInteger | Type::Real)
            && actual == Type::Character
        || expected == Type::Character && matches!(actual, Type::Integer | Type::SmallInteger)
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

pub(super) fn array_type(element_type: Type) -> Option<Type> {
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

pub(super) fn array_element_type(array_type: Type) -> Option<Type> {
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

pub(super) fn expression_span(expression: &Expr) -> Span {
    match expression {
        Expr::Variable(_, span)
        | Expr::Index(_, _, span)
        | Expr::IndexedField(_, _, _, span)
        | Expr::Field(_, _, span)
        | Expr::FieldIndex(_, _, _, _, span)
        | Expr::Integer(_, span)
        | Expr::Real(_, span)
        | Expr::Logical(_, span)
        | Expr::Text(_, span)
        | Expr::Character(_, span)
        | Expr::Call(_, _, span)
        | Expr::Unary(_, _, span)
        | Expr::Binary(_, _, _, span) => *span,
    }
}
