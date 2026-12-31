use super::statements::ExecutionContext;
use super::*;

impl<H: Host> Interpreter<H> {
    pub(super) fn call_builtin(
        &mut self,
        name: &str,
        arguments: &[Expr],
        call_span: Span,
        caller_declarations: &HashMap<String, (Type, Span)>,
        caller_constants: &HashMap<String, Value>,
        routines: &HashMap<String, Routine>,
        variables: &mut HashMap<String, VariableCell>,
        executed_steps: &mut u64,
        caller_control: &mut ControlFlow,
    ) -> Result<Option<Value>, RuntimeError> {
        if let Some(library) = builtin_library(name)
            && (!self.active_libraries.contains(library)
                || self
                    .library_spans
                    .get(library)
                    .is_none_or(|at| at.line > call_span.line))
        {
            return Err(runtime_error(
                call_span,
                format!("`{name}` requires `أدرج \"{library}\"`"),
            ));
        }
        let context = ExecutionContext {
            declarations: caller_declarations,
            constants: caller_constants,
            routines,
            variables,
            executed_steps,
            control: caller_control,
        };
        match name {
            "حدس" | "حدع" => self.call_drawing_dimensions(name, arguments, call_span),
            "أنسخ_كلمة" | "نسخ_كلمة" | "طول_الكلمة" | "أقارن_كلمتين" => {
                self.call_word_builtins(name, arguments, call_span, context)
            }
            "أقرأ_لوحة_ألوان" => {
                self.call_palette_builtin(name, arguments, call_span, context)
            }
            "أنتقي_اللون" => {
                self.call_color_selection(name, arguments, call_span, context)
            }
            "أجعل_عقدي"
            | "أجمع_عقدي"
            | "أضرب_عقدي"
            | "مرافق_عقدي"
            | "أقرأ_عقدي"
            | "طويلة_عقدي"
            | "أرسم_عقدي"
            | "أكتب_عقدي" => {
                self.call_complex_builtins(name, arguments, call_span, context)
            }
            _ => self.call_standard_builtin(name, arguments, call_span, context),
        }
    }

    fn call_drawing_dimensions(
        &mut self,
        name: &str,
        arguments: &[Expr],
        call_span: Span,
    ) -> Result<Option<Value>, RuntimeError> {
        if name == "حدس" || name == "حدع" {
            if !arguments.is_empty() {
                return Err(runtime_error(
                    call_span,
                    format!("`{name}` takes no arguments"),
                ));
            }
            let (width, height) = self
                .host
                .drawing_bounds()
                .map_err(|message| runtime_error(call_span, message))?;
            return Ok(Some(Value::Integer(if name == "حدس" {
                width
            } else {
                height
            })));
        }
        Ok(None)
    }

    fn check_word_shape(
        &self,
        argument: &Expr,
        declarations: &HashMap<String, (Type, Span)>,
        span: Span,
    ) -> Result<(), RuntimeError> {
        let (name, fields) = match argument {
            Expr::Variable(name, _) => (name.as_str(), &[][..]),
            Expr::Field(name, fields, _) | Expr::IndexedField(name, _, fields, _) => {
                (name.as_str(), fields.as_slice())
            }
            _ => return Ok(()),
        };
        if let Some(spec) = array_spec_for_path(
            name,
            fields,
            declarations,
            &self.active_arrays,
            &self.active_records,
        ) && (spec.element_type != Type::Character || spec.dimensions.len() != 1)
        {
            return Err(runtime_error(
                span,
                "word operations require a one-dimensional character array",
            ));
        }
        Ok(())
    }

