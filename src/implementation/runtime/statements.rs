use super::*;
use std::borrow::Cow;

pub(super) struct ExecutionContext<'a> {
    pub(super) declarations: &'a HashMap<String, (Type, Span)>,
    pub(super) constants: &'a HashMap<String, Value>,
    pub(super) routines: &'a HashMap<String, Routine>,
    pub(super) variables: &'a mut HashMap<String, VariableCell>,
    pub(super) executed_steps: &'a mut u64,
    pub(super) control: &'a mut ControlFlow,
}

impl ExecutionContext<'_> {
    fn reborrow(&mut self) -> ExecutionContext<'_> {
        ExecutionContext {
            declarations: self.declarations,
            constants: self.constants,
            routines: self.routines,
            variables: &mut *self.variables,
            executed_steps: &mut *self.executed_steps,
            control: &mut *self.control,
        }
    }
}

impl<H: Host> Interpreter<H> {
    pub(super) fn execute_block(
        &mut self,
        statements: &[Stmt],
        mut context: ExecutionContext<'_>,
    ) -> Result<(), RuntimeError> {
        if self.execution_depth >= MAX_EXECUTION_DEPTH {
            return match statements.first() {
                Some(statement) => Err(runtime_error(
                    *statement_span(statement),
                    "execution nesting limit exceeded",
                )),
                None => Ok(()),
            };
        }
        self.execution_depth += 1;
        let result = self.execute_block_inner(statements, context.reborrow());
        self.execution_depth -= 1;
        if matches!(context.control, ControlFlow::Halt) {
            Ok(())
        } else {
            result
        }
    }

    fn execute_block_inner(
        &mut self,
        statements: &[Stmt],
        mut context: ExecutionContext<'_>,
    ) -> Result<(), RuntimeError> {
        for statement in statements {
            if !matches!(context.control, ControlFlow::Continue) {
                break;
            }
            let at = *statement_span(statement);
            self.tick(*context.executed_steps, at)?;
            *context.executed_steps += 1;
            match statement {
                Stmt::Assign { target, value, .. } => {
                    self.execute_assignment(target, value, at, context.reborrow())?
                }
                Stmt::Read { targets, span } => {
                    self.execute_read(targets, *span, context.reborrow())?;
                }
                Stmt::Write { parts, span } => {
                    self.execute_write(parts, *span, context.reborrow())?;
                }
                Stmt::While {
                    condition,
                    body,
                    span,
                } => self.execute_while(condition, body, *span, context.reborrow())?,
                Stmt::RepeatUntil {
                    condition,
                    body,
                    span,
                } => self.execute_repeat_until(condition, body, *span, context.reborrow())?,
                Stmt::Counted { count, body, span } => {
                    self.execute_counted_loop(count, body, *span, context.reborrow())?;
                }
                Stmt::For {
                    name,
                    start,
                    end,
                    step,
                    body,
                    span,
                } => self.execute_for_loop(
                    name,
                    start,
                    end,
                    step.as_ref(),
                    body,
                    *span,
                    context.reborrow(),
                )?,
                Stmt::Call {
                    name,
                    arguments,
                    span,
                } => {
                    let _ = self.call_routine(
                        name,
                        arguments,
                        *span,
                        context.declarations,
                        context.constants,
                        context.routines,
                        context.variables,
                        context.executed_steps,
                        context.control,
                    )?;
                }
                Stmt::Return { value, .. } => {
                    let value = value
                        .as_ref()
                        .map(|expr| {
                            self.eval(
                                expr,
                                context.declarations,
                                context.variables,
                                context.constants,
                                context.routines,
                                context.executed_steps,
                                context.control,
                            )
                        })
                        .transpose()?;
                    if matches!(context.control, ControlFlow::Continue) {
                        *context.control = ControlFlow::Return(value);
                    }
                }
                Stmt::Terminate { .. } => *context.control = ControlFlow::Halt,
                Stmt::If {
                    condition,
                    then_body,
                    else_body,
                    ..
                } => {
                    let body = if self.eval_condition(
                        condition,
                        context.declarations,
                        context.variables,
                        context.constants,
                        context.routines,
                        context.executed_steps,
                        context.control,
                    )? {
                        then_body
                    } else {
                        else_body
                    };
                    self.execute_block(body, context.reborrow())?;
                }
                Stmt::Draw { geometry, span } => {
                    let command = self.drawing_command(
                        geometry,
                        *span,
                        context.declarations,
                        context.variables,
                        context.constants,
                        context.routines,
                        context.executed_steps,
                        context.control,
                    )?;
                    self.host
                        .draw_command(command)
                        .map_err(|message| RuntimeError {
                            source: None,
                            span: *span,
                            message: format!("drawing failed: {message}"),
                        })?;
                }
                Stmt::OpenFile {
                    name,
                    path,
                    mode,
                    span,
                } => self.execute_open_file(name, path, *mode, *span, context.reborrow())?,
                Stmt::ReadFile {
                    name,
                    targets,
                    span,
                } => self.execute_read_file(name, targets, *span, context.reborrow())?,
                Stmt::WriteFile { name, parts, span } => {
                    self.execute_write_file(name, parts, *span, context.reborrow())?;
                }
                Stmt::CloseFile { name, span } => {
                    self.execute_close_file(name, *span, context.reborrow())?;
                }
            }
        }
        Ok(())
    }

