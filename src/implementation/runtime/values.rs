use super::*;
use std::cmp::Ordering;

// The course uses Windows-1256 character codes for numeric operations.
const WINDOWS_1256: [char; 128] = [
    '\u{20ac}', '\u{67e}', '\u{201a}', '\u{192}', '\u{201e}', '\u{2026}', '\u{2020}', '\u{2021}',
    '\u{2c6}', '\u{2030}', '\u{679}', '\u{2039}', '\u{152}', '\u{686}', '\u{698}', '\u{688}',
    '\u{6af}', '\u{2018}', '\u{2019}', '\u{201c}', '\u{201d}', '\u{2022}', '\u{2013}', '\u{2014}',
    '\u{6a9}', '\u{2122}', '\u{691}', '\u{203a}', '\u{153}', '\u{200c}', '\u{200d}', '\u{6ba}',
    '\u{a0}', '\u{60c}', '\u{a2}', '\u{a3}', '\u{a4}', '\u{a5}', '\u{a6}', '\u{a7}', '\u{a8}',
    '\u{a9}', '\u{6be}', '\u{ab}', '\u{ac}', '\u{ad}', '\u{ae}', '\u{af}', '\u{b0}', '\u{b1}',
    '\u{b2}', '\u{b3}', '\u{b4}', '\u{b5}', '\u{b6}', '\u{b7}', '\u{b8}', '\u{b9}', '\u{61b}',
    '\u{bb}', '\u{bc}', '\u{bd}', '\u{be}', '\u{61f}', '\u{6c1}', '\u{621}', '\u{622}', '\u{623}',
    '\u{624}', '\u{625}', '\u{626}', '\u{627}', '\u{628}', '\u{629}', '\u{62a}', '\u{62b}',
    '\u{62c}', '\u{62d}', '\u{62e}', '\u{62f}', '\u{630}', '\u{631}', '\u{632}', '\u{633}',
    '\u{634}', '\u{635}', '\u{636}', '\u{d7}', '\u{637}', '\u{638}', '\u{639}', '\u{63a}',
    '\u{640}', '\u{641}', '\u{642}', '\u{643}', '\u{e0}', '\u{644}', '\u{e2}', '\u{645}',
    '\u{646}', '\u{647}', '\u{648}', '\u{e7}', '\u{e8}', '\u{e9}', '\u{ea}', '\u{eb}', '\u{649}',
    '\u{64a}', '\u{ee}', '\u{ef}', '\u{64b}', '\u{64c}', '\u{64d}', '\u{64e}', '\u{f4}', '\u{64f}',
    '\u{650}', '\u{f7}', '\u{651}', '\u{f9}', '\u{652}', '\u{fb}', '\u{fc}', '\u{200e}',
    '\u{200f}', '\u{6d2}',
];

fn character_code(value: char) -> Option<i64> {
    if value.is_ascii() {
        Some(value as i64)
    } else {
        WINDOWS_1256
            .iter()
            .position(|&character| character == value)
            .map(|index| index as i64 + 128)
    }
}

fn code_character(value: i64) -> Option<char> {
    match u8::try_from(value).ok()? {
        byte @ 0..=127 => Some(byte as char),
        byte => Some(WINDOWS_1256[usize::from(byte - 128)]),
    }
}

pub(super) fn numeric_character(value: Value, span: Span) -> Result<Value, RuntimeError> {
    match value {
        Value::Character(character) => character_code(character)
            .map(Value::Integer)
            .ok_or_else(|| runtime_error(span, "character is not representable in Windows-1256")),
        value => Ok(value),
    }
}

fn checked_integer(value: i64, expected: Type) -> Option<Value> {
    let fits = match expected {
        Type::Integer => i32::try_from(value).is_ok(),
        Type::SmallInteger => i16::try_from(value).is_ok(),
        _ => false,
    };
    fits.then_some(Value::Integer(value))
}

pub(super) fn coerce_assignment(value: Value, expected: Type) -> Option<Value> {
    match (value, expected) {
        (Value::Integer(value), Type::Real) => Some(Value::Real(value as f64)),
        (Value::Integer(value), Type::SmallInteger | Type::Integer) => {
            checked_integer(value, expected)
        }
        (Value::Real(value), Type::Real) => Some(Value::Real(value)),
        (Value::Logical(value), Type::Logical) => Some(Value::Logical(value)),
        (Value::Character(value), Type::Character) => Some(Value::Character(value)),
        (Value::Character(value), Type::Integer | Type::SmallInteger) => {
            checked_integer(character_code(value)?, expected)
        }
        (Value::Character(value), Type::Real) => Some(Value::Real(character_code(value)? as f64)),
        (Value::Integer(value), Type::Character) => code_character(value).map(Value::Character),

        (Value::Pointer(value), Type::Pointer) => Some(Value::Pointer(value)),
        (value @ Value::Record { type_id, .. }, Type::Record(expected)) if type_id == expected => {
            Some(clone_value_deep(&value))
        }
        _ => None,
    }
}

pub(super) fn coerce_parameter(value: Value, expected: Type) -> Option<Value> {
    coerce_assignment(value, expected)
}