    fn call_word_builtins(
        &mut self,
        name: &str,
        arguments: &[Expr],
        call_span: Span,
        context: ExecutionContext<'_>,
    ) -> Result<Option<Value>, RuntimeError> {
        for argument in arguments {
            self.check_word_shape(argument, context.declarations, call_span)?;
        }
        if matches!(name, "أنسخ_كلمة" | "نسخ_كلمة") {
            self.check_runtime_arity(name, arguments, 2, call_span)?;
            let source = self.eval(
                &arguments[0],
                context.declarations,
                context.variables,
                context.constants,
                context.routines,
                context.executed_steps,
                context.control,
            )?;
            let text = character_array_text(&source, call_span)?;
            let target = self.argument_cell(
                &arguments[1],
                call_span,
                context.declarations,
                context.constants,
                context.routines,
                context.variables,
                context.executed_steps,
                context.control,
            )?;
            write_character_array(&target, &text, call_span)?;
            return Ok(None);
        }
        if name == "طول_الكلمة" {
            self.check_runtime_arity(name, arguments, 1, call_span)?;
            let borrowed_length = match &arguments[0] {
                Expr::Variable(name, _) if self.execution_depth < MAX_EXECUTION_DEPTH => context
                    .variables
                    .get(name)
                    .and_then(|cell| {
                        cell.borrow()
                            .as_ref()
                            .map(|value| character_array_length(value, call_span))
                    })
                    .or_else(|| {
                        context
                            .constants
                            .get(name)
                            .map(|value| character_array_length(value, call_span))
                    }),
                _ => None,
            };
            let length = match borrowed_length {
                Some(length) => length?,
                None => {
                    let value = self.eval(
                        &arguments[0],
                        context.declarations,
                        context.variables,
                        context.constants,
                        context.routines,
                        context.executed_steps,
                        context.control,
                    )?;
                    character_array_length(&value, call_span)?
                }
            };
            let length =
                i64::try_from(length).map_err(|_| runtime_error(call_span, "word is too long"))?;
            return Ok(Some(Value::Integer(length)));
        }
        if name == "أقارن_كلمتين" {
            self.check_runtime_arity(name, arguments, 2, call_span)?;
            let values = self.evaluate_arguments(
                arguments,
                context.declarations,
                context.constants,
                context.routines,
                context.variables,
                context.executed_steps,
                context.control,
            )?;
            let left = character_array_text(&values[0], call_span)?;
            let right = character_array_text(&values[1], call_span)?;
            let comparison = match left.chars().cmp(right.chars()) {
                std::cmp::Ordering::Less => -1,
                std::cmp::Ordering::Equal => 0,
                std::cmp::Ordering::Greater => 1,
            };
            return Ok(Some(Value::Integer(comparison)));
        }
        Ok(None)
    }