    fn execute_assignment(
        &mut self,
        target: &LValue,
        expression: &Expr,
        span: Span,
        context: ExecutionContext<'_>,
    ) -> Result<(), RuntimeError> {
        if matches!(target, LValue::Variable { name, .. } if context.constants.contains_key(name)) {
            return Err(runtime_error(span, "cannot assign to a constant"));
        }
        let value = self.eval(
            expression,
            context.declarations,
            context.variables,
            context.constants,
            context.routines,
            context.executed_steps,
            context.control,
        )?;
        let ty = runtime_lvalue_type(target, context.declarations, &self.active_records)?;
        if ty == Type::File {
            return Err(runtime_error(span, "file assignment is not supported"));
        }
        if array_element_type(ty).is_some() {
            return Err(runtime_error(span, "whole-array assignment is not defined"));
        }
        let value = coerce_assignment(value, ty).ok_or_else(|| {
            runtime_error(
                span,
                "assigned value has an incompatible type or is outside the declared range",
            )
        })?;
        let cell = self.lvalue_cell(
            target,
            context.declarations,
            context.variables,
            context.constants,
            context.routines,
            context.executed_steps,
            context.control,
        )?;
        *cell.borrow_mut() = Some(value);
        Ok(())
    }

    fn read_target(
        &mut self,
        target: &LValue,
        span: Span,
        handle: Option<FileHandle>,
        context: ExecutionContext<'_>,
    ) -> Result<(), RuntimeError> {
        let ty = runtime_lvalue_type(target, context.declarations, &self.active_records)?;
        let spec = if ty == Type::CharacterArray {
            let (name, fields) = match target {
                LValue::Variable { name, .. } => (name.as_str(), &[][..]),
                LValue::Field { name, fields, .. } | LValue::IndexedField { name, fields, .. } => {
                    (name.as_str(), fields.as_slice())
                }
                LValue::Index { .. } | LValue::FieldIndex { .. } => {
                    return Err(runtime_error(span, "invalid text target"));
                }
            };
            let spec = array_spec_for_path(
                name,
                fields,
                context.declarations,
                &self.active_arrays,
                &self.active_records,
            )
            .ok_or_else(|| runtime_error(span, "character array shape is unavailable"))?;
            if spec.element_type != Type::Character || spec.dimensions.len() != 1 {
                return Err(runtime_error(
                    span,
                    "text input requires a one-dimensional character array",
                ));
            }
            Some(spec.clone())
        } else {
            if !matches!(
                ty,
                Type::Integer | Type::SmallInteger | Type::Real | Type::Character
            ) {
                return Err(runtime_error(
                    span,
                    "input requires a numeric or character target",
                ));
            }
            None
        };
        let cell = self.lvalue_cell(
            target,
            context.declarations,
            context.variables,
            context.constants,
            context.routines,
            context.executed_steps,
            context.control,
        )?;
        let input = match handle {
            Some(handle) => self.host.read_file_value(handle),
            None => self.host.input(),
        }
        .map_err(|message| runtime_error(span, format!("input failed: {message}")))?;
        if let Some(spec) = spec {
            let mut value = cell.borrow_mut();
            let Some(Value::Array(cells)) = value.as_mut() else {
                return Err(runtime_error(span, "array storage is invalid"));
            };
            read_character_array(cells, &spec, &input)
                .map_err(|message| runtime_error(span, message))?;
        } else {
            let value =
                parse_input_value(ty, &input).map_err(|message| runtime_error(span, message))?;
            *cell.borrow_mut() = Some(value);
        }
        Ok(())
    }

