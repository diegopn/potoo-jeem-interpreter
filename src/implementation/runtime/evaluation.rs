use super::*;

impl<H: Host> Interpreter<H> {
    pub(super) fn eval(
        &mut self,
        expression: &Expr,
        declarations: &HashMap<String, (Type, Span)>,
        variables: &mut HashMap<String, VariableCell>,
        constants: &HashMap<String, Value>,
        routines: &HashMap<String, Routine>,
        executed_steps: &mut u64,
        control: &mut ControlFlow,
    ) -> Result<Value, RuntimeError> {
        if self.execution_depth >= MAX_EXECUTION_DEPTH {
            return Err(runtime_error(
                expression_span(expression),
                "execution nesting limit exceeded",
            ));
        }
        self.execution_depth += 1;
        let result = self.eval_inner(
            expression,
            declarations,
            variables,
            constants,
            routines,
            executed_steps,
            control,
        );
        self.execution_depth -= 1;
        result
    }

    fn eval_inner(
        &mut self,
        expression: &Expr,
        declarations: &HashMap<String, (Type, Span)>,
        variables: &mut HashMap<String, VariableCell>,
        constants: &HashMap<String, Value>,
        routines: &HashMap<String, Routine>,
        executed_steps: &mut u64,
        control: &mut ControlFlow,
    ) -> Result<Value, RuntimeError> {
        match expression {
            Expr::Integer(value, _) => Ok(Value::Integer(*value)),
            Expr::Real(value, _) => Ok(Value::Real(*value)),
            Expr::Logical(value, _) => Ok(Value::Logical(*value)),
            Expr::Text(value, _) => Ok(Value::Text(value.clone())),
            Expr::Character(value, _) => Ok(Value::Character(*value)),
            Expr::Variable(name, at) => variables
                .get(name)
                .and_then(|cell| cell.borrow().clone())
                .or_else(|| constants.get(name).cloned())
                .ok_or_else(|| {
                    if declarations.contains_key(name) {
                        runtime_error(*at, format!("variable {name} used before initialization"))
                    } else {
                        runtime_error(*at, format!("undeclared name {name}"))
                    }
                }),
            Expr::Index(name, indexes, at) => {
                let mut values = Vec::with_capacity(indexes.len());
                for index in indexes {
                    match self.eval(
                        index,
                        declarations,
                        variables,
                        constants,
                        routines,
                        executed_steps,
                        control,
                    )? {
                        Value::Integer(value) => values.push(value),
                        _ => return Err(runtime_error(*at, "array index must be an integer")),
                    }
                }
                let cell = array_element_cell(
                    name,
                    &values,
                    &self.active_arrays,
                    &self.active_records,
                    variables,
                    *at,
                )?;
                cell.borrow().clone().ok_or_else(|| {
                    runtime_error(
                        *at,
                        format!("array element {name} used before initialization"),
                    )
                })
            }
            Expr::IndexedField(name, indexes, fields, at) => {
                let mut values = Vec::with_capacity(indexes.len());
                for index in indexes {
                    match self.eval(
                        index,
                        declarations,
                        variables,
                        constants,
                        routines,
                        executed_steps,
                        control,
                    )? {
                        Value::Integer(value) => values.push(value),
                        _ => return Err(runtime_error(*at, "array index must be an integer")),
                    }
                }
                let root = array_element_cell(
                    name,
                    &values,
                    &self.active_arrays,
                    &self.active_records,
                    variables,
                    *at,
                )?;
                let cell = record_field_cell_from_cell(&root, fields, *at)?;
                cell.borrow().clone().ok_or_else(|| {
                    runtime_error(
                        *at,
                        format!("record field `{}` is uninitialized", fields.join(".")),
                    )
                })
            }
            Expr::FieldIndex(name, record_indexes, fields, indexes, at) => {
                let target = LValue::FieldIndex {
                    name: name.clone(),
                    record_indexes: record_indexes.clone(),
                    fields: fields.clone(),
                    indexes: indexes.clone(),
                    span: *at,
                };
                let cell = self.lvalue_cell(
                    &target,
                    declarations,
                    variables,
                    constants,
                    routines,
                    executed_steps,
                    control,
                )?;
                cell.borrow()
                    .clone()
                    .ok_or_else(|| runtime_error(*at, "record array element is uninitialized"))
            }
            Expr::Field(name, fields, at) => {
                if constants.contains_key(name) {
                    return Err(runtime_error(
                        *at,
                        "constant records cannot be read as fields",
                    ));
                }
                let cell = record_field_cell(name, fields, variables, *at)?;
                cell.borrow().clone().ok_or_else(|| {
                    runtime_error(
                        *at,
                        format!("record field `{}` is uninitialized", fields.join(".")),
                    )
                })
            }
            Expr::Call(name, args, at) => {
                let value = self.call_routine(
                    name,
                    args,
                    *at,
                    declarations,
                    constants,
                    routines,
                    variables,
                    executed_steps,
                    control,
                )?;
                if matches!(control, ControlFlow::Halt) {
                    return Err(runtime_error(*at, "execution halted"));
                }
                value.ok_or_else(|| {
                    runtime_error(
                        *at,
                        "algorithm without a return value used as an expression",
                    )
                })
            }
            Expr::Unary(operand, operator, at) => {
                let value = self.eval(
                    operand,
                    declarations,
                    variables,
                    constants,
                    routines,
                    executed_steps,
                    control,
                )?;
                let value = numeric_character(value, *at)?;
                match (operator, value) {
                    (Unary::Positive, value @ (Value::Integer(_) | Value::Real(_))) => Ok(value),
                    (Unary::Not, Value::Logical(value)) => Ok(Value::Logical(!value)),
                    (Unary::Negate, Value::Integer(value)) => value
                        .checked_neg()
                        .map(Value::Integer)
                        .ok_or_else(|| runtime_error(*at, "integer arithmetic overflow")),
                    (Unary::Absolute, Value::Integer(value)) => value
                        .checked_abs()
                        .map(Value::Integer)
                        .ok_or_else(|| runtime_error(*at, "integer arithmetic overflow")),
                    (Unary::Negate, Value::Real(value)) => Ok(Value::Real(-value)),
                    (Unary::Absolute, Value::Real(value)) => Ok(Value::Real(value.abs())),
                    (Unary::Not, _) => {
                        Err(runtime_error(*at, "not operator requires a logical value"))
                    }
                    _ => Err(runtime_error(*at, "numeric unary operator needs a number")),
                }
            }
            Expr::Binary(left, operator, right, at) => {
                let left = self.eval(
                    left,
                    declarations,
                    variables,
                    constants,
                    routines,
                    executed_steps,
                    control,
                )?;
                if *operator == Arithmetic::And && left == Value::Logical(false) {
                    return Ok(Value::Logical(false));
                }
                if *operator == Arithmetic::Or && left == Value::Logical(true) {
                    return Ok(Value::Logical(true));
                }
                let right_value = self.eval(
                    right,
                    declarations,
                    variables,
                    constants,
                    routines,
                    executed_steps,
                    control,
                )?;
                let left = if *operator == Arithmetic::Power
                    && !matches!(right.as_ref(), Expr::Integer(value, _) if *value >= 0)
                    && let Value::Integer(value) = left
                {
                    Value::Real(value as f64)
                } else {
                    left
                };
                eval_binary(left, *operator, right_value, *at)
            }
        }
    }

    pub(super) fn eval_condition(
        &mut self,
        condition: &Condition,
        declarations: &HashMap<String, (Type, Span)>,
        variables: &mut HashMap<String, VariableCell>,
        constants: &HashMap<String, Value>,
        routines: &HashMap<String, Routine>,
        executed_steps: &mut u64,
        control: &mut ControlFlow,
    ) -> Result<bool, RuntimeError> {
        let Condition::Expression(expression) = condition;
        match self.eval(
            expression,
            declarations,
            variables,
            constants,
            routines,
            executed_steps,
            control,
        )? {
            Value::Logical(value) => Ok(value),
            _ => Err(runtime_error(
                expression_span(expression),
                "condition must be logical",
            )),
        }
    }
    pub(super) fn tick(&self, executed_steps: u64, span: Span) -> Result<(), RuntimeError> {
        if executed_steps >= self.step_limit {
            Err(runtime_error(span, "execution step limit exceeded"))
        } else {
            Ok(())
        }
    }
}