    fn call_palette_builtin(
        &mut self,
        name: &str,
        arguments: &[Expr],
        call_span: Span,
        context: ExecutionContext<'_>,
    ) -> Result<Option<Value>, RuntimeError> {
        if name == "أقرأ_لوحة_ألوان" {
            self.check_runtime_arity(name, arguments, 2, call_span)?;
            let Expr::Variable(array_name, _) = &arguments[0] else {
                return Err(runtime_error(
                    call_span,
                    "palette output needs a declared array variable",
                ));
            };
            self.check_word_shape(&arguments[1], context.declarations, call_span)?;
            let path_value = self.eval(
                &arguments[1],
                context.declarations,
                context.variables,
                context.constants,
                context.routines,
                context.executed_steps,
                context.control,
            )?;
            let path = character_array_text(&path_value, call_span)?;
            let spec =
                self.active_arrays.get(array_name).cloned().ok_or_else(|| {
                    runtime_error(call_span, "palette array shape is unavailable")
                })?;
            if spec.dimensions.len() != 1 {
                return Err(runtime_error(call_span, "palette must be one-dimensional"));
            }
            let Type::Record(color_type_id) = spec.element_type else {
                return Err(runtime_error(
                    call_span,
                    "palette array element type is invalid",
                ));
            };
            if self
                .active_records
                .get(&color_type_id)
                .is_none_or(|record| record.name != "لون")
            {
                return Err(runtime_error(
                    call_span,
                    "palette array must contain `لون` values",
                ));
            }
            let cells = match context
                .variables
                .get(array_name)
                .and_then(|cell| cell.borrow().clone())
            {
                Some(Value::Array(cells)) => cells,
                _ => return Err(runtime_error(call_span, "palette array storage is invalid")),
            };
            let handle = match self.host.open_file(&path, FileMode::Read) {
                Ok(handle) => handle,
                Err(_) => {
                    self.host
                        .output(" لم أتمكن من فتح ملف الألوان !\n")
                        .map_err(|message| {
                            runtime_error(call_span, format!("output failed: {message}"))
                        })?;
                    return Ok(Some(Value::Integer(0)));
                }
            };
            let read_result = (|| {
                let count = self.read_file_integer(handle, call_span)?;
                let count = usize::try_from(count)
                    .ok()
                    .filter(|count| *count <= cells.len())
                    .ok_or_else(|| {
                        runtime_error(call_span, "palette color count is out of range")
                    })?;
                for element in cells.iter().take(count) {
                    let red = self.read_file_integer(handle, call_span)?;
                    let green = self.read_file_integer(handle, call_span)?;
                    let blue = self.read_file_integer(handle, call_span)?;
                    let mut record = make_record_value(color_type_id, &self.active_records);
                    write_record_integer_fields(
                        &mut record,
                        color_type_id,
                        [("ح", red), ("خ", green), ("ز", blue)],
                        call_span,
                    )?;
                    *element.borrow_mut() = Some(record);
                }
                Ok(Value::Integer(count as i64))
            })();
            let close_result = self.host.close_file(handle);
            return match (read_result, close_result) {
                (Err(error), _) => Err(error),
                (Ok(_), Err(message)) => Err(runtime_error(
                    call_span,
                    format!("closing palette failed: {message}"),
                )),
                (Ok(value), Ok(())) => Ok(Some(value)),
            };
        }
        Ok(None)
    }

    fn call_color_selection(
        &mut self,
        name: &str,
        arguments: &[Expr],
        call_span: Span,
        context: ExecutionContext<'_>,
    ) -> Result<Option<Value>, RuntimeError> {
        if name == "أنتقي_اللون" {
            self.check_runtime_arity(name, arguments, 1, call_span)?;
            let values = self.evaluate_arguments(
                arguments,
                context.declarations,
                context.constants,
                context.routines,
                context.variables,
                context.executed_steps,
                context.control,
            )?;
            let Value::Integer(mut palette_index) = values[0] else {
                return Err(runtime_error(call_span, "`أنتقي_اللون` needs an integer"));
            };
            if palette_index < 0 {
                return Err(runtime_error(
                    call_span,
                    "palette index must be nonnegative",
                ));
            }
            let mut channels = [0.0; 3];
            for channel in &mut channels {
                let quotient = palette_index / 2;
                *channel = (palette_index - quotient * 2) as f64 * 100.0;
                palette_index = quotient;
            }
            let color = Rgb {
                red: channels[0],
                green: channels[1],
                blue: channels[2],
            };
            self.host
                .draw_command(DrawingCommand::SetStrokeColor(color))
                .map_err(|message| {
                    runtime_error(call_span, format!("drawing failed: {message}"))
                })?;
            self.host
                .draw_command(DrawingCommand::SetFillColor(color))
                .map_err(|message| {
                    runtime_error(call_span, format!("drawing failed: {message}"))
                })?;
            return Ok(None);
        }
        Ok(None)
    }