    fn execute_read(
        &mut self,
        targets: &[LValue],
        span: Span,
        mut context: ExecutionContext<'_>,
    ) -> Result<(), RuntimeError> {
        for target in targets {
            self.read_target(target, span, None, context.reborrow())?;
        }
        Ok(())
    }

    fn execute_write(
        &mut self,
        parts: &[OutputPart],
        span: Span,
        context: ExecutionContext<'_>,
    ) -> Result<(), RuntimeError> {
        for part in parts {
            let text = match part {
                OutputPart::Text(text) => Cow::Borrowed(text.as_str()),
                OutputPart::Expression(expression) => Cow::Owned(
                    self.eval(
                        expression,
                        context.declarations,
                        context.variables,
                        context.constants,
                        context.routines,
                        context.executed_steps,
                        context.control,
                    )?
                    .to_string(),
                ),
                OutputPart::Newline => Cow::Borrowed("\n"),
            };
            self.host
                .output(text.as_ref())
                .map_err(|message| RuntimeError {
                    source: None,
                    span,
                    message: format!("output failed: {message}"),
                })?;
        }
        Ok(())
    }

    fn execute_while(
        &mut self,
        condition: &Condition,
        body: &[Stmt],
        span: Span,
        mut context: ExecutionContext<'_>,
    ) -> Result<(), RuntimeError> {
        loop {
            if !matches!(context.control, ControlFlow::Continue) {
                break;
            }
            self.tick(*context.executed_steps, span)?;
            *context.executed_steps += 1;
            if !self.eval_condition(
                condition,
                context.declarations,
                context.variables,
                context.constants,
                context.routines,
                context.executed_steps,
                context.control,
            )? {
                break;
            }
            self.execute_block(body, context.reborrow())?;
        }
        Ok(())
    }

    fn execute_repeat_until(
        &mut self,
        condition: &Condition,
        body: &[Stmt],
        span: Span,
        mut context: ExecutionContext<'_>,
    ) -> Result<(), RuntimeError> {
        loop {
            if !matches!(context.control, ControlFlow::Continue) {
                break;
            }
            self.tick(*context.executed_steps, span)?;
            *context.executed_steps += 1;
            self.execute_block(body, context.reborrow())?;
            if !matches!(context.control, ControlFlow::Continue)
                || self.eval_condition(
                    condition,
                    context.declarations,
                    context.variables,
                    context.constants,
                    context.routines,
                    context.executed_steps,
                    context.control,
                )?
            {
                break;
            }
        }
        Ok(())
    }

    fn execute_counted_loop(
        &mut self,
        count: &Expr,
        body: &[Stmt],
        span: Span,
        mut context: ExecutionContext<'_>,
    ) -> Result<(), RuntimeError> {
        let count = self.eval(
            count,
            context.declarations,
            context.variables,
            context.constants,
            context.routines,
            context.executed_steps,
            context.control,
        )?;
        let Value::Integer(count) = count else {
            return Err(runtime_error(span, "counted loop requires an integer"));
        };
        for _ in 0..count.max(0) {
            if !matches!(context.control, ControlFlow::Continue) {
                break;
            }
            self.tick(*context.executed_steps, span)?;
            *context.executed_steps += 1;
            self.execute_block(body, context.reborrow())?;
        }
        Ok(())
    }

