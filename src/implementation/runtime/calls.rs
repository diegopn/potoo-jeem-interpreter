use super::statements::ExecutionContext;
use super::*;

impl<H: Host> Interpreter<H> {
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
            Expr::FieldIndex(name, record_indexes, fields, indexes, _) => LValue::FieldIndex {
                name: name.clone(),
                record_indexes: record_indexes.clone(),
                fields: fields.clone(),
                indexes: indexes.clone(),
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
        let Some(routine) = routines.get(name) else {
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
                    Expr::FieldIndex(name, record_indexes, fields, indexes, at)
                        if runtime_lvalue_type(
                            &LValue::FieldIndex {
                                name: name.clone(),
                                record_indexes: record_indexes.clone(),
                                fields: fields.clone(),
                                indexes: indexes.clone(),
                                span: *at,
                            },
                            caller_declarations,
                            &self.active_records,
                        )
                        .is_ok_and(|ty| ty == parameter.ty) =>
                    {
                        self.lvalue_cell(
                            &LValue::FieldIndex {
                                name: name.clone(),
                                record_indexes: record_indexes.clone(),
                                fields: fields.clone(),
                                indexes: indexes.clone(),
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
                        let value = coerce_parameter(value, parameter.ty).ok_or_else(|| {
                            runtime_error(
                                call_span,
                                "argument type mismatch or value outside the declared range",
                            )
                        })?;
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
                let value = coerce_parameter(value, parameter.ty).ok_or_else(|| {
                    runtime_error(
                        call_span,
                        "argument type mismatch or value outside the declared range",
                    )
                })?;
                bindings.push(Binding::Value(value));
            }
        }
        let mut frame: HashMap<String, VariableCell> = self
            .global_variables
            .iter()
            .filter(|(name, _)| {
                routine.visible_globals.contains_key(*name)
                    && !routine.declarations.contains_key(*name)
            })
            .map(|(name, cell)| (name.clone(), cell.clone()))
            .collect();
        let previous_arrays =
            std::mem::replace(&mut self.active_arrays, routine.visible_arrays.clone());
        self.active_arrays
            .retain(|name, _| !routine.declarations.contains_key(name));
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
        let mut constants = routine.visible_constants.clone();
        constants.extend(routine.constants.clone());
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
        let mut flow = ControlFlow::Continue;
        let context = ExecutionContext {
            declarations: &declarations,
            constants: &constants,
            routines,
            variables: &mut frame,
            executed_steps: &mut *executed_steps,
            control: &mut flow,
        };
        let result = self.execute_block(&routine.statements, context);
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
                (Some(ty), Some(value)) => {
                    coerce_assignment(value, ty).map(Some).ok_or_else(|| {
                        runtime_error(
                            routine.span,
                            "function return type mismatch or value outside the declared range",
                        )
                    })
                }
            },
            ControlFlow::Continue if routine.return_type.is_some() => Err(runtime_error(
                routine.span,
                "function ended without a return value",
            )),
            ControlFlow::Continue => Ok(None),
        }
    }
}
