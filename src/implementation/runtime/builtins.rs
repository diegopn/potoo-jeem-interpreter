use super::*;

pub(super) fn open_file_handle(
    name: &str,
    variables: &HashMap<String, VariableCell>,
    at: Span,
) -> Result<FileHandle, RuntimeError> {
    match variables.get(name).and_then(|cell| cell.borrow().clone()) {
        Some(Value::File(Some(handle))) => Ok(handle),
        Some(Value::File(None)) => Err(runtime_error(at, format!("file `{name}` is closed"))),
        _ => Err(runtime_error(
            at,
            format!("file `{name}` has not been opened"),
        )),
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

pub(super) fn character_array_text(value: &Value, span: Span) -> Result<String, RuntimeError> {
    let Value::Array(cells) = value else {
        return Err(runtime_error(span, "expected a character array"));
    };
    let mut text = String::new();
    for cell in cells {
        let Some(value) = cell.borrow().clone() else {
            return Err(runtime_error(
                span,
                "character array contains an uninitialized cell",
            ));
        };
        let Value::Character(character) = value else {
            return Err(runtime_error(span, "array is not a character array"));
        };
        if character == '\0' {
            return Ok(text);
        }
        text.push(character);
    }
    Err(runtime_error(
        span,
        "character array has no zero terminator",
    ))
}

pub(super) fn write_character_array(
    target: &VariableCell,
    text: &str,
    span: Span,
) -> Result<(), RuntimeError> {
    let mut value = target.borrow_mut();
    let Some(Value::Array(cells)) = value.as_mut() else {
        return Err(runtime_error(
            span,
            "target is not an initialized character array",
        ));
    };
    if text.chars().count() >= cells.len() {
        return Err(runtime_error(span, "word does not fit in the target array"));
    }
    for cell in cells.iter() {
        *cell.borrow_mut() = Some(Value::Character('\0'));
    }
    for (cell, character) in cells.iter().zip(text.chars()) {
        *cell.borrow_mut() = Some(Value::Character(character));
    }
    Ok(())
}

pub(super) fn complex_components(
    value: &Value,
    records: &HashMap<u16, RecordDefinition>,
    span: Span,
) -> Result<(u16, f64, f64), RuntimeError> {
    let type_id = complex_record_type_id(value, records, span)?;
    let Value::Record { fields, .. } = value else {
        unreachable!("complex_record_type_id validates record values")
    };
    let component = |name: &str| -> Result<f64, RuntimeError> {
        let value = fields
            .get(name)
            .and_then(|cell| cell.borrow().clone())
            .ok_or_else(|| {
                runtime_error(span, format!("complex field `{name}` is uninitialized"))
            })?;
        numeric_to_f64(&value)
            .ok_or_else(|| runtime_error(span, format!("complex field `{name}` must be real")))
    };
    Ok((type_id, component("ح")?, component("خ")?))
}

pub(super) fn complex_record_type_id(
    value: &Value,
    records: &HashMap<u16, RecordDefinition>,
    span: Span,
) -> Result<u16, RuntimeError> {
    let Value::Record { type_id, .. } = value else {
        return Err(runtime_error(span, "expected a complex-number record"));
    };
    if records
        .get(type_id)
        .is_none_or(|record| record.name != "عقدي")
    {
        return Err(runtime_error(span, "record is not of type `عقدي`"));
    }
    Ok(*type_id)
}

pub(super) fn write_record_real_fields(
    target: &VariableCell,
    type_id: u16,
    values: [(&str, f64); 2],
    span: Span,
) -> Result<(), RuntimeError> {
    let value = target.borrow();
    let Some(value) = value.as_ref() else {
        return Err(runtime_error(span, "record target is uninitialized"));
    };
    write_record_fields(
        value,
        type_id,
        values.map(|(name, value)| (name, Value::Real(value))),
        span,
    )
}

pub(super) fn write_record_integer_fields(
    target: &mut Value,
    type_id: u16,
    values: [(&str, i64); 3],
    span: Span,
) -> Result<(), RuntimeError> {
    write_record_fields(
        target,
        type_id,
        values.map(|(name, value)| (name, Value::Integer(value))),
        span,
    )
}

pub(super) fn write_record_fields<const N: usize>(
    target: &Value,
    type_id: u16,
    values: [(&str, Value); N],
    span: Span,
) -> Result<(), RuntimeError> {
    let Value::Record {
        type_id: actual_type,
        fields,
    } = target
    else {
        return Err(runtime_error(span, "target is not a record"));
    };
    if *actual_type != type_id {
        return Err(runtime_error(span, "record type does not match target"));
    }
    for (name, value) in values {
        let cell = fields
            .get(name)
            .ok_or_else(|| runtime_error(span, format!("record has no field `{name}`")))?;
        *cell.borrow_mut() = Some(value);
    }
    Ok(())
}
