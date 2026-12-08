use super::*;

pub(super) fn coerce_assignment(value: Value, expected: Type) -> Option<Value> {
    match (value, expected) {
        (Value::Integer(value), Type::Real) => Some(Value::Real(value as f64)),
        (Value::Integer(value), Type::SmallInteger | Type::Integer) => Some(Value::Integer(value)),
        (Value::Real(value), Type::Real) => Some(Value::Real(value)),
        (Value::Logical(value), Type::Logical) => Some(Value::Logical(value)),
        (Value::Character(value), Type::Character) => Some(Value::Character(value)),
        (Value::File(value), Type::File) => Some(Value::File(value)),
        (Value::Pointer(value), Type::Pointer) => Some(Value::Pointer(value)),
        (value @ Value::Record { type_id, .. }, Type::Record(expected)) if type_id == expected => {
            Some(clone_value_deep(&value))
        }
        _ => None,
    }
}

pub(super) fn coerce_parameter(value: Value, expected: Type) -> Option<Value> {
    match (value, expected) {
        (Value::Integer(value), Type::Real) => Some(Value::Real(value as f64)),
        (Value::Integer(value), Type::SmallInteger | Type::Integer) => Some(Value::Integer(value)),
        (Value::Integer(value), Type::Character) => {
            char::from_u32(u32::try_from(value).ok()?).map(Value::Character)
        }
        (Value::Real(value), Type::Real) => Some(Value::Real(value)),
        (Value::Logical(value), Type::Logical) => Some(Value::Logical(value)),
        (Value::Character(value), Type::Character) => Some(Value::Character(value)),
        (Value::Character(value), Type::Real) => Some(Value::Real(value as u32 as f64)),
        (Value::Character(value), Type::SmallInteger | Type::Integer) => {
            Some(Value::Integer(value as u32 as i64))
        }
        (Value::File(value), Type::File) => Some(Value::File(value)),
        (Value::Pointer(value), Type::Pointer) => Some(Value::Pointer(value)),
        (value @ Value::Record { type_id, .. }, Type::Record(expected)) if type_id == expected => {
            Some(clone_value_deep(&value))
        }
        _ => None,
    }
}

pub(super) fn parse_input_value(ty: Type, input: &str) -> Result<Value, String> {
    let trimmed = input.trim();
    let normalized = normalize_digits(trimmed);
    match ty {
        Type::Integer | Type::SmallInteger => normalized
            .parse::<i64>()
            .map(Value::Integer)
            .map_err(|_| "expected an integer input".to_owned()),
        Type::Real => normalized
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite())
            .map(Value::Real)
            .ok_or_else(|| "expected a real-number input".to_owned()),
        Type::Logical => match trimmed {
            "صواب" => Ok(Value::Logical(true)),
            "خطأ" => Ok(Value::Logical(false)),
            _ => Err("expected `صواب` or `خطأ`".to_owned()),
        },
        Type::Character => {
            let character_input = input.trim_end_matches(['\r', '\n']);
            let mut chars = character_input.chars();
            let Some(value) = chars.next() else {
                return Err("expected one character".to_owned());
            };
            if chars.next().is_some() {
                Err("character input must contain one Unicode scalar".to_owned())
            } else {
                Ok(Value::Character(value))
            }
        }
        Type::Pointer => Err("pointer input is not defined by the available source".to_owned()),
        Type::File => Err("file input syntax is not defined by the available source".to_owned()),
        Type::Text
        | Type::Array
        | Type::IntegerArray
        | Type::SmallIntegerArray
        | Type::RealArray
        | Type::LogicalArray
        | Type::CharacterArray
        | Type::Record(_)
        | Type::RecordArray(_) => {
            Err("this declaration type has no source-backed input form".to_owned())
        }
    }
}

pub(super) fn numeric_to_f64(value: &Value) -> Option<f64> {
    match value {
        Value::Integer(value) => Some(*value as f64),
        Value::Real(value) => Some(*value),
        _ => None,
    }
}

pub(super) fn checked_rgb(
    red: f64,
    green: f64,
    blue: f64,
    span: Span,
) -> Result<Rgb, RuntimeError> {
    if [red, green, blue]
        .into_iter()
        .any(|channel| !(0.0..=100.0).contains(&channel))
    {
        return Err(runtime_error(
            span,
            "RGB channels must be between 0 and 100",
        ));
    }
    Ok(Rgb { red, green, blue })
}