    fn call_complex_builtins(
        &mut self,
        name: &str,
        arguments: &[Expr],
        call_span: Span,
        context: ExecutionContext<'_>,
    ) -> Result<Option<Value>, RuntimeError> {
        if name == "أجعل_عقدي" {
            self.check_runtime_arity(name, arguments, 3, call_span)?;
            let target = self.argument_cell(
                &arguments[0],
                call_span,
                context.declarations,
                context.constants,
                context.routines,
                context.variables,
                context.executed_steps,
                context.control,
            )?;
            let record_type_id = complex_record_type_id(
                target
                    .borrow()
                    .as_ref()
                    .ok_or_else(|| runtime_error(call_span, "complex value is uninitialized"))?,
                &self.active_records,
                call_span,
            )?;
            let values = self.evaluate_arguments(
                &arguments[1..],
                context.declarations,
                context.constants,
                context.routines,
                context.variables,
                context.executed_steps,
                context.control,
            )?;
            let real = numeric_to_f64(&values[0])
                .ok_or_else(|| runtime_error(call_span, "real component must be numeric"))?;
            let imaginary = numeric_to_f64(&values[1])
                .ok_or_else(|| runtime_error(call_span, "imaginary component must be numeric"))?;
            write_record_real_fields(
                &target,
                record_type_id,
                [("ح", real), ("خ", imaginary)],
                call_span,
            )?;
            return Ok(None);
        }
        if matches!(name, "أجمع_عقدي" | "أضرب_عقدي" | "مرافق_عقدي") {
            let arity = if name == "مرافق_عقدي" { 2 } else { 3 };
            self.check_runtime_arity(name, arguments, arity, call_span)?;
            let result_index = arity - 1;
            let values = self.evaluate_arguments(
                &arguments[..result_index],
                context.declarations,
                context.constants,
                context.routines,
                context.variables,
                context.executed_steps,
                context.control,
            )?;
            let (_, left_real, left_imaginary) =
                complex_components(&values[0], &self.active_records, call_span)?;
            let (result_real, result_imaginary) = if name == "مرافق_عقدي" {
                (left_real, -left_imaginary)
            } else {
                let (_, right_real, right_imaginary) =
                    complex_components(&values[1], &self.active_records, call_span)?;
                if name == "أجمع_عقدي" {
                    (left_real + right_real, left_imaginary + right_imaginary)
                } else {
                    (
                        left_real * right_real - left_imaginary * right_imaginary,
                        left_real * right_imaginary + left_imaginary * right_real,
                    )
                }
            };
            let target = self.argument_cell(
                &arguments[result_index],
                call_span,
                context.declarations,
                context.constants,
                context.routines,
                context.variables,
                context.executed_steps,
                context.control,
            )?;
            let result_type_id = complex_record_type_id(
                target
                    .borrow()
                    .as_ref()
                    .ok_or_else(|| runtime_error(call_span, "complex value is uninitialized"))?,
                &self.active_records,
                call_span,
            )?;
            write_record_real_fields(
                &target,
                result_type_id,
                [("ح", result_real), ("خ", result_imaginary)],
                call_span,
            )?;
            return Ok(None);
        }
        if name == "أقرأ_عقدي" {
            self.check_runtime_arity(name, arguments, 1, call_span)?;
            let target = self.argument_cell(
                &arguments[0],
                call_span,
                context.declarations,
                context.constants,
                context.routines,
                context.variables,
                context.executed_steps,
                context.control,
            )?;
            let value = target
                .borrow()
                .clone()
                .ok_or_else(|| runtime_error(call_span, "complex value is uninitialized"))?;
            let record_type_id = complex_record_type_id(&value, &self.active_records, call_span)?;
            let real_input = self
                .host
                .input()
                .map_err(|message| runtime_error(call_span, format!("input failed: {message}")))?;
            let real = parse_input_value(Type::Real, &real_input)
                .map_err(|message| runtime_error(call_span, message))?;
            let imaginary_input = self
                .host
                .input()
                .map_err(|message| runtime_error(call_span, format!("input failed: {message}")))?;
            let imaginary = parse_input_value(Type::Real, &imaginary_input)
                .map_err(|message| runtime_error(call_span, message))?;
            let (Value::Real(real), Value::Real(imaginary)) = (real, imaginary) else {
                return Err(runtime_error(call_span, "complex input must be numeric"));
            };
            write_record_real_fields(
                &target,
                record_type_id,
                [("ح", real), ("خ", imaginary)],
                call_span,
            )?;
            return Ok(None);
        }
        let values = self.evaluate_arguments(
            arguments,
            context.declarations,
            context.constants,
            context.routines,
            context.variables,
            context.executed_steps,
            context.control,
        )?;
        if name == "طويلة_عقدي" {
            let (_, real, imaginary) =
                complex_components(&values[0], &self.active_records, call_span)?;
            let value = real.hypot(imaginary);
            return value
                .is_finite()
                .then_some(Some(Value::Real(value)))
                .ok_or_else(|| runtime_error(call_span, "complex magnitude is not finite"));
        }
        if name == "أرسم_عقدي" {
            let (_, real, imaginary) =
                complex_components(&values[0], &self.active_records, call_span)?;
            let (width, height) = self
                .host
                .drawing_bounds()
                .map_err(|message| runtime_error(call_span, message))?;
            self.host
                .draw_command(DrawingCommand::Line(vec![
                    Point {
                        x: (width / 2) as f64,
                        y: (height / 2) as f64,
                    },
                    Point {
                        x: (width / 2) as f64 + real,
                        y: (height / 2) as f64 + imaginary,
                    },
                ]))
                .map_err(|message| {
                    runtime_error(call_span, format!("drawing failed: {message}"))
                })?;
            return Ok(None);
        }
        if name == "أكتب_عقدي" {
            let (_, real, imaginary) =
                complex_components(&values[0], &self.active_records, call_span)?;
            self.host
                .output(&Value::Real(real).to_string())
                .map_err(|message| runtime_error(call_span, format!("output failed: {message}")))?;
            if imaginary >= 0.0 {
                self.host.output(" + ").map_err(|message| {
                    runtime_error(call_span, format!("output failed: {message}"))
                })?;
            }
            self.host
                .output(&format!("{} ت", Value::Real(imaginary)))
                .map_err(|message| runtime_error(call_span, format!("output failed: {message}")))?;
            return Ok(None);
        }
        let value = evaluate_builtin(name, &values, call_span)?;
        Ok(Some(value))
    }

