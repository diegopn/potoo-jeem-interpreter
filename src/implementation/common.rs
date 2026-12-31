use super::*;

pub(super) fn is_builtin_name(name: &str) -> bool {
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

pub(super) fn is_jeem_alphabetic_letter(character: char) -> bool {
    matches!(character as u32, 0x0621..=0x063A | 0x0641..=0x064A)
}

pub(super) fn normalize_digits(source: &str) -> std::borrow::Cow<'_, str> {
    if source.is_ascii() {
        return std::borrow::Cow::Borrowed(source);
    }
    std::borrow::Cow::Owned(
        source
            .chars()
            .map(|character| match character as u32 {
                0x0660..=0x0669 => char::from(b'0' + (character as u32 - 0x0660) as u8),
                0x06F0..=0x06F9 => char::from(b'0' + (character as u32 - 0x06F0) as u8),
                _ => character,
            })
            .collect(),
    )
}

pub(super) fn diagnostic(span: Span, message: impl Into<String>) -> Diagnostic {
    Diagnostic {
        span,
        source: None,
        message: message.into(),
    }
}

pub(super) fn clone_value_deep(value: &Value) -> Value {
    match value {
        Value::Array(cells) => Value::Array(
            cells
                .iter()
                .map(|cell| Rc::new(RefCell::new(cell.borrow().as_ref().map(clone_value_deep))))
                .collect(),
        ),
        Value::Record { type_id, fields } => Value::Record {
            type_id: *type_id,
            fields: fields
                .iter()
                .map(|(name, cell)| {
                    (
                        name.clone(),
                        Rc::new(RefCell::new(cell.borrow().as_ref().map(clone_value_deep))),
                    )
                })
                .collect(),
        },
        _ => value.clone(),
    }
}

pub(super) fn builtin_library(name: &str) -> Option<&'static str> {
    match name {
        "ظل" | "تظل" | "باقي" | "تدوير" => Some("رياضيات"),
        "أبجدي" | "عكس" | "طول_الكلمة" | "أنسخ_كلمة" | "نسخ_كلمة" | "أقارن_كلمتين" => {
            Some("حروف")
        }
        "أقرأ_لوحة_ألوان" | "أنتقي_اللون" => Some("ألوان"),
        "أجعل_عقدي"
        | "أجمع_عقدي"
        | "أضرب_عقدي"
        | "مرافق_عقدي"
        | "طويلة_عقدي"
        | "أرسم_عقدي"
        | "أقرأ_عقدي"
        | "أكتب_عقدي" => Some("الأعداد العقدية"),
        _ => None,
    }
}

pub(super) fn visit_expression(expression: &Expr, visit: &mut impl FnMut(&Expr)) {
    visit(expression);
    match expression {
        Expr::Index(_, indexes, _)
        | Expr::IndexedField(_, indexes, _, _)
        | Expr::Call(_, indexes, _) => {
            for index in indexes {
                visit_expression(index, visit);
            }
        }
        Expr::FieldIndex(_, record_indexes, _, indexes, _) => {
            if let Some(record_indexes) = record_indexes {
                for index in record_indexes {
                    visit_expression(index, visit);
                }
            }
            for index in indexes {
                visit_expression(index, visit);
            }
        }
        Expr::Unary(operand, _, _) => visit_expression(operand, visit),
        Expr::Binary(left, _, right, _) => {
            visit_expression(left, visit);
            visit_expression(right, visit);
        }
        _ => {}
    }
}

