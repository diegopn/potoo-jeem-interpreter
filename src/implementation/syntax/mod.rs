use super::analysis::array_type;
use super::runtime::eval_constant_expression;
use super::*;
use std::borrow::Cow;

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
struct SourceLine<'source> {
    number: usize,
    text: &'source str,
}

struct Parser<'source> {
    lines: Vec<SourceLine<'source>>,
    at: usize,
    declarations: HashMap<String, (Type, Span)>,
    arrays: HashMap<String, ArraySpec>,
    record_types: HashMap<u16, RecordDefinition>,
    record_names: HashMap<String, u16>,
    type_aliases: HashMap<String, TypeAlias>,
    constants: HashMap<String, Value>,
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

/// Parses a Jeem program and resolves nonstandard `أدرج` files with `loader`.
/// The loader receives a library name without its `.jeem` extension.
pub fn parse_with_library_loader<F>(source: &str, mut loader: F) -> Result<Program, Vec<Diagnostic>>
where
    F: FnMut(&str) -> Result<Option<String>, String>,
{
    let expanded = if source_needs_expansion(source) {
        Cow::Owned(
            expand_source(source, &mut loader, &mut HashMap::new(), &mut Vec::new(), 0)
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
        });
    }
    let mut parser = Parser {
        lines,
        at: 0,
        declarations: HashMap::new(),
        arrays: HashMap::new(),
        record_types: HashMap::new(),
        record_names: HashMap::new(),
        type_aliases: HashMap::new(),
        constants: HashMap::new(),
        post_condition: None,
        routines: HashMap::new(),
        libraries: HashSet::new(),
        local_declarations: None,
        local_arrays: None,
        local_constants: None,
        in_routine: false,
    };
    let statements = parser.block(false).map_err(|error| vec![error])?;
    Ok(Program {
        declarations: parser.declarations,
        arrays: parser.arrays,
        record_types: parser.record_types,
        constants: parser.constants,
        routines: parser.routines,
        libraries: parser.libraries,
        statements,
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
