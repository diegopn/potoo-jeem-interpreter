use super::analysis::{array_element_type, expression_span};
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuntimeError {
    pub span: Span,
    /// Included file name, or None for the main source.
    pub source: Option<String>,
    pub message: String,
}

impl fmt::Display for RuntimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(source) = &self.source {
            write!(f, "{source}:")?;
        }
        write!(
            f,
            "{}:{}: {}",
            self.span.line, self.span.column, self.message
        )
    }
}

mod builtins;
mod calls;
mod drawing;
mod evaluation;
mod statements;
mod storage;
mod values;

use builtins::*;
use storage::*;
use values::*;

pub trait Host {
    fn input(&mut self) -> Result<String, String>;
    fn output(&mut self, text: &str) -> Result<(), String>;

    fn draw_circle(&mut self, _circle: Circle) -> Result<(), String> {
        Err("drawing service is unavailable".to_owned())
    }

    /// Draw in Cartesian coordinates, with the origin at the lower left and Y increasing upward.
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

    /// Return a handle unique among this host's live files. The host owns the resource.
    /// The interpreter closes it explicitly or when execution returns, including on errors.
    /// Hosts must also release their resources if execution unwinds.
    fn open_file(&mut self, _path: &str, _mode: FileMode) -> Result<FileHandle, String> {
        Err("file service is unavailable".to_owned())
    }

    fn read_file_value(&mut self, _handle: FileHandle) -> Result<String, String> {
        Err("file-reading service is unavailable".to_owned())
    }

    fn write_file_text(&mut self, _handle: FileHandle, _text: &str) -> Result<(), String> {
        Err("file-writing service is unavailable".to_owned())
    }

    /// Release the handle even on error. The interpreter will not retry a failed close.
    fn close_file(&mut self, _handle: FileHandle) -> Result<(), String> {
        Err("file service is unavailable".to_owned())
    }

    /// Return the greatest X and Y coordinates on the drawing surface.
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
    /// Without a position, continue after the previous label, initially at the upper right.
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

const MAX_EXECUTION_DEPTH: usize = 32;

pub struct Interpreter<H: Host> {
    host: H,
    step_limit: u64,
    execution_depth: usize,
    global_variables: HashMap<String, VariableCell>,
    open_files: Vec<(FileHandle, VariableCell, Span)>,
    active_arrays: HashMap<String, ArraySpec>,
    active_records: HashMap<u16, RecordDefinition>,
    active_libraries: HashSet<String>,
    library_spans: HashMap<String, Span>,
}

impl<H: Host> Interpreter<H> {
    pub fn new(host: H) -> Self {
        Self {
            host,
            step_limit: 1_000_000,
            execution_depth: 0,
            global_variables: HashMap::new(),
            open_files: Vec::new(),
            active_arrays: HashMap::new(),
            active_records: HashMap::new(),
            active_libraries: HashSet::new(),
            library_spans: HashMap::new(),
        }
    }

    pub fn with_step_limit(mut self, step_limit: u64) -> Self {
        self.step_limit = step_limit.max(1);
        self
    }

    /// Executes a borrowed program while retaining its metadata for the caller.
    pub fn run(self, program: &Program) -> Result<Execution, RuntimeError> {
        self.run_with_metadata(
            program,
            program.arrays.clone(),
            program.record_types.clone(),
            program.libraries.clone(),
        )
    }

    /// Executes a program once, moving its runtime metadata into the interpreter.
    pub fn run_owned(self, mut program: Program) -> Result<Execution, RuntimeError> {
        let arrays = std::mem::take(&mut program.arrays);
        let records = std::mem::take(&mut program.record_types);
        let libraries = std::mem::take(&mut program.libraries);
        self.run_with_metadata(&program, arrays, records, libraries)
    }

    fn close_tracked_file(&mut self, handle: FileHandle) -> Result<(), String> {
        let index = self
            .open_files
            .iter()
            .rposition(|(open, _, _)| *open == handle)
            .ok_or_else(|| "file handle is not owned by this execution".to_owned())?;
        let (_, cell, _) = self.open_files.remove(index);
        *cell.borrow_mut() = Some(Value::File(None));
        self.host.close_file(handle)
    }

    fn run_with_metadata(
        mut self,
        program: &Program,
        arrays: HashMap<String, ArraySpec>,
        records: HashMap<u16, RecordDefinition>,
        libraries: HashSet<String>,
    ) -> Result<Execution, RuntimeError> {
        let mut variables = HashMap::new();
        self.active_arrays = arrays;
        self.active_records = records;
        self.active_libraries = libraries;
        self.library_spans = program.library_spans.clone();
        for (name, spec) in &self.active_arrays {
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
            } else {
                variables
                    .entry(name.clone())
                    .or_insert_with(|| Rc::new(RefCell::new(None)));
            }
        }
        self.global_variables = variables.clone();
        let mut executed_steps = 0;
        let mut control = ControlFlow::Continue;
        let context = statements::ExecutionContext {
            declarations: &program.declarations,
            constants: &program.constants,
            routines: &program.routines,
            variables: &mut variables,
            executed_steps: &mut executed_steps,
            control: &mut control,
        };
        let mut result = self.execute_block(&program.statements, context);
        while let Some((handle, cell, span)) = self.open_files.pop() {
            *cell.borrow_mut() = Some(Value::File(None));
            if let Err(message) = self.host.close_file(handle) {
                let message = format!("closing file failed: {message}");
                match &mut result {
                    Ok(()) => result = Err(runtime_error(span, message)),
                    Err(error) => {
                        error.message.push('\n');
                        error.message.push_str(&message);
                    }
                }
            }
        }
        result.map_err(|mut error| {
            (error.span, error.source) = program.locate(error.span);
            error
        })?;
        if matches!(control, ControlFlow::Return(_)) {
            return Err(runtime_error(Span::default(), "return outside a routine"));
        }
        Ok(Execution {
            variables: variables
                .into_iter()
                .filter_map(|(name, cell)| cell.borrow_mut().take().map(|value| (name, value)))
                .collect(),
            executed_steps,
        })
    }
}

fn runtime_error(span: Span, message: impl Into<String>) -> RuntimeError {
    RuntimeError {
        span,
        source: None,
        message: message.into(),
    }
}

pub(super) fn eval_constant_expression(
    expression: &Expr,
    constants: &HashMap<String, Value>,
) -> Result<Value, String> {
    match expression {
        Expr::Integer(value, _) => Ok(Value::Integer(*value)),
        Expr::Real(value, _) => Ok(Value::Real(*value)),
        Expr::Logical(value, _) => Ok(Value::Logical(*value)),
        Expr::Text(value, _) => Ok(Value::Text(value.clone())),
        Expr::Character(value, _) => Ok(Value::Character(*value)),
        Expr::Variable(name, _) => constants
            .get(name)
            .cloned()
            .ok_or_else(|| format!("constant expression cannot use variable `{name}`")),
        Expr::Index(_, _, _) => Err("constant expression cannot index an array".to_owned()),
        Expr::IndexedField(_, _, _, _) => {
            Err("constant expression cannot access an array-record field".to_owned())
        }
        Expr::Field(_, _, _) | Expr::FieldIndex(_, _, _, _, _) => {
            Err("constant expression cannot access a record field".to_owned())
        }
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
            let value = numeric_character(value, *span).map_err(|error| error.message)?;
            match (operator, value) {
                (Unary::Positive, value @ (Value::Integer(_) | Value::Real(_))) => Ok(value),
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