    fn call_standard_builtin(
        &mut self,
        name: &str,
        arguments: &[Expr],
        call_span: Span,
        context: ExecutionContext<'_>,
    ) -> Result<Option<Value>, RuntimeError> {
        let values = self.evaluate_arguments(
            arguments,
            context.declarations,
            context.constants,
            context.routines,
            context.variables,
            context.executed_steps,
            context.control,
        )?;
        let value = evaluate_builtin(name, &values, call_span)?;
        Ok(Some(value))
    }
}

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

pub(super) fn character_array_text(value: &Value, span: Span) -> Result<String, RuntimeError> {
    if let Value::Text(text) = value {
        return Ok(text.clone());
    }
    let mut text = String::new();
    visit_character_array(value, span, |character| text.push(character))?;
    Ok(text)
}

fn character_array_length(value: &Value, span: Span) -> Result<usize, RuntimeError> {
    if let Value::Text(text) = value {
        return Ok(text.chars().count());
    }
    let mut length = 0;
    visit_character_array(value, span, |_| length += 1)?;
    Ok(length)
}

fn visit_character_array(
    value: &Value,
    span: Span,
    mut visit: impl FnMut(char),
) -> Result<(), RuntimeError> {
    let Value::Array(cells) = value else {
        return Err(runtime_error(span, "expected a character array"));
    };
    for cell in cells {
        let value = cell.borrow();
        let Some(value) = value.as_ref() else {
            return Err(runtime_error(
                span,
                "character array contains an uninitialized cell",
            ));
        };
        let Value::Character(character) = value else {
            return Err(runtime_error(span, "array is not a character array"));
        };
        if *character == '\0' {
            return Ok(());
        }
        visit(*character);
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
    if values.iter().any(|(_, value)| !value.is_finite()) {
        return Err(runtime_error(span, "complex result is not finite"));
    }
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
