use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::rc::Rc;

mod analysis;
mod common;
mod runtime;
mod syntax;

use common::*;

pub use analysis::check;
pub use runtime::{Circle, DrawingCommand, Execution, Host, Interpreter, Point, Rgb, RuntimeError};
pub use syntax::{parse, parse_with_library_loader};

type VariableCell = Rc<RefCell<Option<Value>>>;
pub type FileHandle = u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileMode {
    Read,
    Write,
}

/// One-based line and Unicode scalar column in the original source.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub line: usize,
    pub column: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub span: Span,
    /// Included file name, or None for the main source.
    pub source: Option<String>,
    pub message: String,
}

impl fmt::Display for Diagnostic {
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Type {
    Integer,
    SmallInteger,
    Real,
    Logical,
    Character,
    Text,
    Pointer,
    File,
    Array,
    IntegerArray,
    SmallIntegerArray,
    RealArray,
    LogicalArray,
    CharacterArray,
    Record(u16),
    RecordArray(u16),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Integer(i64),
    Real(f64),
    Logical(bool),
    Character(char),
    Text(String),
    Array(Vec<VariableCell>),
    Record {
        type_id: u16,
        fields: HashMap<String, VariableCell>,
    },
    File(Option<FileHandle>),
    /// Opaque pointer values are represented for host integration. The paper
    /// does not define allocation, dereference, or null-pointer syntax.
    Pointer(Option<u64>),
}

impl Value {
    /// Returns a deep copy of an initialized field of a record value.
    pub fn record_field(&self, name: &str) -> Option<Option<Value>> {
        let Self::Record { fields, .. } = self else {
            return None;
        };
        fields
            .get(name)
            .map(|cell| cell.borrow().as_ref().map(clone_value_deep))
    }