    fn execute_for_loop(
        &mut self,
        name: &str,
        start: &Expr,
        end: &Expr,
        step: Option<&Expr>,
        body: &[Stmt],
        span: Span,
        mut context: ExecutionContext<'_>,
    ) -> Result<(), RuntimeError> {
        let start = self.eval(
            start,
            context.declarations,
            context.variables,
            context.constants,
            context.routines,
            context.executed_steps,
            context.control,
        )?;
        let end = self.eval(
            end,
            context.declarations,
            context.variables,
            context.constants,
            context.routines,
            context.executed_steps,
            context.control,
        )?;
        let step = match step {
            Some(expression) => self.eval(
                expression,
                context.declarations,
                context.variables,
                context.constants,
                context.routines,
                context.executed_steps,
                context.control,
            )?,
            None => Value::Integer(1),
        };
        let (Value::Integer(mut current), Value::Integer(end), Value::Integer(step)) =
            (start, end, step)
        else {
            return Err(runtime_error(span, "range values must be integers"));
        };
        if step == 0 {
            return Err(runtime_error(span, "range step cannot be zero"));
        }
        loop {
            if !matches!(context.control, ControlFlow::Continue)
                || if step > 0 {
                    current > end
                } else {
                    current < end
                }
            {
                break;
            }
            self.tick(*context.executed_steps, span)?;
            *context.executed_steps += 1;
            let ty = context
                .declarations
                .get(name)
                .map(|(ty, _)| *ty)
                .ok_or_else(|| runtime_error(span, format!("undeclared loop variable {name}")))?;
            let value = coerce_assignment(Value::Integer(current), ty).ok_or_else(|| {
                runtime_error(
                    span,
                    "loop value is incompatible with or outside the declared range",
                )
            })?;
            set_variable(context.variables, name, value);
            self.execute_block(body, context.reborrow())?;
            if current == end {
                break;
            }
            let Some(next) = current.checked_add(step) else {
                break;
            };
            current = next;
        }
        Ok(())
    }

    fn execute_open_file(
        &mut self,
        name: &str,
        path_expression: &Expr,
        mode: FileMode,
        span: Span,
        context: ExecutionContext<'_>,
    ) -> Result<(), RuntimeError> {
        if context.declarations.get(name).map(|(ty, _)| *ty) != Some(Type::File) {
            return Err(runtime_error(
                span,
                format!("`{name}` is not a file variable"),
            ));
        }
        let path = match self.eval(
            path_expression,
            context.declarations,
            context.variables,
            context.constants,
            context.routines,
            context.executed_steps,
            context.control,
        )? {
            Value::Text(path) => path,
            _ => return Err(runtime_error(span, "file path must be text")),
        };
        let cell = context
            .variables
            .entry(name.to_owned())
            .or_insert_with(|| Rc::new(RefCell::new(None)))
            .clone();
        if matches!(*cell.borrow(), Some(Value::File(Some(_)))) {
            return Err(runtime_error(
                span,
                format!("file `{name}` is already open"),
            ));
        }
        let handle = self
            .host
            .open_file(&path, mode)
            .map_err(|message| RuntimeError {
                source: None,
                span,
                message: format!("opening file failed: {message}"),
            })?;
        *cell.borrow_mut() = Some(Value::File(Some(handle)));
        self.open_files.push((handle, cell, span));
        Ok(())
    }

    fn execute_read_file(
        &mut self,
        name: &str,
        targets: &[LValue],
        span: Span,
        mut context: ExecutionContext<'_>,
    ) -> Result<(), RuntimeError> {
        let handle = open_file_handle(name, context.variables, span)?;
        for target in targets {
            self.read_target(target, span, Some(handle), context.reborrow())?;
        }
        Ok(())
    }

    fn execute_write_file(
        &mut self,
        name: &str,
        parts: &[OutputPart],
        span: Span,
        context: ExecutionContext<'_>,
    ) -> Result<(), RuntimeError> {
        let handle = open_file_handle(name, context.variables, span)?;
        for part in parts {
            let text = match part {
                OutputPart::Text(text) => Cow::Borrowed(text.as_str()),
                OutputPart::Expression(expression) => Cow::Owned(
                    self.eval(
                        expression,
                        context.declarations,
                        context.variables,
                        context.constants,
                        context.routines,
                        context.executed_steps,
                        context.control,
                    )?
                    .to_string(),
                ),
                OutputPart::Newline => Cow::Borrowed("\n"),
            };
            self.host
                .write_file_text(handle, text.as_ref())
                .map_err(|message| RuntimeError {
                    source: None,
                    span,
                    message: format!("writing file failed: {message}"),
                })?;
        }
        Ok(())
    }

    fn execute_close_file(
        &mut self,
        name: &str,
        span: Span,
        context: ExecutionContext<'_>,
    ) -> Result<(), RuntimeError> {
        let handle = open_file_handle(name, context.variables, span)?;
        self.close_tracked_file(handle)
            .map_err(|message| RuntimeError {
                source: None,
                span,
                message: format!("closing file failed: {message}"),
            })
    }
}