pub(super) fn parse_input_value(ty: Type, input: &str) -> Result<Value, String> {
    let trimmed = input.trim();
    let normalized = normalize_digits(trimmed);
    match ty {
        Type::Integer | Type::SmallInteger => normalized
            .parse::<i64>()
            .ok()
            .and_then(|value| checked_integer(value, ty))
            .ok_or_else(|| "expected an integer within the declared range".to_owned()),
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
        Value::Character(value) => character_code(*value).map(|code| code as f64),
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
        let (Value::Integer(dividend), Value::Integer(divisor)) = (
            numeric_character(arguments[0].clone(), span)?,
            numeric_character(arguments[1].clone(), span)?,
        ) else {
            return Err(runtime_error(
                span,
                format!("`{name}` needs integer arguments"),
            ));
        };
        let quotient = dividend
            .checked_div(divisor)
            .ok_or_else(|| runtime_error(span, "integer division by zero or overflow"))?;
        if name == "باقي" {
            let multiple = quotient
                .checked_mul(divisor)
                .ok_or_else(|| runtime_error(span, "integer remainder overflow"))?;
            return dividend
                .checked_sub(multiple)
                .map(Value::Integer)
                .ok_or_else(|| runtime_error(span, "integer remainder overflow"));
        }
        let multiple = quotient
            .checked_mul(divisor)
            .ok_or_else(|| runtime_error(span, "rounded multiple overflow"))?;
        if dividend == multiple {
            Ok(Value::Integer(dividend))
        } else {
            multiple
                .checked_add(divisor)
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
                if denominator.abs() <= 0.000001 {
                    return Ok(Value::Real(1.7_f64.powi(308)));
                }
                let result = numerator / denominator;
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
            ("صحيح", Value::Integer(value)) => checked_integer(*value, Type::Integer)
                .ok_or_else(|| runtime_error(span, "`صحيح` result is outside the integer range")),
            ("صحيح", Value::Character(value)) => {
                character_code(*value).map(Value::Integer).ok_or_else(|| {
                    runtime_error(span, "character is not representable in Windows-1256")
                })
            }
            ("صحيح", Value::Real(value)) if value.is_finite() => {
                let truncated = value.trunc();
                if truncated < i32::MIN as f64 || truncated > i32::MAX as f64 {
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
    let left = numeric_character(left, span)?;
    let right = numeric_character(right, span)?;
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
                        numeric_order(&left, &right) == Some(Ordering::Equal)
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
                if !matches!(&left, Value::Integer(_) | Value::Real(_))
                    || !matches!(&right, Value::Integer(_) | Value::Real(_))
                {
                    return Err(runtime_error(span, "comparison needs numeric values"));
                }
                let order = numeric_order(&left, &right);
                match operator {
                    Arithmetic::Greater => order == Some(Ordering::Greater),
                    Arithmetic::GreaterOrEqual => {
                        matches!(order, Some(Ordering::Greater | Ordering::Equal))
                    }
                    Arithmetic::Less => order == Some(Ordering::Less),
                    Arithmetic::LessOrEqual => {
                        matches!(order, Some(Ordering::Less | Ordering::Equal))
                    }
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

fn numeric_order(left: &Value, right: &Value) -> Option<Ordering> {
    match (left, right) {
        (Value::Integer(a), Value::Integer(b)) => Some(a.cmp(b)),
        (Value::Real(a), Value::Real(b)) => a.partial_cmp(b),
        (Value::Integer(a), Value::Real(b)) => integer_real_order(*a, *b),
        (Value::Real(a), Value::Integer(b)) => integer_real_order(*b, *a).map(Ordering::reverse),
        _ => None,
    }
}

fn integer_real_order(integer: i64, real: f64) -> Option<Ordering> {
    if real.is_nan() {
        return None;
    }
    // The upper bound is exclusive because i64::MAX rounds up as f64.
    if real >= 9_223_372_036_854_775_808.0 {
        return Some(Ordering::Less);
    }
    if real < -9_223_372_036_854_775_808.0 {
        return Some(Ordering::Greater);
    }
    match integer.cmp(&(real as i64)) {
        Ordering::Equal => 0.0_f64.partial_cmp(&real.fract()),
        order => Some(order),
    }
}

#[cfg(test)]
mod comparison_tests {
    use super::*;

    #[test]
    fn windows_1256_codes_round_trip() {
        for code in 0..=255 {
            assert_eq!(character_code(code_character(code).unwrap()), Some(code));
        }
    }

    #[test]
    fn compares_large_integers_without_rounding() {
        assert_eq!(
            numeric_order(
                &Value::Integer(9_007_199_254_740_993),
                &Value::Integer(9_007_199_254_740_992)
            ),
            Some(Ordering::Greater)
        );
        assert_eq!(
            numeric_order(
                &Value::Integer(9_007_199_254_740_993),
                &Value::Real(9_007_199_254_740_992.0)
            ),
            Some(Ordering::Greater)
        );
        assert_eq!(
            numeric_order(
                &Value::Integer(i64::MAX),
                &Value::Real(9_223_372_036_854_775_808.0)
            ),
            Some(Ordering::Less)
        );
        assert_eq!(
            numeric_order(&Value::Real(-1.5), &Value::Integer(-1)),
            Some(Ordering::Less)
        );
        assert_eq!(
            numeric_order(&Value::Real(f64::NAN), &Value::Integer(1)),
            None
        );
    }
}