pub(super) fn evaluate_builtin(
    name: &str,
    arguments: &[Value],
    span: Span,
) -> Result<Value, RuntimeError> {
    if matches!(name, "باقي" | "تدوير") {
        if arguments.len() != 2 {
            return Err(runtime_error(
                span,
                format!("built-in `{name}` expects two arguments"),
            ));
        }
        let (Value::Integer(dividend), Value::Integer(divisor)) = (&arguments[0], &arguments[1])
        else {
            return Err(runtime_error(
                span,
                format!("`{name}` needs integer arguments"),
            ));
        };
        let quotient = dividend
            .checked_div(*divisor)
            .ok_or_else(|| runtime_error(span, "integer division by zero or overflow"))?;
        if name == "باقي" {
            let multiple = quotient
                .checked_mul(*divisor)
                .ok_or_else(|| runtime_error(span, "integer remainder overflow"))?;
            return dividend
                .checked_sub(multiple)
                .map(Value::Integer)
                .ok_or_else(|| runtime_error(span, "integer remainder overflow"));
        }
        let multiple = quotient
            .checked_mul(*divisor)
            .ok_or_else(|| runtime_error(span, "rounded multiple overflow"))?;
        if dividend == &multiple {
            Ok(Value::Integer(*dividend))
        } else {
            multiple
                .checked_add(*divisor)
                .map(Value::Integer)
                .ok_or_else(|| runtime_error(span, "rounded multiple overflow"))
        }
    } else {
        if arguments.len() != 1 {
            return Err(runtime_error(
                span,
                format!("built-in `{name}` expects one argument"),
            ));
        }
        match (name, &arguments[0]) {
            ("جذر", value) => {
                let number = numeric_to_f64(value)
                    .ok_or_else(|| runtime_error(span, "`جذر` needs a numeric argument"))?;
                let result = number.sqrt();
                result
                    .is_finite()
                    .then_some(Value::Real(result))
                    .ok_or_else(|| runtime_error(span, "`جذر` argument is outside its real domain"))
            }
            ("جب" | "تجب", value) => {
                let number = numeric_to_f64(value).ok_or_else(|| {
                    runtime_error(span, format!("`{name}` needs a numeric argument"))
                })?;
                let result = if name == "جب" {
                    number.sin()
                } else {
                    number.cos()
                };
                result
                    .is_finite()
                    .then_some(Value::Real(result))
                    .ok_or_else(|| runtime_error(span, format!("`{name}` result is not finite")))
            }
            ("ظل" | "تظل", value) => {
                let number = numeric_to_f64(value).ok_or_else(|| {
                    runtime_error(span, format!("`{name}` needs a numeric argument"))
                })?;
                let (numerator, denominator) = if name == "ظل" {
                    (number.sin(), number.cos())
                } else {
                    (number.cos(), number.sin())
                };
                let result = if denominator.abs() <= 0.000001 {
                    1.7e308
                } else {
                    numerator / denominator
                };
                result
                    .is_finite()
                    .then_some(Value::Real(result))
                    .ok_or_else(|| runtime_error(span, format!("`{name}` result is not finite")))
            }
            ("لغ", value) => {
                let number = numeric_to_f64(value)
                    .ok_or_else(|| runtime_error(span, "`لغ` needs a numeric argument"))?;
                let result = number.ln();
                result
                    .is_finite()
                    .then_some(Value::Real(result))
                    .ok_or_else(|| runtime_error(span, "`لغ` argument is outside its real domain"))
            }
            ("صحيح", Value::Integer(value)) => Ok(Value::Integer(*value)),
            ("صحيح", Value::Real(value)) if value.is_finite() => {
                let truncated = value.trunc();
                if truncated < i64::MIN as f64 || truncated >= -(i64::MIN as f64) {
                    Err(runtime_error(
                        span,
                        "`صحيح` result is outside the integer range",
                    ))
                } else {
                    Ok(Value::Integer(truncated as i64))
                }
            }
            ("أبجدي", Value::Character(value)) => {
                Ok(Value::Logical(is_jeem_alphabetic_letter(*value)))
            }
            ("عكس", Value::Logical(value)) => Ok(Value::Logical(!value)),
            ("صحيح" | "أبجدي" | "عكس", _) => Err(runtime_error(
                span,
                format!("invalid argument type for `{name}`"),
            )),
            _ => Err(runtime_error(
                span,
                format!("predefined function `{name}` has no executable contract in this profile"),
            )),
        }
    }
}

