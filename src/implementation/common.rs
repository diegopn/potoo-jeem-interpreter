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

pub(super) fn normalize_digits(source: &str) -> String {
    source
        .chars()
        .map(|character| match character as u32 {
            0x0660..=0x0669 => char::from(b'0' + (character as u32 - 0x0660) as u8),
            0x06F0..=0x06F9 => char::from(b'0' + (character as u32 - 0x06F0) as u8),
            _ => character,
        })
        .collect()
}

pub(super) fn diagnostic(span: Span, message: impl Into<String>) -> Diagnostic {
    Diagnostic {
        span,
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
