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
            && !self.active_libraries.contains(library)
        {
            return Err(runtime_error(
                call_span,
                format!("`{name}` requires `أدرج \"{library}\"`"),
            ));
        }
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
        if matches!(name, "أنسخ_كلمة" | "نسخ_كلمة") {
            self.check_runtime_arity(name, arguments, 2, call_span)?;
            let source = self.eval(
                &arguments[0],
                caller_declarations,
                variables,
                caller_constants,
                routines,
                executed_steps,
                caller_control,
            )?;
            let text = character_array_text(&source, call_span)?;
            let target = self.argument_cell(
                &arguments[1],
                call_span,
                caller_declarations,
                caller_constants,
                routines,
                variables,
                executed_steps,
                caller_control,
            )?;
            write_character_array(&target, &text, call_span)?;
            return Ok(None);
        }
        if name == "طول_الكلمة" {
            self.check_runtime_arity(name, arguments, 1, call_span)?;
            let value = self.eval(
                &arguments[0],
                caller_declarations,
                variables,
                caller_constants,
                routines,
                executed_steps,
                caller_control,
            )?;
            let length = character_array_text(&value, call_span)?.chars().count();
            let length =
                i64::try_from(length).map_err(|_| runtime_error(call_span, "word is too long"))?;
            return Ok(Some(Value::Integer(length)));
        }
        if name == "أقارن_كلمتين" {
            self.check_runtime_arity(name, arguments, 2, call_span)?;
            let values = self.evaluate_arguments(
                arguments,
                caller_declarations,
                caller_constants,
                routines,
                variables,
                executed_steps,
                caller_control,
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
        if name == "أقرأ_لوحة_ألوان" {
            self.check_runtime_arity(name, arguments, 2, call_span)?;
            let Expr::Variable(array_name, _) = &arguments[0] else {
                return Err(runtime_error(
                    call_span,
                    "palette output needs a declared array variable",
                ));
            };
            let path_value = self.eval(
                &arguments[1],
                caller_declarations,
                variables,
                caller_constants,
                routines,
                executed_steps,
                caller_control,
            )?;
            let path = character_array_text(&path_value, call_span)?;
            let spec =
                self.active_arrays.get(array_name).cloned().ok_or_else(|| {
                    runtime_error(call_span, "palette array shape is unavailable")
                })?;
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
            let cells = match variables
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
        if name == "أنتقي_اللون" {
            self.check_runtime_arity(name, arguments, 1, call_span)?;
            let values = self.evaluate_arguments(
                arguments,
                caller_declarations,
                caller_constants,
                routines,
                variables,
                executed_steps,
                caller_control,
            )?;
            let Value::Integer(mut palette_index) = values[0] else {
                return Err(runtime_error(call_span, "`أنتقي_اللون` needs an integer"));
            };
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
        if name == "أجعل_عقدي" {
            self.check_runtime_arity(name, arguments, 3, call_span)?;
            let values = self.evaluate_arguments(
                arguments,
                caller_declarations,
                caller_constants,
                routines,
                variables,
                executed_steps,
                caller_control,
            )?;
            let record_type_id =
                complex_record_type_id(&values[0], &self.active_records, call_span)?;
            let real = numeric_to_f64(&values[1])
                .ok_or_else(|| runtime_error(call_span, "real component must be numeric"))?;
            let imaginary = numeric_to_f64(&values[2])
                .ok_or_else(|| runtime_error(call_span, "imaginary component must be numeric"))?;
            let target = self.argument_cell(
                &arguments[0],
                call_span,
                caller_declarations,
                caller_constants,
                routines,
                variables,
                executed_steps,
                caller_control,
            )?;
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
            let values = self.evaluate_arguments(
                arguments,
                caller_declarations,
                caller_constants,
                routines,
                variables,
                executed_steps,
                caller_control,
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
            let result_index = arity - 1;
            let result_type_id =
                complex_record_type_id(&values[result_index], &self.active_records, call_span)?;
            let target = self.argument_cell(
                &arguments[result_index],
                call_span,
                caller_declarations,
                caller_constants,
                routines,
                variables,
                executed_steps,
                caller_control,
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
                caller_declarations,
                caller_constants,
                routines,
                variables,
                executed_steps,
                caller_control,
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
            caller_declarations,
            caller_constants,
            routines,
            variables,
            executed_steps,
            caller_control,
        )?;
        if name == "طويلة_عقدي" {
            let (_, real, imaginary) =
                complex_components(&values[0], &self.active_records, call_span)?;
            let value = (real * real + imaginary * imaginary).sqrt();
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
            if imaginary > 0.0 {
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

    pub(super) fn check_runtime_arity(
        &self,
        name: &str,
        arguments: &[Expr],
        expected: usize,
        span: Span,
    ) -> Result<(), RuntimeError> {
        if arguments.len() == expected {
            Ok(())
        } else {
            Err(runtime_error(
                span,
                format!("`{name}` expects {expected} arguments"),
            ))
        }
    }

    pub(super) fn evaluate_arguments(
        &mut self,
        arguments: &[Expr],
        declarations: &HashMap<String, (Type, Span)>,
        constants: &HashMap<String, Value>,
        routines: &HashMap<String, Routine>,
        variables: &mut HashMap<String, VariableCell>,
        executed_steps: &mut u64,
        control: &mut ControlFlow,
    ) -> Result<Vec<Value>, RuntimeError> {
        arguments
            .iter()
            .map(|argument| {
                self.eval(
                    argument,
                    declarations,
                    variables,
                    constants,
                    routines,
                    executed_steps,
                    control,
                )
            })
            .collect()
    }

    pub(super) fn argument_cell(
        &mut self,
        argument: &Expr,
        span: Span,
        declarations: &HashMap<String, (Type, Span)>,
        constants: &HashMap<String, Value>,
        routines: &HashMap<String, Routine>,
        variables: &mut HashMap<String, VariableCell>,
        executed_steps: &mut u64,
        control: &mut ControlFlow,
    ) -> Result<VariableCell, RuntimeError> {
        let target = match argument {
            Expr::Variable(name, _) => LValue::Variable {
                name: name.clone(),
                span,
            },
            Expr::Index(name, indexes, _) => LValue::Index {
                name: name.clone(),
                indexes: indexes.clone(),
                span,
            },
            Expr::IndexedField(name, indexes, fields, _) => LValue::IndexedField {
                name: name.clone(),
                indexes: indexes.clone(),
                fields: fields.clone(),
                span,
            },
            Expr::Field(name, fields, _) => LValue::Field {
                name: name.clone(),
                fields: fields.clone(),
                span,
            },
            _ => return Err(runtime_error(span, "argument must be writable")),
        };
        self.lvalue_cell(
            &target,
            declarations,
            variables,
            constants,
            routines,
            executed_steps,
            control,
        )
    }

    pub(super) fn read_file_integer(
        &mut self,
        handle: FileHandle,
        span: Span,
    ) -> Result<i64, RuntimeError> {
        let input = self
            .host
            .read_file_value(handle)
            .map_err(|message| runtime_error(span, format!("reading palette failed: {message}")))?;
        match parse_input_value(Type::Integer, &input)
            .map_err(|message| runtime_error(span, message))?
        {
            Value::Integer(value) => Ok(value),
            _ => Err(runtime_error(span, "palette file value must be an integer")),
        }
    }

    pub(super) fn call_routine(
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
        let Some(routine) = routines.get(name).cloned() else {
            if !is_builtin_name(name) {
                return Err(runtime_error(call_span, format!("unknown routine {name}")));
            }
            return self.call_builtin(
                name,
                arguments,
                call_span,
                caller_declarations,
                caller_constants,
                routines,
                variables,
                executed_steps,
                caller_control,
            );
        };
        if arguments.len() != routine.parameters.len() {
            return Err(runtime_error(
                call_span,
                format!("wrong argument count for {name}"),
            ));
        }
        if self.call_depth >= 256 {
            return Err(runtime_error(
                call_span,
                "routine call-depth limit exceeded",
            ));
        }
        enum Binding {
            Reference(VariableCell),
            Value(Value),
            ArrayReference(VariableCell, ArraySpec),
            ArrayValue(Value, ArraySpec),
        }
        let mut bindings = Vec::with_capacity(arguments.len());
        for (argument, parameter) in arguments.iter().zip(&routine.parameters) {
            if array_element_type(parameter.ty).is_some() {
                if let Expr::Variable(actual_name, at) = argument
                    && caller_declarations
                        .get(actual_name)
                        .is_some_and(|(actual_type, _)| *actual_type == parameter.ty)
                {
                    let spec = self
                        .active_arrays
                        .get(actual_name)
                        .cloned()
                        .ok_or_else(|| runtime_error(*at, "array shape is unavailable"))?;
                    let cell = variables
                        .entry(actual_name.clone())
                        .or_insert_with(|| Rc::new(RefCell::new(Some(make_array_value(&spec)))))
                        .clone();
                    let value = cell.borrow().clone();
                    if !matches!(&value, Some(Value::Array(_))) {
                        return Err(runtime_error(*at, "array storage is invalid"));
                    }
                    if parameter.constant {
                        let Some(value) = value else {
                            return Err(runtime_error(*at, "array storage is invalid"));
                        };
                        let value = copy_array_value(value, *at)?;
                        bindings.push(Binding::ArrayValue(value, spec));
                    } else {
                        bindings.push(Binding::ArrayReference(cell, spec));
                    }
                } else {
                    let value = self.eval(
                        argument,
                        caller_declarations,
                        variables,
                        caller_constants,
                        routines,
                        executed_steps,
                        caller_control,
                    )?;
                    let (value, spec) = match (value, parameter.ty) {
                        (Value::Text(text), Type::CharacterArray) => {
                            character_array_from_text(&text, expression_span(argument))?
                        }
                        (Value::Array(_), _) => {
                            return Err(runtime_error(
                                expression_span(argument),
                                "array parameters require a declared array variable",
                            ));
                        }
                        _ => {
                            return Err(runtime_error(
                                expression_span(argument),
                                "argument type mismatch",
                            ));
                        }
                    };
                    bindings.push(Binding::ArrayValue(value, spec));
                }
            } else if !parameter.constant {
                let cell = match argument {
                    Expr::Variable(actual_name, at)
                        if caller_declarations
                            .get(actual_name)
                            .is_some_and(|(actual_type, _)| *actual_type == parameter.ty) =>
                    {
                        if caller_constants.contains_key(actual_name) {
                            return Err(runtime_error(
                                *at,
                                "constant cannot be passed to a mutable parameter",
                            ));
                        }
                        variables
                            .entry(actual_name.clone())
                            .or_insert_with(|| Rc::new(RefCell::new(None)))
                            .clone()
                    }
                    Expr::Index(name, indexes, at)
                        if caller_declarations
                            .get(name)
                            .and_then(|(ty, _)| array_element_type(*ty))
                            == Some(parameter.ty) =>
                    {
                        let mut values = Vec::with_capacity(indexes.len());
                        for index in indexes {
                            match self.eval(
                                index,
                                caller_declarations,
                                variables,
                                caller_constants,
                                routines,
                                executed_steps,
                                caller_control,
                            )? {
                                Value::Integer(value) => values.push(value),
                                _ => {
                                    return Err(runtime_error(
                                        *at,
                                        "array index must be an integer",
                                    ));
                                }
                            }
                        }
                        array_element_cell(
                            name,
                            &values,
                            &self.active_arrays,
                            &self.active_records,
                            variables,
                            *at,
                        )?
                    }
                    Expr::IndexedField(name, indexes, fields, at)
                        if runtime_lvalue_type(
                            &LValue::IndexedField {
                                name: name.clone(),
                                indexes: indexes.clone(),
                                fields: fields.clone(),
                                span: *at,
                            },
                            caller_declarations,
                            &self.active_records,
                        )
                        .is_ok_and(|ty| ty == parameter.ty) =>
                    {
                        self.lvalue_cell(
                            &LValue::IndexedField {
                                name: name.clone(),
                                indexes: indexes.clone(),
                                fields: fields.clone(),
                                span: *at,
                            },
                            caller_declarations,
                            variables,
                            caller_constants,
                            routines,
                            executed_steps,
                            caller_control,
                        )?
                    }
                    Expr::Field(name, fields, at)
                        if runtime_lvalue_type(
                            &LValue::Field {
                                name: name.clone(),
                                fields: fields.clone(),
                                span: *at,
                            },
                            caller_declarations,
                            &self.active_records,
                        )
                        .is_ok_and(|ty| ty == parameter.ty) =>
                    {
                        self.lvalue_cell(
                            &LValue::Field {
                                name: name.clone(),
                                fields: fields.clone(),
                                span: *at,
                            },
                            caller_declarations,
                            variables,
                            caller_constants,
                            routines,
                            executed_steps,
                            caller_control,
                        )?
                    }
                    _ => {
                        let value = self.eval(
                            argument,
                            caller_declarations,
                            variables,
                            caller_constants,
                            routines,
                            executed_steps,
                            caller_control,
                        )?;
                        let value = coerce_parameter(value, parameter.ty)
                            .ok_or_else(|| runtime_error(call_span, "argument type mismatch"))?;
                        bindings.push(Binding::Value(value));
                        continue;
                    }
                };
                bindings.push(Binding::Reference(cell));
            } else {
                let value = self.eval(
                    argument,
                    caller_declarations,
                    variables,
                    caller_constants,
                    routines,
                    executed_steps,
                    caller_control,
                )?;
                let value = coerce_parameter(value, parameter.ty)
                    .ok_or_else(|| runtime_error(call_span, "argument type mismatch"))?;
                bindings.push(Binding::Value(value));
            }
        }
        let mut frame: HashMap<String, VariableCell> = variables
            .iter()
            .filter(|(name, _)| {
                routine.visible_globals.contains_key(*name)
                    && !routine.declarations.contains_key(*name)
            })
            .map(|(name, cell)| (name.clone(), cell.clone()))
            .collect();
        let previous_arrays =
            std::mem::replace(&mut self.active_arrays, routine.visible_arrays.clone());
        self.active_arrays.extend(routine.arrays.clone());
        for (name, spec) in &routine.arrays {
            frame.insert(
                name.clone(),
                Rc::new(RefCell::new(Some(make_array_value(spec)))),
            );
        }
        for (name, (ty, _)) in &routine.declarations {
            if let Type::Record(type_id) = ty {
                frame.insert(
                    name.clone(),
                    Rc::new(RefCell::new(Some(make_record_value(
                        *type_id,
                        &self.active_records,
                    )))),
                );
            }
        }
        let constants = routine.visible_constants.clone();
        for (parameter, binding) in routine.parameters.iter().zip(bindings) {
            match binding {
                Binding::Reference(cell) => {
                    frame.insert(parameter.name.clone(), cell);
                }
                Binding::Value(value) => {
                    frame.insert(parameter.name.clone(), Rc::new(RefCell::new(Some(value))));
                }
                Binding::ArrayReference(cell, spec) => {
                    self.active_arrays.insert(parameter.name.clone(), spec);
                    frame.insert(parameter.name.clone(), cell);
                }
                Binding::ArrayValue(value, spec) => {
                    self.active_arrays.insert(parameter.name.clone(), spec);
                    frame.insert(parameter.name.clone(), Rc::new(RefCell::new(Some(value))));
                }
            }
        }
        let mut declarations = routine.visible_globals.clone();
        declarations.extend(routine.declarations.clone());
        self.call_depth += 1;
        let mut flow = ControlFlow::Continue;
        let result = self.execute_block(
            &routine.statements,
            &declarations,
            &constants,
            routines,
            &mut frame,
            executed_steps,
            &mut flow,
        );
        self.call_depth -= 1;
        self.active_arrays = previous_arrays;
        result?;
        match flow {
            ControlFlow::Halt => {
                *caller_control = ControlFlow::Halt;
                Ok(None)
            }
            ControlFlow::Return(value) => match (routine.return_type, value) {
                (None, None) => Ok(None),
                (None, Some(_)) => Err(runtime_error(
                    routine.span,
                    "algorithm cannot return a value",
                )),
                (Some(_), None) => Err(runtime_error(
                    routine.span,
                    "function returned without a value",
                )),
                (Some(ty), Some(value)) => coerce_assignment(value, ty)
                    .map(Some)
                    .ok_or_else(|| runtime_error(routine.span, "function return type mismatch")),
            },
            ControlFlow::Continue if routine.return_type.is_some() => Err(runtime_error(
                routine.span,
                "function ended without a return value",
            )),
            ControlFlow::Continue => Ok(None),
        }
    }
}
