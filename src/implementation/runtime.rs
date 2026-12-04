#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuntimeError {
    pub span: Span,
    pub message: String,
}

impl fmt::Display for RuntimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}:{}: {}",
            self.span.line, self.span.column, self.message
        )
    }
}

fn open_file_handle(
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

fn builtin_library(name: &str) -> Option<&'static str> {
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

fn character_array_text(value: &Value, span: Span) -> Result<String, RuntimeError> {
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

fn write_character_array(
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

fn complex_components(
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

fn complex_record_type_id(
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

fn write_record_real_fields(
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

fn write_record_integer_fields(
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

fn write_record_fields<const N: usize>(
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

pub trait Host {
    fn input(&mut self) -> Result<String, String>;
    fn output(&mut self, text: &str) -> Result<(), String>;

    fn draw_circle(&mut self, _circle: Circle) -> Result<(), String> {
        Err("drawing service is unavailable".to_owned())
    }

    fn draw_command(&mut self, command: DrawingCommand) -> Result<(), String> {
        if let DrawingCommand::Circle { center, diameter } = command {
            self.draw_circle(Circle {
                center_x: center.x,
                center_y: center.y,
                diameter,
            })
        } else {
            Err("drawing service is unavailable".to_owned())
        }
    }

    fn open_file(&mut self, _path: &str, _mode: FileMode) -> Result<FileHandle, String> {
        Err("file service is unavailable".to_owned())
    }

    fn read_file_value(&mut self, _handle: FileHandle) -> Result<String, String> {
        Err("file-reading service is unavailable".to_owned())
    }

    fn write_file_text(&mut self, _handle: FileHandle, _text: &str) -> Result<(), String> {
        Err("file-writing service is unavailable".to_owned())
    }

    fn close_file(&mut self, _handle: FileHandle) -> Result<(), String> {
        Err("file service is unavailable".to_owned())
    }

    fn drawing_bounds(&mut self) -> Result<(i64, i64), String> {
        Err("drawing surface dimensions are unavailable".to_owned())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgb {
    pub red: f64,
    pub green: f64,
    pub blue: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DrawingCommand {
    Point(Point),
    Line(Vec<Point>),
    Circle {
        center: Point,
        diameter: f64,
    },
    Ellipse {
        center: Point,
        diameters: Point,
    },
    Rectangle {
        from: Point,
        to: Point,
    },
    Triangle([Point; 3]),
    SetStrokeColor(Rgb),
    SetFillColor(Rgb),
    FillCircle {
        center: Point,
        diameter: f64,
    },
    FillEllipse {
        center: Point,
        diameters: Point,
    },
    FillRectangle {
        from: Point,
        to: Point,
    },
    FillTriangle([Point; 3]),
    FillCanvas(Option<Rgb>),
    Label {
        position: Option<Point>,
        values: Vec<String>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Circle {
    pub center_x: f64,
    pub center_y: f64,
    pub diameter: f64,
}

#[derive(Clone, Debug)]
pub struct Execution {
    pub variables: HashMap<String, Value>,
    pub executed_steps: u64,
}

pub struct Interpreter<H: Host> {
    host: H,
    step_limit: u64,
    call_depth: usize,
    active_arrays: HashMap<String, ArraySpec>,
    active_records: HashMap<u16, RecordDefinition>,
    active_libraries: HashSet<String>,
}

impl<H: Host> Interpreter<H> {
    pub fn new(host: H) -> Self {
        Self {
            host,
            step_limit: 1_000_000,
            call_depth: 0,
            active_arrays: HashMap::new(),
            active_records: HashMap::new(),
            active_libraries: HashSet::new(),
        }
    }

    pub fn with_step_limit(mut self, step_limit: u64) -> Self {
        self.step_limit = step_limit.max(1);
        self
    }

    pub fn run(mut self, program: &Program) -> Result<Execution, RuntimeError> {
        let mut variables = HashMap::new();
        self.active_arrays = program.arrays.clone();
        self.active_records = program.record_types.clone();
        self.active_libraries = program.libraries.clone();
        for (name, spec) in &program.arrays {
            variables.insert(
                name.clone(),
                Rc::new(RefCell::new(Some(make_array_value(spec)))),
            );
        }
        for (name, (ty, _)) in &program.declarations {
            if let Type::Record(type_id) = ty {
                variables.insert(
                    name.clone(),
                    Rc::new(RefCell::new(Some(make_record_value(
                        *type_id,
                        &self.active_records,
                    )))),
                );
            }
        }
        let mut executed_steps = 0;
        let mut control = ControlFlow::Continue;
        self.execute_block(
            &program.statements,
            &program.declarations,
            &program.constants,
            &program.routines,
            &mut variables,
            &mut executed_steps,
            &mut control,
        )?;
        if matches!(control, ControlFlow::Return(_)) {
            return Err(runtime_error(Span::default(), "return outside a routine"));
        }
        Ok(Execution {
            variables: variables
                .into_iter()
                .filter_map(|(name, cell)| cell.borrow().clone().map(|value| (name, value)))
                .collect(),
            executed_steps,
        })
    }

    fn execute_block(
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
                            OutputPart::Text(text) => text.clone(),
                            OutputPart::Expression(expr) => self
                                .eval(
                                    expr,
                                    declarations,
                                    variables,
                                    constants,
                                    routines,
                                    executed_steps,
                                    control,
                                )?
                                .to_string(),
                            OutputPart::Newline => "\n".to_owned(),
                        };
                        self.host.output(&text).map_err(|message| RuntimeError {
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
                            OutputPart::Text(text) => text.clone(),
                            OutputPart::Expression(expression) => self
                                .eval(
                                    expression,
                                    declarations,
                                    variables,
                                    constants,
                                    routines,
                                    executed_steps,
                                    control,
                                )?
                                .to_string(),
                            OutputPart::Newline => "\n".to_owned(),
                        };
                        self.host
                            .write_file_text(handle, &text)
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

    fn lvalue_cell(
        &mut self,
        target: &LValue,
        declarations: &HashMap<String, (Type, Span)>,
        variables: &mut HashMap<String, VariableCell>,
        constants: &HashMap<String, Value>,
        routines: &HashMap<String, Routine>,
        executed_steps: &mut u64,
        control: &mut ControlFlow,
    ) -> Result<VariableCell, RuntimeError> {
        match target {
            LValue::Variable { name, span } => {
                if !declarations.contains_key(name) {
                    return Err(runtime_error(*span, format!("undeclared variable {name}")));
                }
                Ok(variables
                    .entry(name.clone())
                    .or_insert_with(|| Rc::new(RefCell::new(None)))
                    .clone())
            }
            LValue::Index {
                name,
                indexes,
                span,
            } => {
                if constants.contains_key(name) {
                    return Err(runtime_error(*span, "constant array cannot be changed"));
                }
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
                        _ => return Err(runtime_error(*span, "array index must be an integer")),
                    }
                }
                array_element_cell(
                    name,
                    &values,
                    &self.active_arrays,
                    &self.active_records,
                    variables,
                    *span,
                )
            }
            LValue::IndexedField {
                name,
                indexes,
                fields,
                span,
            } => {
                if constants.contains_key(name) {
                    return Err(runtime_error(*span, "constant array cannot be changed"));
                }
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
                        _ => return Err(runtime_error(*span, "array index must be an integer")),
                    }
                }
                let element = array_element_cell(
                    name,
                    &values,
                    &self.active_arrays,
                    &self.active_records,
                    variables,
                    *span,
                )?;
                record_field_cell_from_cell(&element, fields, *span)
            }
            LValue::Field { name, fields, span } => {
                if constants.contains_key(name) {
                    return Err(runtime_error(*span, "constant record cannot be changed"));
                }
                if !declarations.contains_key(name) {
                    return Err(runtime_error(*span, format!("undeclared record `{name}`")));
                }
                record_field_cell(name, fields, variables, *span)
            }
        }
    }

    fn call_builtin(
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

    fn check_runtime_arity(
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

    fn evaluate_arguments(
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

    fn argument_cell(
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

    fn read_file_integer(&mut self, handle: FileHandle, span: Span) -> Result<i64, RuntimeError> {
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

    fn call_routine(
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

    fn drawing_command(
        &mut self,
        geometry: &DrawGeometry,
        at: Span,
        declarations: &HashMap<String, (Type, Span)>,
        variables: &mut HashMap<String, VariableCell>,
        constants: &HashMap<String, Value>,
        routines: &HashMap<String, Routine>,
        executed_steps: &mut u64,
        control: &mut ControlFlow,
    ) -> Result<DrawingCommand, RuntimeError> {
        macro_rules! number {
            ($expression:expr) => {{
                let value = self.eval(
                    $expression,
                    declarations,
                    variables,
                    constants,
                    routines,
                    executed_steps,
                    control,
                )?;
                numeric_to_f64(&value)
                    .ok_or_else(|| runtime_error(at, "drawing values must be numeric"))?
            }};
        }
        macro_rules! point {
            ($coordinates:expr) => {{
                let (x, y) = $coordinates;
                Point {
                    x: number!(x),
                    y: number!(y),
                }
            }};
        }
        macro_rules! color {
            ($channels:expr) => {{
                let [red, green, blue] = $channels;
                checked_rgb(number!(red), number!(green), number!(blue), at)?
            }};
        }

        Ok(match geometry {
            DrawGeometry::Point(x, y) => DrawingCommand::Point(Point {
                x: number!(x),
                y: number!(y),
            }),
            DrawGeometry::Line(points) => {
                let mut values = Vec::with_capacity(points.len());
                for coordinates in points {
                    values.push(point!(coordinates));
                }
                DrawingCommand::Line(values)
            }
            DrawGeometry::Circle { center, diameter } => DrawingCommand::Circle {
                center: point!(center),
                diameter: number!(diameter),
            },
            DrawGeometry::Ellipse { center, diameters } => DrawingCommand::Ellipse {
                center: point!(center),
                diameters: point!(diameters),
            },
            DrawGeometry::Rectangle { from, to } => DrawingCommand::Rectangle {
                from: point!(from),
                to: point!(to),
            },
            DrawGeometry::Triangle(points) => {
                let mut values = points.iter();
                DrawingCommand::Triangle([
                    point!(values.next().expect("triangle has three source vertices")),
                    point!(values.next().expect("triangle has three source vertices")),
                    point!(values.next().expect("triangle has three source vertices")),
                ])
            }
            DrawGeometry::StrokeColor(channels) => DrawingCommand::SetStrokeColor(color!(channels)),
            DrawGeometry::FillColor(channels) => DrawingCommand::SetFillColor(color!(channels)),
            DrawGeometry::FillCircle { center, diameter } => DrawingCommand::FillCircle {
                center: point!(center),
                diameter: number!(diameter),
            },
            DrawGeometry::FillEllipse { center, diameters } => DrawingCommand::FillEllipse {
                center: point!(center),
                diameters: point!(diameters),
            },
            DrawGeometry::FillRectangle { from, to } => DrawingCommand::FillRectangle {
                from: point!(from),
                to: point!(to),
            },
            DrawGeometry::FillTriangle(points) => {
                let mut values = points.iter();
                DrawingCommand::FillTriangle([
                    point!(values.next().expect("triangle has three source vertices")),
                    point!(values.next().expect("triangle has three source vertices")),
                    point!(values.next().expect("triangle has three source vertices")),
                ])
            }
            DrawGeometry::FillCanvas(channels) => DrawingCommand::FillCanvas(match channels {
                Some(channels) => Some(color!(channels)),
                None => None,
            }),
            DrawGeometry::Label { position, values } => {
                let position = match position {
                    Some(coordinates) => Some(point!(coordinates)),
                    None => None,
                };
                let mut text_values = Vec::with_capacity(values.len());
                for value in values {
                    match value {
                        OutputPart::Expression(expression) => text_values.push(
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
                        OutputPart::Text(text) => text_values.push(text.clone()),
                        OutputPart::Newline => {
                            return Err(runtime_error(at, "newline is not a drawing-label value"));
                        }
                    }
                }
                DrawingCommand::Label {
                    position,
                    values: text_values,
                }
            }
        })
    }

    fn eval(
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
            Expr::Integer(value) => Ok(Value::Integer(*value)),
            Expr::Real(value) => Ok(Value::Real(*value)),
            Expr::Logical(value) => Ok(Value::Logical(*value)),
            Expr::Text(value) => Ok(Value::Text(value.clone())),
            Expr::Character(value) => Ok(Value::Character(*value)),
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
            Expr::Call(name, args, at) => self
                .call_routine(
                    name,
                    args,
                    *at,
                    declarations,
                    constants,
                    routines,
                    variables,
                    executed_steps,
                    control,
                )?
                .ok_or_else(|| {
                    runtime_error(
                        *at,
                        "algorithm without a return value used as an expression",
                    )
                }),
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
                match (operator, value) {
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
                let right = self.eval(
                    right,
                    declarations,
                    variables,
                    constants,
                    routines,
                    executed_steps,
                    control,
                )?;
                eval_binary(left, *operator, right, *at)
            }
        }
    }

    fn eval_condition(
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
    fn tick(&self, executed_steps: u64, span: Span) -> Result<(), RuntimeError> {
        if executed_steps >= self.step_limit {
            Err(runtime_error(span, "execution step limit exceeded"))
        } else {
            Ok(())
        }
    }
}

fn statement_span(statement: &Stmt) -> &Span {
    match statement {
        Stmt::Assign { span, .. }
        | Stmt::Read { span, .. }
        | Stmt::Write { span, .. }
        | Stmt::While { span, .. }
        | Stmt::RepeatUntil { span, .. }
        | Stmt::Counted { span, .. }
        | Stmt::For { span, .. }
        | Stmt::Call { span, .. }
        | Stmt::Return { span, .. }
        | Stmt::Terminate { span }
        | Stmt::If { span, .. }
        | Stmt::Draw { span, .. }
        | Stmt::OpenFile { span, .. }
        | Stmt::ReadFile { span, .. }
        | Stmt::WriteFile { span, .. }
        | Stmt::CloseFile { span, .. } => span,
    }
}

fn set_variable(variables: &mut HashMap<String, VariableCell>, name: &str, value: Value) {
    if let Some(cell) = variables.get(name) {
        *cell.borrow_mut() = Some(value);
    } else {
        variables.insert(name.to_owned(), Rc::new(RefCell::new(Some(value))));
    }
}

fn make_array_value(spec: &ArraySpec) -> Value {
    let total = spec.dimensions.iter().product::<usize>();
    Value::Array((0..total).map(|_| Rc::new(RefCell::new(None))).collect())
}

fn make_record_value(type_id: u16, definitions: &HashMap<u16, RecordDefinition>) -> Value {
    let fields = definitions
        .get(&type_id)
        .map(|definition| {
            definition
                .fields
                .iter()
                .map(|(name, field)| {
                    let initial = if let Some(spec) = &field.array_spec {
                        Some(make_array_value(spec))
                    } else if let Type::Record(nested_type) = field.ty {
                        Some(make_record_value(nested_type, definitions))
                    } else {
                        None
                    };
                    (name.clone(), Rc::new(RefCell::new(initial)))
                })
                .collect()
        })
        .unwrap_or_default();
    Value::Record { type_id, fields }
}

fn clone_value_deep(value: &Value) -> Value {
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

fn record_field_cell(
    root_name: &str,
    path: &[String],
    variables: &HashMap<String, VariableCell>,
    span: Span,
) -> Result<VariableCell, RuntimeError> {
    let root = variables
        .get(root_name)
        .cloned()
        .ok_or_else(|| runtime_error(span, format!("record `{root_name}` is uninitialized")))?;
    record_field_cell_from_cell(&root, path, span)
}

fn record_field_cell_from_cell(
    root: &VariableCell,
    path: &[String],
    span: Span,
) -> Result<VariableCell, RuntimeError> {
    let mut value = root
        .borrow()
        .clone()
        .ok_or_else(|| runtime_error(span, "record is uninitialized"))?;
    for (index, field_name) in path.iter().enumerate() {
        let Value::Record { fields, .. } = value else {
            return Err(runtime_error(
                span,
                format!("cannot select field `{field_name}` from a non-record value"),
            ));
        };
        let cell = fields
            .get(field_name)
            .cloned()
            .ok_or_else(|| runtime_error(span, format!("record has no field `{field_name}`")))?;
        if index + 1 == path.len() {
            return Ok(cell);
        }
        value = cell.borrow().clone().ok_or_else(|| {
            runtime_error(
                span,
                format!("nested record field `{field_name}` is uninitialized"),
            )
        })?;
    }
    Err(runtime_error(span, "record field path is empty"))
}

fn copy_array_value(value: Value, span: Span) -> Result<Value, RuntimeError> {
    let Value::Array(cells) = value else {
        return Err(runtime_error(span, "array value is invalid"));
    };
    Ok(Value::Array(
        cells
            .iter()
            .map(|cell| Rc::new(RefCell::new(cell.borrow().as_ref().map(clone_value_deep))))
            .collect(),
    ))
}

fn character_array_from_text(text: &str, span: Span) -> Result<(Value, ArraySpec), RuntimeError> {
    if text.chars().count() >= 1_000_000 {
        return Err(runtime_error(
            span,
            "text argument is too large for an array",
        ));
    }
    let mut cells = text
        .chars()
        .map(|character| Rc::new(RefCell::new(Some(Value::Character(character)))))
        .collect::<Vec<_>>();
    cells.push(Rc::new(RefCell::new(Some(Value::Character('\0')))));
    let size = cells.len();
    Ok((
        Value::Array(cells),
        ArraySpec {
            element_type: Type::Character,
            dimensions: vec![size],
        },
    ))
}

fn array_element_cell(
    name: &str,
    indexes: &[i64],
    arrays: &HashMap<String, ArraySpec>,
    record_types: &HashMap<u16, RecordDefinition>,
    variables: &mut HashMap<String, VariableCell>,
    span: Span,
) -> Result<VariableCell, RuntimeError> {
    let spec = arrays
        .get(name)
        .ok_or_else(|| runtime_error(span, format!("`{name}` is not a declared array")))?;
    if indexes.len() != spec.dimensions.len() {
        return Err(runtime_error(
            span,
            format!(
                "array `{name}` expects {} index values but received {}",
                spec.dimensions.len(),
                indexes.len()
            ),
        ));
    }
    let mut offset = 0usize;
    for (index, dimension) in indexes.iter().zip(&spec.dimensions) {
        if *index < 1 || usize::try_from(*index).map_or(true, |index| index > *dimension) {
            return Err(runtime_error(
                span,
                format!("array index out of bounds in `{name}`"),
            ));
        }
        offset = offset
            .checked_mul(*dimension)
            .and_then(|offset| offset.checked_add(*index as usize - 1))
            .ok_or_else(|| runtime_error(span, "array index overflow"))?;
    }
    let root = variables
        .entry(name.to_owned())
        .or_insert_with(|| Rc::new(RefCell::new(Some(make_array_value(spec)))))
        .clone();
    let array = root.borrow().clone();
    let Some(Value::Array(elements)) = array else {
        return Err(runtime_error(
            span,
            format!("`{name}` has invalid array storage"),
        ));
    };
    let cell = elements
        .get(offset)
        .cloned()
        .ok_or_else(|| runtime_error(span, format!("array index out of bounds in `{name}`")))?;
    if cell.borrow().is_none()
        && let Type::Record(type_id) = spec.element_type
    {
        *cell.borrow_mut() = Some(make_record_value(type_id, record_types));
    }
    Ok(cell)
}

fn runtime_lvalue_type(
    target: &LValue,
    declarations: &HashMap<String, (Type, Span)>,
    record_types: &HashMap<u16, RecordDefinition>,
) -> Result<Type, RuntimeError> {
    match target {
        LValue::Variable { name, span } => declarations
            .get(name)
            .map(|(ty, _)| *ty)
            .ok_or_else(|| runtime_error(*span, format!("undeclared variable {name}"))),
        LValue::Index { name, span, .. } => declarations
            .get(name)
            .and_then(|(ty, _)| array_element_type(*ty))
            .ok_or_else(|| runtime_error(*span, format!("`{name}` is not an array"))),
        LValue::IndexedField {
            name, fields, span, ..
        } => {
            let Some((Type::RecordArray(type_id), _)) = declarations.get(name) else {
                return Err(runtime_error(
                    *span,
                    format!("`{name}` is not an array of records"),
                ));
            };
            let mut ty = Type::Record(*type_id);
            for (index, field_name) in fields.iter().enumerate() {
                let Type::Record(type_id) = ty else {
                    return Err(runtime_error(
                        *span,
                        format!("`{field_name}` is selected from a non-record value"),
                    ));
                };
                let definition = record_types.get(&type_id).ok_or_else(|| {
                    runtime_error(*span, format!("record type {type_id} is unavailable"))
                })?;
                let field = definition.fields.get(field_name).ok_or_else(|| {
                    runtime_error(
                        *span,
                        format!("record `{}` has no field `{field_name}`", definition.name),
                    )
                })?;
                ty = field.ty;
                if index + 1 < fields.len() && field.array_spec.is_some() {
                    return Err(runtime_error(
                        *span,
                        "an array record field must be indexed before selecting a nested field",
                    ));
                }
            }
            Ok(ty)
        }
        LValue::Field { name, fields, span } => {
            let Some((root_type, _)) = declarations.get(name) else {
                return Err(runtime_error(*span, format!("undeclared record `{name}`")));
            };
            let mut ty = *root_type;
            for (index, field_name) in fields.iter().enumerate() {
                let Type::Record(type_id) = ty else {
                    return Err(runtime_error(
                        *span,
                        format!("`{field_name}` is selected from a non-record value"),
                    ));
                };
                let definition = record_types.get(&type_id).ok_or_else(|| {
                    runtime_error(*span, format!("record type {type_id} is unavailable"))
                })?;
                let field = definition.fields.get(field_name).ok_or_else(|| {
                    runtime_error(
                        *span,
                        format!("record `{}` has no field `{field_name}`", definition.name),
                    )
                })?;
                ty = field.ty;
                if index + 1 < fields.len() && field.array_spec.is_some() {
                    return Err(runtime_error(
                        *span,
                        "an array record field must be indexed before selecting a nested field",
                    ));
                }
            }
            Ok(ty)
        }
    }
}

fn read_character_array(
    cells: &[VariableCell],
    spec: &ArraySpec,
    input: &str,
) -> Result<(), String> {
    if spec.element_type != Type::Character || spec.dimensions.len() != 1 {
        return Err("text input requires a one-dimensional character array".to_owned());
    }
    let text = input.trim_end_matches(['\r', '\n']);
    if text.chars().count() >= cells.len() {
        return Err(
            "input text does not fit in the character array with its terminator".to_owned(),
        );
    }
    for cell in cells {
        *cell.borrow_mut() = Some(Value::Character('\0'));
    }
    for (cell, character) in cells.iter().zip(text.chars()) {
        *cell.borrow_mut() = Some(Value::Character(character));
    }
    Ok(())
}

#[cfg(test)]
mod memory_optimization_tests {
    use super::{
        Rc, RefCell, Span, Value, character_array_from_text, character_array_text,
        read_character_array, write_character_array,
    };

    #[test]
    fn character_array_text_conversion_preserves_unicode_and_terminators() {
        let span = Span::default();
        let (value, spec) = character_array_from_text("aç🙂", span).unwrap();
        assert_eq!(character_array_text(&value, span).unwrap(), "aç🙂");
        assert_eq!(spec.dimensions, vec![4]);

        let target = Rc::new(RefCell::new(Some(value)));
        write_character_array(&target, "é🙂", span).unwrap();
        assert_eq!(
            character_array_text(target.borrow().as_ref().unwrap(), span).unwrap(),
            "é🙂"
        );

        let mut target_value = target.borrow_mut();
        let Some(Value::Array(cells)) = target_value.as_mut() else {
            panic!("text conversion should create a character array");
        };
        read_character_array(cells, &spec, "xç\n").unwrap();
        assert_eq!(
            character_array_text(target_value.as_ref().unwrap(), span).unwrap(),
            "xç"
        );
    }
}

fn coerce_assignment(value: Value, expected: Type) -> Option<Value> {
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

fn coerce_parameter(value: Value, expected: Type) -> Option<Value> {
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

fn parse_input_value(ty: Type, input: &str) -> Result<Value, String> {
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

fn numeric_to_f64(value: &Value) -> Option<f64> {
    match value {
        Value::Integer(value) => Some(*value as f64),
        Value::Real(value) => Some(*value),
        _ => None,
    }
}

fn checked_rgb(red: f64, green: f64, blue: f64, span: Span) -> Result<Rgb, RuntimeError> {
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

fn evaluate_builtin(name: &str, arguments: &[Value], span: Span) -> Result<Value, RuntimeError> {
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

fn eval_constant_expression(
    expression: &Expr,
    constants: &HashMap<String, Value>,
) -> Result<Value, String> {
    match expression {
        Expr::Integer(value) => Ok(Value::Integer(*value)),
        Expr::Real(value) => Ok(Value::Real(*value)),
        Expr::Logical(value) => Ok(Value::Logical(*value)),
        Expr::Text(value) => Ok(Value::Text(value.clone())),
        Expr::Character(value) => Ok(Value::Character(*value)),
        Expr::Variable(name, _) => constants
            .get(name)
            .cloned()
            .ok_or_else(|| format!("constant expression cannot use variable `{name}`")),
        Expr::Index(_, _, _) => Err("constant expression cannot index an array".to_owned()),
        Expr::IndexedField(_, _, _, _) => {
            Err("constant expression cannot access an array-record field".to_owned())
        }
        Expr::Field(_, _, _) => Err("constant expression cannot access a record field".to_owned()),
        Expr::Call(name, arguments, span) => {
            if !is_builtin_name(name) {
                return Err("constant expression cannot call a user routine".to_owned());
            }
            let values = arguments
                .iter()
                .map(|argument| eval_constant_expression(argument, constants))
                .collect::<Result<Vec<_>, _>>()?;
            evaluate_builtin(name, &values, *span).map_err(|error| error.message)
        }
        Expr::Unary(operand, operator, span) => {
            let value = eval_constant_expression(operand, constants)?;
            match (operator, value) {
                (Unary::Not, Value::Logical(value)) => Ok(Value::Logical(!value)),
                (Unary::Negate, Value::Integer(value)) => {
                    value.checked_neg().map(Value::Integer).ok_or_else(|| {
                        format!("{}:{}: integer arithmetic overflow", span.line, span.column)
                    })
                }
                (Unary::Absolute, Value::Integer(value)) => {
                    value.checked_abs().map(Value::Integer).ok_or_else(|| {
                        format!("{}:{}: integer arithmetic overflow", span.line, span.column)
                    })
                }
                (Unary::Negate, Value::Real(value)) => Ok(Value::Real(-value)),
                (Unary::Absolute, Value::Real(value)) => Ok(Value::Real(value.abs())),
                (Unary::Not, _) => Err("`نفي` needs a logical constant".to_owned()),
                _ => Err("numeric unary operator needs a numeric constant".to_owned()),
            }
        }
        Expr::Binary(left, operator, right, span) => {
            let left = eval_constant_expression(left, constants)?;
            let right = eval_constant_expression(right, constants)?;
            eval_binary(left, *operator, right, *span).map_err(|error| error.message)
        }
    }
}

fn eval_binary(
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

fn runtime_error(span: Span, message: impl Into<String>) -> RuntimeError {
    RuntimeError {
        span,
        message: message.into(),
    }
}