pub(super) fn eval_binary(
    left: Value,
    operator: Arithmetic,
    right: Value,
    span: Span,
) -> Result<Value, RuntimeError> {
    if matches!(
        operator,
        Arithmetic::Greater
            | Arithmetic::GreaterOrEqual
            | Arithmetic::Less
            | Arithmetic::LessOrEqual
            | Arithmetic::Equal
            | Arithmetic::NotEqual
            | Arithmetic::And
            | Arithmetic::Or
    ) {
        let result = match operator {
            Arithmetic::Equal | Arithmetic::NotEqual => {
                let equal = match (&left, &right) {
                    (Value::Integer(_) | Value::Real(_), Value::Integer(_) | Value::Real(_)) => {
                        numeric_to_f64(&left) == numeric_to_f64(&right)
                    }
                    _ => left == right,
                };
                if operator == Arithmetic::Equal {
                    equal
                } else {
                    !equal
                }
            }
            Arithmetic::And => matches!(
                (&left, &right),
                (Value::Logical(true), Value::Logical(true))
            ),
            Arithmetic::Or => matches!(
                (&left, &right),
                (Value::Logical(false), Value::Logical(true))
                    | (Value::Logical(true), Value::Logical(false))
                    | (Value::Logical(true), Value::Logical(true))
            ),
            Arithmetic::Greater
            | Arithmetic::GreaterOrEqual
            | Arithmetic::Less
            | Arithmetic::LessOrEqual => {
                let left_number = numeric_to_f64(&left)
                    .ok_or_else(|| runtime_error(span, "comparison needs numeric values"))?;
                let right_number = numeric_to_f64(&right)
                    .ok_or_else(|| runtime_error(span, "comparison needs numeric values"))?;
                match operator {
                    Arithmetic::Greater => left_number > right_number,
                    Arithmetic::GreaterOrEqual => left_number >= right_number,
                    Arithmetic::Less => left_number < right_number,
                    Arithmetic::LessOrEqual => left_number <= right_number,
                    _ => unreachable!(),
                }
            }
            _ => unreachable!(),
        };
        return Ok(Value::Logical(result));
    }
    if operator == Arithmetic::Power {
        if let (Value::Integer(base), Value::Integer(exponent)) = (&left, &right) {
            if *exponent >= 0 {
                let exponent = u32::try_from(*exponent)
                    .map_err(|_| runtime_error(span, "integer exponent is too large"))?;
                return base
                    .checked_pow(exponent)
                    .map(Value::Integer)
                    .ok_or_else(|| runtime_error(span, "integer arithmetic overflow"));
            }
        }
        let base = numeric_to_f64(&left)
            .ok_or_else(|| runtime_error(span, "power needs numeric values"))?;
        let exponent = numeric_to_f64(&right)
            .ok_or_else(|| runtime_error(span, "power needs numeric values"))?;
        let value = base.powf(exponent);
        return value
            .is_finite()
            .then_some(Value::Real(value))
            .ok_or_else(|| runtime_error(span, "real arithmetic overflow"));
    }
    if operator == Arithmetic::IntegerDivide {
        let (Value::Integer(left), Value::Integer(right)) = (&left, &right) else {
            return Err(runtime_error(span, "integer quotient needs integer values"));
        };
        if *right == 0 {
            return Err(runtime_error(span, "division by zero"));
        }
        return left
            .checked_div(*right)
            .map(Value::Integer)
            .ok_or_else(|| runtime_error(span, "integer arithmetic overflow"));
    }
    if operator != Arithmetic::Divide
        && let (Value::Integer(left), Value::Integer(right)) = (&left, &right)
    {
        let value = match operator {
            Arithmetic::Add => left.checked_add(*right),
            Arithmetic::Subtract => left.checked_sub(*right),
            Arithmetic::Multiply => left.checked_mul(*right),
            Arithmetic::Divide | Arithmetic::IntegerDivide => unreachable!(),
            Arithmetic::Power
            | Arithmetic::Greater
            | Arithmetic::GreaterOrEqual
            | Arithmetic::Less
            | Arithmetic::LessOrEqual
            | Arithmetic::Equal
            | Arithmetic::NotEqual
            | Arithmetic::And
            | Arithmetic::Or => unreachable!(),
        };
        return value
            .map(Value::Integer)
            .ok_or_else(|| runtime_error(span, "integer arithmetic overflow"));
    }
    let left = numeric_to_f64(&left)
        .ok_or_else(|| runtime_error(span, "arithmetic operator needs numbers"))?;
    let right = numeric_to_f64(&right)
        .ok_or_else(|| runtime_error(span, "arithmetic operator needs numbers"))?;
    let value = match operator {
        Arithmetic::Add => left + right,
        Arithmetic::Subtract => left - right,
        Arithmetic::Multiply => left * right,
        Arithmetic::Divide if right == 0.0 => return Err(runtime_error(span, "division by zero")),
        Arithmetic::Divide => left / right,
        Arithmetic::IntegerDivide => {
            return Err(runtime_error(span, "integer quotient needs integer values"));
        }
        Arithmetic::Power
        | Arithmetic::Greater
        | Arithmetic::GreaterOrEqual
        | Arithmetic::Less
        | Arithmetic::LessOrEqual
        | Arithmetic::Equal
        | Arithmetic::NotEqual
        | Arithmetic::And
        | Arithmetic::Or => unreachable!(),
    };
    value
        .is_finite()
        .then_some(Value::Real(value))
        .ok_or_else(|| runtime_error(span, "real arithmetic overflow"))
}
