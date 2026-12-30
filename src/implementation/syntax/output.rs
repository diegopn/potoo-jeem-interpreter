use super::expressions::parse_expr;
use super::grammar::{source_span, span};
use super::*;

pub(super) fn parse_write(line: &SourceLine, text: &str) -> Result<Stmt, Diagnostic> {
    let parts = parse_output_parts(line, text)?;
    Ok(Stmt::Write {
        parts,
        span: span(line, 1),
    })
}

pub(super) fn parse_output_parts(
    line: &SourceLine,
    text: &str,
) -> Result<Vec<OutputPart>, Diagnostic> {
    let mut parts = Vec::new();
    for part in split_output_parts(text) {
        let part = part.trim();
        if part == "سطر" {
            parts.push(OutputPart::Newline);
        } else if part.starts_with('"') && part.ends_with('"') && part.len() >= 2 {
            let text = parse_text_constant(part).ok_or_else(|| {
                diagnostic(
                    source_span(line, part),
                    "nested quotes are unsupported in output statements",
                )
            })?;
            parts.push(OutputPart::Text(text));
        } else {
            parts.push(OutputPart::Expression(parse_expr(line, part)?));
        }
    }
    if parts.is_empty() {
        return Err(diagnostic(
            span(line, 1),
            "output statement needs at least one item",
        ));
    }
    Ok(parts)
}

pub(super) fn split_output_parts(text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut parenthesis_depth = 0usize;
    let mut bracket_depth = 0usize;
    let mut quoted = false;
    let mut literal_end = 0;
    for (index, character) in text.char_indices() {
        if index < literal_end {
            continue;
        }
        if !quoted && let Some(end) = super::expressions::character_literal_end(text, index) {
            literal_end = end;
            continue;
        }
        if character == '"' && !is_escaped_quote(text, index) {
            quoted = !quoted;
        } else if !quoted && character == '(' {
            parenthesis_depth += 1;
        } else if !quoted && character == ')' {
            parenthesis_depth = parenthesis_depth.saturating_sub(1);
        } else if !quoted && character == '[' {
            bracket_depth += 1;
        } else if !quoted && character == ']' {
            bracket_depth = bracket_depth.saturating_sub(1);
        } else if !quoted
            && parenthesis_depth == 0
            && bracket_depth == 0
            && matches!(character, ',' | '،')
        {
            parts.push(&text[start..index]);
            start = index + character.len_utf8();
        }
    }
    parts.push(&text[start..]);
    parts
}