pub(super) fn visit_statements(statements: &[Stmt], visit: &mut impl FnMut(&Expr)) {
    fn target(target: &LValue, visit: &mut impl FnMut(&Expr)) {
        match target {
            LValue::Index { indexes, .. } | LValue::IndexedField { indexes, .. } => {
                for index in indexes {
                    visit_expression(index, visit);
                }
            }
            LValue::FieldIndex {
                record_indexes,
                indexes,
                ..
            } => {
                if let Some(record_indexes) = record_indexes {
                    for index in record_indexes {
                        visit_expression(index, visit);
                    }
                }
                for index in indexes {
                    visit_expression(index, visit);
                }
            }
            _ => {}
        }
    }
    fn output(parts: &[OutputPart], visit: &mut impl FnMut(&Expr)) {
        for part in parts {
            if let OutputPart::Expression(expression) = part {
                visit_expression(expression, visit);
            }
        }
    }
    for statement in statements {
        match statement {
            Stmt::Assign {
                target: to, value, ..
            } => {
                target(to, visit);
                visit_expression(value, visit);
            }
            Stmt::Read { targets, .. } | Stmt::ReadFile { targets, .. } => {
                for item in targets {
                    target(item, visit);
                }
            }
            Stmt::Write { parts, .. } | Stmt::WriteFile { parts, .. } => output(parts, visit),
            Stmt::While {
                condition: Condition::Expression(condition),
                body,
                ..
            }
            | Stmt::RepeatUntil {
                condition: Condition::Expression(condition),
                body,
                ..
            } => {
                visit_expression(condition, visit);
                visit_statements(body, visit);
            }
            Stmt::Counted { count, body, .. } => {
                visit_expression(count, visit);
                visit_statements(body, visit);
            }
            Stmt::For {
                start,
                end,
                step,
                body,
                ..
            } => {
                visit_expression(start, visit);
                visit_expression(end, visit);
                if let Some(step) = step {
                    visit_expression(step, visit);
                }
                visit_statements(body, visit);
            }
            Stmt::Call {
                name,
                arguments,
                span,
            } => {
                // The synthetic call carries the statement's source position.
                visit(&Expr::Call(name.clone(), Vec::new(), *span));
                for argument in arguments {
                    visit_expression(argument, visit);
                }
            }
            Stmt::Return { value, .. } => {
                if let Some(value) = value {
                    visit_expression(value, visit);
                }
            }
            Stmt::If {
                condition: Condition::Expression(condition),
                then_body,
                else_body,
                ..
            } => {
                visit_expression(condition, visit);
                visit_statements(then_body, visit);
                visit_statements(else_body, visit);
            }
            Stmt::Draw { geometry, .. } => {
                for expression in super::analysis::drawing_numeric_expressions(geometry) {
                    visit_expression(expression, visit);
                }
                if let DrawGeometry::Label { values, .. } = geometry {
                    output(values, visit);
                }
            }
            Stmt::OpenFile { path, .. } => visit_expression(path, visit),
            Stmt::Terminate { .. } | Stmt::CloseFile { .. } => {}
        }
    }
}

pub(super) fn missing_constant_library(
    expression: &Expr,
    libraries: &HashSet<String>,
) -> Option<&'static str> {
    let mut missing = None;
    visit_expression(expression, &mut |expression| {
        if let Expr::Call(name, _, _) = expression
            && let Some(library) = builtin_library(name)
            && !libraries.contains(library)
        {
            missing = Some(library);
        }
    });
    missing
}

pub(super) fn array_spec_for_path<'a>(
    name: &str,
    fields: &[String],
    declarations: &HashMap<String, (Type, Span)>,
    arrays: &'a HashMap<String, ArraySpec>,
    records: &'a HashMap<u16, RecordDefinition>,
) -> Option<&'a ArraySpec> {
    if fields.is_empty() {
        return arrays.get(name);
    }
    let mut ty = declarations.get(name)?.0;
    for (index, field) in fields.iter().enumerate() {
        let (Type::Record(id) | Type::RecordArray(id)) = ty else {
            return None;
        };
        let field = records.get(&id)?.fields.get(field)?;
        if index + 1 == fields.len() {
            return field.array_spec.as_ref();
        }
        ty = field.ty;
    }
    None
}

#[cfg(test)]
mod digit_tests {
    use super::normalize_digits;
    use std::borrow::Cow;

    #[test]
    fn ascii_digits_are_borrowed_and_other_digits_are_normalized() {
        assert!(matches!(normalize_digits("123.45"), Cow::Borrowed(_)));
        assert_eq!(normalize_digits("١٢۳.۴٥"), "123.45");
        assert_eq!(normalize_digits("غير"), "غير");
    }
}
