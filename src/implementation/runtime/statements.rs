use super::*;
use std::borrow::Cow;

impl<H: Host> Interpreter<H> {
    pub(super) fn execute_block(
        &mut self,
        statements: &[Stmt],
        declarations: &HashMap<String, (Type, Span)>,
        constants: &HashMap<String, Value>,
        routines: &HashMap<String, Routine>,
        variables: &mut HashMap<String, VariableCell>,
        executed_steps: &mut u64,
        control: &mut ControlFlow,
    ) -> Result<(), RuntimeError> {
        for statement in statements {
            if !matches!(control, ControlFlow::Continue) {
                break;
            }
            let at = *statement_span(statement);
            self.tick(*executed_steps, at)?;
            *executed_steps += 1;
            match statement {
                Stmt::Assign { target, value, .. } => {
                    if matches!(target, LValue::Variable { name, .. } if constants.contains_key(name))
                    {
                        return Err(runtime_error(at, "cannot assign to a constant"));
                    }
                    let value = self.eval(
                        value,
                        declarations,
                        variables,
                        constants,
                        routines,
                        executed_steps,
                        control,
                    )?;
                    let ty = runtime_lvalue_type(target, declarations, &self.active_records)?;
                    if array_element_type(ty).is_some() {
                        return Err(runtime_error(at, "whole-array assignment is not defined"));
                    }
                    let value = coerce_assignment(value, ty).ok_or_else(|| {
                        runtime_error(at, "assigned value has an incompatible type")
                    })?;
                    let cell = self.lvalue_cell(
                        target,
                        declarations,
                        variables,
                        constants,
                        routines,
                        executed_steps,
                        control,
                    )?;
                    *cell.borrow_mut() = Some(value);
                }
                Stmt::Read { targets, span } => {
                    for target in targets {
                        let input = self.host.input().map_err(|message| RuntimeError {
                            span: *span,
                            message: format!("input failed: {message}"),
                        })?;
                        if let LValue::Variable { name, .. } = target
                            && let Some(spec) = self.active_arrays.get(name)
                        {
                            let Value::Array(cells) = variables
                                .get(name)
                                .and_then(|cell| cell.borrow().clone())
                                .ok_or_else(|| runtime_error(*span, "array is unavailable"))?
                            else {
                                return Err(runtime_error(*span, "array storage is invalid"));
                            };
                            read_character_array(&cells, spec, &input)
                                .map_err(|message| runtime_error(*span, message))?;
                            continue;
                        }
                        let ty = runtime_lvalue_type(target, declarations, &self.active_records)?;
                        let value = parse_input_value(ty, &input)
                            .map_err(|message| runtime_error(*span, message))?;
                        let cell = self.lvalue_cell(
                            target,
                            declarations,
                            variables,
                            constants,
                            routines,
                            executed_steps,
                            control,
                        )?;
                        *cell.borrow_mut() = Some(value);
                    }
                }
                Stmt::Write { parts, span } => {
                    for part in parts {
                        let text = match part {
                            OutputPart::Text(text) => Cow::Borrowed(text.as_str()),
                            OutputPart::Expression(expr) => Cow::Owned(
                                self.eval(
                                    expr,
                                    declarations,
                                    variables,
                                    constants,
                                    routines,
                                    executed_steps,
                                    control,
                                )?
                                .to_string(),
                            ),
                            OutputPart::Newline => Cow::Borrowed("\n"),
                        };
                        self.host
                            .output(text.as_ref())
                            .map_err(|message| RuntimeError {
                                span: *span,
                                message: format!("output failed: {message}"),
                            })?;
                    }
                }
                Stmt::While {
                    condition,
                    body,
                    span,
                } => loop {
                    if !matches!(control, ControlFlow::Continue) {
                        break;
                    }
                    self.tick(*executed_steps, *span)?;
                    *executed_steps += 1;
                    if !self.eval_condition(
                        condition,
                        declarations,
                        variables,
                        constants,
                        routines,
                        executed_steps,
                        control,
                    )? {
                        break;
                    }
                    self.execute_block(
                        body,
                        declarations,
                        constants,
                        routines,
                        variables,
                        executed_steps,
                        control,
                    )?;
                },
                Stmt::RepeatUntil {
                    condition,
                    body,
                    span,
                } => loop {
                    if !matches!(control, ControlFlow::Continue) {
                        break;
                    }
                    self.tick(*executed_steps, *span)?;
                    *executed_steps += 1;
                    self.execute_block(
                        body,
                        declarations,
                        constants,
                        routines,
                        variables,
                        executed_steps,
                        control,
                    )?;
                    if !matches!(control, ControlFlow::Continue)
                        || self.eval_condition(
                            condition,
                            declarations,
                            variables,
                            constants,
                            routines,
                            executed_steps,
                            control,
                        )?
                    {
                        break;
                    }
                },
                Stmt::Counted { count, body, span } => {
                    let count = self.eval(
                        count,
                        declarations,
                        variables,
                        constants,
                        routines,
                        executed_steps,
                        control,
                    )?;
                    let Value::Integer(count) = count else {
                        return Err(runtime_error(*span, "counted loop requires an integer"));
                    };
                    for _ in 0..count.max(0) {
                        if !matches!(control, ControlFlow::Continue) {
                            break;
                        }
                        self.tick(*executed_steps, *span)?;
                        *executed_steps += 1;
                        self.execute_block(
                            body,
                            declarations,
                            constants,
                            routines,
                            variables,
                            executed_steps,
                            control,
                        )?;
                    }
                }
                Stmt::For {
                    name,
                    start,
                    end,
                    step,
                    body,
                    span,
                } => {
                    let start = self.eval(
                        start,
                        declarations,
                        variables,
                        constants,
                        routines,
                        executed_steps,
                        control,
                    )?;
                    let end = self.eval(
                        end,
                        declarations,
                        variables,
                        constants,
                        routines,
                        executed_steps,
                        control,
                    )?;
                    let step = match step {
                        Some(expr) => self.eval(
                            expr,
                            declarations,
                            variables,
                            constants,
                            routines,
                            executed_steps,
                            control,
                        )?,
                        None => Value::Integer(1),
                    };
                    let (Value::Integer(mut current), Value::Integer(end), Value::Integer(step)) =
                        (start, end, step)
                    else {
                        return Err(runtime_error(*span, "range values must be integers"));
                    };
                    if step == 0 {
                        return Err(runtime_error(*span, "range step cannot be zero"));
                    }
                    loop {
                        if !matches!(control, ControlFlow::Continue)
                            || if step > 0 {
                                current > end
                            } else {
                                current < end
                            }
                        {
                            break;
                        }
                        self.tick(*executed_steps, *span)?;
                        *executed_steps += 1;
                        let ty = declarations.get(name).map(|(ty, _)| *ty).ok_or_else(|| {
                            runtime_error(*span, format!("undeclared loop variable {name}"))
                        })?;
                        let value = coerce_assignment(Value::Integer(current), ty)
                            .ok_or_else(|| runtime_error(*span, "invalid loop variable type"))?;
                        set_variable(variables, name, value);
                        self.execute_block(
                            body,
                            declarations,
                            constants,
                            routines,
                            variables,
                            executed_steps,
                            control,
                        )?;
                        if current == end {
                            break;
                        }
                        current = current
                            .checked_add(step)
                            .ok_or_else(|| runtime_error(*span, "range value overflow"))?;
                    }
                }
                Stmt::Call {
                    name,
                    arguments,
                    span,
                } => {
                    let _ = self.call_routine(
                        name,
                        arguments,
                        *span,
                        declarations,
                        constants,
                        routines,
                        variables,
                        executed_steps,
                        control,
                    )?;
                }
                Stmt::Return { value, .. } => {
                    let value = value
                        .as_ref()
                        .map(|expr| {
                            self.eval(
                                expr,
                                declarations,
                                variables,
                                constants,
                                routines,
                                executed_steps,
                                control,
                            )
                        })
                        .transpose()?;
                    if matches!(control, ControlFlow::Continue) {
                        *control = ControlFlow::Return(value);
                    }
                }
                Stmt::Terminate { .. } => *control = ControlFlow::Halt,
                Stmt::If {
                    condition,
                    then_body,
                    else_body,
                    ..
                } => {
                    let body = if self.eval_condition(
                        condition,
                        declarations,
                        variables,
                        constants,
                        routines,
                        executed_steps,
                        control,
                    )? {
                        then_body
                    } else {
                        else_body
                    };
                    self.execute_block(
                        body,
                        declarations,
                        constants,
                        routines,
                        variables,
                        executed_steps,
                        control,
                    )?;
                }
                Stmt::Draw { geometry, span } => {
                    let command = self.drawing_command(
                        geometry,
                        *span,
                        declarations,
                        variables,
                        constants,
                        routines,
                        executed_steps,
                        control,
                    )?;
                    self.host
                        .draw_command(command)
                        .map_err(|message| RuntimeError {
                            span: *span,
                            message: format!("drawing failed: {message}"),
                        })?;
                }
                Stmt::OpenFile {
                    name,
                    path,
                    mode,
                    span,
                } => {
                    if declarations.get(name).map(|(ty, _)| *ty) != Some(Type::File) {
                        return Err(runtime_error(
                            *span,
                            format!("`{name}` is not a file variable"),
                        ));
                    }
                    let path = match self.eval(
                        path,
                        declarations,
                        variables,
                        constants,
                        routines,
                        executed_steps,
                        control,
                    )? {
                        Value::Text(path) => path,
                        _ => return Err(runtime_error(*span, "file path must be text")),
                    };
                    if matches!(
                        variables.get(name).and_then(|cell| cell.borrow().clone()),
                        Some(Value::File(Some(_)))
                    ) {
                        return Err(runtime_error(
                            *span,
                            format!("file `{name}` is already open"),
                        ));
                    }
                    let handle =
                        self.host
                            .open_file(&path, *mode)
                            .map_err(|message| RuntimeError {
                                span: *span,
                                message: format!("opening file failed: {message}"),
                            })?;
                    set_variable(variables, name, Value::File(Some(handle)));
                }
                Stmt::ReadFile {
                    name,
                    targets,
                    span,
                } => {
                    let handle = open_file_handle(name, variables, *span)?;
                    for target in targets {
                        let ty = runtime_lvalue_type(target, declarations, &self.active_records)?;
                        let input =
                            self.host
                                .read_file_value(handle)
                                .map_err(|message| RuntimeError {
                                    span: *span,
                                    message: format!("reading file failed: {message}"),
                                })?;
                        if let LValue::Variable {
                            name: target_name, ..
                        } = target
                            && let Some(spec) = self.active_arrays.get(target_name)
                        {
                            let Value::Array(cells) = variables
                                .get(target_name)
                                .and_then(|cell| cell.borrow().clone())
                                .ok_or_else(|| runtime_error(*span, "array is unavailable"))?
                            else {
                                return Err(runtime_error(*span, "array storage is invalid"));
                            };
                            read_character_array(&cells, spec, &input)
                                .map_err(|message| runtime_error(*span, message))?;
                            continue;
                        }
                        let value = parse_input_value(ty, &input)
                            .map_err(|message| runtime_error(*span, message))?;
                        let cell = self.lvalue_cell(
                            target,
                            declarations,
                            variables,
                            constants,
                            routines,
                            executed_steps,
                            control,
                        )?;
                        *cell.borrow_mut() = Some(value);
                    }
                }
                Stmt::WriteFile { name, parts, span } => {
                    let handle = open_file_handle(name, variables, *span)?;
                    for part in parts {
                        let text = match part {
                            OutputPart::Text(text) => Cow::Borrowed(text.as_str()),
                            OutputPart::Expression(expression) => Cow::Owned(
                                self.eval(
                                    expression,
                                    declarations,
                                    variables,
                                    constants,
                                    routines,
                                    executed_steps,
                                    control,
                                )?
                                .to_string(),
                            ),
                            OutputPart::Newline => Cow::Borrowed("\n"),
                        };
                        self.host
                            .write_file_text(handle, text.as_ref())
                            .map_err(|message| RuntimeError {
                                span: *span,
                                message: format!("writing file failed: {message}"),
                            })?;
                    }
                }
                Stmt::CloseFile { name, span } => {
                    let handle = open_file_handle(name, variables, *span)?;
                    self.host
                        .close_file(handle)
                        .map_err(|message| RuntimeError {
                            span: *span,
                            message: format!("closing file failed: {message}"),
                        })?;
                    set_variable(variables, name, Value::File(None));
                }
            }
        }
        Ok(())
    }
}