    pub fn record_type_id(&self) -> Option<u16> {
        match self {
            Self::Record { type_id, .. } => Some(*type_id),
            _ => None,
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Integer(value) => write!(f, "{value}"),
            Self::Real(value) => write!(f, "{value}"),
            Self::Logical(value) => write!(f, "{}", if *value { "صواب" } else { "خطأ" }),
            Self::Character(value) => write!(f, "{value}"),
            Self::Text(value) => write!(f, "{value}"),
            Self::Array(_) => write!(f, "<صفيفة>"),
            Self::Record { .. } => write!(f, "<مركب>"),
            Self::File(Some(_)) => write!(f, "<ملف مفتوح>"),
            Self::File(None) => write!(f, "<ملف مغلق>"),
            Self::Pointer(Some(value)) => write!(f, "<مؤشر:{value}>"),
            Self::Pointer(None) => write!(f, "<مؤشر>"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Program {
    origins: Vec<syntax::LineOrigin>,
    declarations: HashMap<String, (Type, Span)>,
    arrays: HashMap<String, ArraySpec>,
    record_types: HashMap<u16, RecordDefinition>,
    constants: HashMap<String, Value>,
    constant_spans: HashMap<String, Span>,
    library_spans: HashMap<String, Span>,
    routines: HashMap<String, Routine>,
    libraries: HashSet<String>,
    statements: Vec<Stmt>,
}

impl Program {
    fn locate(&self, span: Span) -> (Span, Option<String>) {
        syntax::locate(&self.origins, span)
    }
}

#[derive(Clone, Debug)]
struct TypeAlias {
    ty: Type,
    array_spec: Option<ArraySpec>,
}

#[derive(Clone, Debug)]
struct Parameter {
    name: String,
    ty: Type,
    constant: bool,
}

#[derive(Clone, Debug)]
struct Routine {
    parameters: Vec<Parameter>,
    return_type: Option<Type>,
    visible_globals: HashMap<String, (Type, Span)>,
    visible_constants: HashMap<String, Value>,
    constants: HashMap<String, Value>,
    constant_spans: HashMap<String, Span>,
    visible_arrays: HashMap<String, ArraySpec>,
    declarations: HashMap<String, (Type, Span)>,
    arrays: HashMap<String, ArraySpec>,
    statements: Vec<Stmt>,
    span: Span,
}

#[derive(Clone, Debug)]
struct RecordField {
    ty: Type,
    array_spec: Option<ArraySpec>,
}

#[derive(Clone, Debug)]
struct RecordDefinition {
    name: String,
    fields: HashMap<String, RecordField>,
}

#[derive(Clone, Debug)]
struct ArraySpec {
    element_type: Type,
    dimensions: Vec<usize>,
}

#[derive(Clone, Debug)]
enum LValue {
    Variable {
        name: String,
        span: Span,
    },
    Index {
        name: String,
        indexes: Vec<Expr>,
        span: Span,
    },
    IndexedField {
        name: String,
        indexes: Vec<Expr>,
        fields: Vec<String>,
        span: Span,
    },
    Field {
        name: String,
        fields: Vec<String>,
        span: Span,
    },
    FieldIndex {
        name: String,
        record_indexes: Option<Vec<Expr>>,
        fields: Vec<String>,
        indexes: Vec<Expr>,
        span: Span,
    },
}

#[derive(Clone, Debug)]
enum Stmt {
    Assign {
        target: LValue,
        value: Expr,
        span: Span,
    },
    Read {
        targets: Vec<LValue>,
        span: Span,
    },
    Write {
        parts: Vec<OutputPart>,
        span: Span,
    },
    While {
        condition: Condition,
        body: Vec<Stmt>,
        span: Span,
    },
    RepeatUntil {
        condition: Condition,
        body: Vec<Stmt>,
        span: Span,
    },
    Counted {
        count: Expr,
        body: Vec<Stmt>,
        span: Span,
    },
    For {
        name: String,
        start: Expr,
        end: Expr,
        step: Option<Expr>,
        body: Vec<Stmt>,
        span: Span,
    },
    Call {
        name: String,
        arguments: Vec<Expr>,
        span: Span,
    },
    Return {
        value: Option<Expr>,
        span: Span,
    },
    Terminate {
        span: Span,
    },
    If {
        condition: Condition,
        then_body: Vec<Stmt>,
        else_body: Vec<Stmt>,
        span: Span,
    },
    Draw {
        geometry: DrawGeometry,
        span: Span,
    },
    OpenFile {
        name: String,
        path: Expr,
        mode: FileMode,
        span: Span,
    },
    ReadFile {
        name: String,
        targets: Vec<LValue>,
        span: Span,
    },
    WriteFile {
        name: String,
        parts: Vec<OutputPart>,
        span: Span,
    },
    CloseFile {
        name: String,
        span: Span,
    },
}

#[derive(Clone, Debug)]
enum OutputPart {
    Expression(Expr),
    Text(String),
    Newline,
}

#[derive(Clone, Debug)]
enum DrawGeometry {
    Point(Expr, Expr),
    Line(Vec<(Expr, Expr)>),
    Circle {
        center: (Expr, Expr),
        diameter: Expr,
    },
    Ellipse {
        center: (Expr, Expr),
        diameters: (Expr, Expr),
    },
    Rectangle {
        from: (Expr, Expr),
        to: (Expr, Expr),
    },
    Triangle([(Expr, Expr); 3]),
    StrokeColor([Expr; 3]),
    FillColor([Expr; 3]),
    FillCircle {
        center: (Expr, Expr),
        diameter: Expr,
    },
    FillEllipse {
        center: (Expr, Expr),
        diameters: (Expr, Expr),
    },
    FillRectangle {
        from: (Expr, Expr),
        to: (Expr, Expr),
    },
    FillTriangle([(Expr, Expr); 3]),
    FillCanvas(Option<[Expr; 3]>),
    Label {
        position: Option<(Expr, Expr)>,
        values: Vec<OutputPart>,
    },
}

#[derive(Clone, Debug)]
enum Expr {
    Integer(i64, Span),
    Real(f64, Span),
    Logical(bool, Span),
    Text(String, Span),
    Character(char, Span),
    Variable(String, Span),
    Index(String, Vec<Expr>, Span),
    IndexedField(String, Vec<Expr>, Vec<String>, Span),
    Field(String, Vec<String>, Span),
    FieldIndex(String, Option<Vec<Expr>>, Vec<String>, Vec<Expr>, Span),
    Call(String, Vec<Expr>, Span),
    Unary(Box<Expr>, Unary, Span),
    Binary(Box<Expr>, Arithmetic, Box<Expr>, Span),
}

#[derive(Clone, Debug)]
enum Condition {
    Expression(Expr),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Arithmetic {
    Add,
    Subtract,
    Multiply,
    Divide,
    IntegerDivide,
    Power,
    Greater,
    GreaterOrEqual,
    Less,
    LessOrEqual,
    Equal,
    NotEqual,
    And,
    Or,
}

#[derive(Clone, Copy, Debug)]
enum Unary {
    Positive,
    Negate,
    Not,
    Absolute,
}

#[derive(Clone, Debug)]
enum ControlFlow {
    Continue,
    Return(Option<Value>),
    Halt,
}
