use super::analysis::array_type;
use super::runtime::eval_constant_expression;
use super::*;
use std::borrow::Cow;
use std::sync::Arc;

mod declarations;
mod drawing;
mod expansion;
mod expressions;
mod grammar;
mod output;
mod statements;

use expansion::{expand_source, is_escaped_quote, parse_text_constant};
use grammar::{is_arabic_digit, is_arabic_letter, is_arabic_mark};

#[derive(Clone, Debug)]
// Internal spans use expanded line numbers for declaration ordering.
pub(super) struct LineOrigin {
    file: Option<Arc<str>>,
    line: usize,
    columns: Option<Vec<usize>>,
}

#[derive(Clone, Debug)]
struct SourceLine<'source> {
    number: usize,
    text: &'source str,
    columns: Option<&'source [usize]>,
    nesting: usize,
}

pub(super) fn locate(origins: &[LineOrigin], span: Span) -> (Span, Option<String>) {
    match span
        .line
        .checked_sub(1)
        .and_then(|index| origins.get(index))
    {
        Some(origin) => (
            Span {
                line: origin.line,
                column: span.column,
            },
            origin.file.as_deref().map(str::to_owned),
        ),
        None => (span, None),
    }
}

fn locate_diagnostic(origins: &[LineOrigin], mut error: Diagnostic) -> Diagnostic {
    let (span, source) = locate(origins, error.span);
    error.span = span;
    error.source = source;
    error
}

// Blocks use more parser stack than expressions.
const MAX_SYNTAX_DEPTH: usize = 32;
const MAX_BLOCK_DEPTH: usize = MAX_SYNTAX_DEPTH / 2;

struct Parser<'source> {
    lines: Vec<SourceLine<'source>>,
    at: usize,
    block_depth: usize,
    declarations: HashMap<String, (Type, Span)>,
    arrays: HashMap<String, ArraySpec>,
    record_types: HashMap<u16, RecordDefinition>,
    record_names: HashMap<String, u16>,
    type_aliases: HashMap<String, TypeAlias>,
    constants: HashMap<String, Value>,
    constant_spans: HashMap<String, Span>,
    library_spans: HashMap<String, Span>,
    local_constant_spans: Option<HashMap<String, Span>>,
    post_condition: Option<Condition>,
    routines: HashMap<String, Routine>,
    libraries: HashSet<String>,
    local_declarations: Option<HashMap<String, (Type, Span)>>,
    local_arrays: Option<HashMap<String, ArraySpec>>,
    local_constants: Option<HashMap<String, Value>>,
    in_routine: bool,
}

pub fn parse(source: &str) -> Result<Program, Vec<Diagnostic>> {
    parse_with_library_loader(source, |_| Ok(None))
}

/// Parses a Jeem program and resolves `أدرج` files with `loader`.
/// A returned file takes precedence over a built-in library of the same name.
/// The loader receives a library name without its `.jeem` extension.
pub fn parse_with_library_loader<F>(source: &str, mut loader: F) -> Result<Program, Vec<Diagnostic>>
where
    F: FnMut(&str) -> Result<Option<String>, String>,
{
    let mut origins = Vec::new();
    let expanded = if source_needs_expansion(source) {
        Cow::Owned(
            expand_source(
                source,
                &mut loader,
                &mut HashMap::new(),
                &mut Vec::new(),
                0,
                None,
                &mut origins,
            )
            .map_err(|error| vec![error])?,
        )
    } else {
        Cow::Borrowed(source)
    };
    let mut lines = Vec::with_capacity(expanded.lines().count());
    for (index, text) in expanded.lines().enumerate() {
        lines.push(SourceLine {
            number: index + 1,
            text,
            nesting: 0,
            columns: origins
                .get(index)
                .and_then(|origin| origin.columns.as_deref()),
        });
    }
    let mut parser = Parser {
        lines,
        at: 0,
        block_depth: 0,
        declarations: HashMap::new(),
        arrays: HashMap::new(),
        record_types: HashMap::new(),
        record_names: HashMap::new(),
        type_aliases: HashMap::new(),
        constants: HashMap::new(),
        constant_spans: HashMap::new(),
        library_spans: HashMap::new(),
        local_constant_spans: None,
        post_condition: None,
        routines: HashMap::new(),
        libraries: HashSet::new(),
        local_declarations: None,
        local_arrays: None,
        local_constants: None,
        in_routine: false,
    };
    let statements = parser
        .block(false)
        .map_err(|error| vec![locate_diagnostic(&origins, error)])?;
    Ok(Program {
        declarations: parser.declarations,
        arrays: parser.arrays,
        record_types: parser.record_types,
        constants: parser.constants,
        constant_spans: parser.constant_spans,
        library_spans: parser.library_spans,
        routines: parser.routines,
        libraries: parser.libraries,
        statements,
        origins,
    })
}

fn source_needs_expansion(source: &str) -> bool {
    if source
        .as_bytes()
        .windows(2)
        .any(|pair| pair == b"!!" || pair == b"*(")
    {
        return true;
    }

    source.lines().any(|line| {
        let line = line.trim_start();
        line.starts_with("بدل ") || line.starts_with("البديل ") || line.starts_with("أدرج ")
    })
}
