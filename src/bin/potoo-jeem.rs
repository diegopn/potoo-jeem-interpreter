use std::collections::HashMap;
use std::io::{self, Write};
use std::path::PathBuf;

use potoo_jeem_interpreter::{Circle, Host, Interpreter, Span, check, parse_with_library_loader};

struct CliHost;

impl Host for CliHost {
    fn input(&mut self) -> Result<String, String> {
        io::stdout().flush().map_err(|error| error.to_string())?;
        let mut line = String::new();
        let bytes_read = io::stdin()
            .read_line(&mut line)
            .map_err(|error| error.to_string())?;
        if bytes_read == 0 {
            return Err("end of input".to_owned());
        }
        Ok(line.trim_end_matches(['\r', '\n']).to_owned())
    }

    fn output(&mut self, text: &str) -> Result<(), String> {
        io::stdout()
            .lock()
            .write_all(text.as_bytes())
            .map_err(|error| error.to_string())
    }

    fn draw_circle(&mut self, _circle: Circle) -> Result<(), String> {
        Err("drawing is unavailable in the command-line host".to_owned())
    }
}

fn main() {
    if let Err(message) = run() {
        eprintln!("{message}");
        std::process::exit(1);
    }
}

fn format_error(
    path: &str,
    libraries: &HashMap<String, PathBuf>,
    source: Option<&str>,
    span: Span,
    message: &str,
) -> String {
    let file = match source {
        Some(name) => libraries
            .get(name)
            .map_or_else(|| name.to_owned(), |path| path.display().to_string()),
        None => path.to_owned(),
    };
    format!("{file}:{}:{}: {message}", span.line, span.column)
}

fn run() -> Result<(), String> {
    let mut arguments = std::env::args().skip(1);
    let path = arguments
        .next()
        .ok_or_else(|| "usage: potoo-jeem <source-file>".to_owned())?;
    if arguments.next().is_some() {
        return Err("usage: potoo-jeem <source-file>".to_owned());
    }
    let source = std::fs::read_to_string(&path).map_err(|error| format!("{path}: {error}"))?;
    let source_directory = std::path::Path::new(&path)
        .parent()
        .filter(|directory| !directory.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."))
        .to_owned();
    let executable_library_directory = std::env::current_exe()
        .ok()
        .and_then(|executable| executable.parent().map(|parent| parent.join("common libs")));
    let mut library_paths = HashMap::new();
    let program = parse_with_library_loader(&source, |library| {
        if library.contains('/') || library.contains('\\') || library == "." || library == ".." {
            return Err("library name must be a file name without a path".to_owned());
        }
        let file_name = format!("{library}.jeem");
        for directory in std::iter::once(Some(source_directory.as_path()))
            .chain(std::iter::once(executable_library_directory.as_deref()))
            .flatten()
        {
            let candidate = directory.join(&file_name);
            match std::fs::read_to_string(&candidate) {
                Ok(source) => {
                    library_paths.insert(file_name.clone(), candidate);
                    return Ok(Some(source));
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(format!("{}: {error}", candidate.display())),
            }
        }
        Ok(None)
    })
    .map_err(|diagnostics| {
        diagnostics
            .into_iter()
            .map(|diagnostic| {
                format_error(
                    &path,
                    &library_paths,
                    diagnostic.source.as_deref(),
                    diagnostic.span,
                    &diagnostic.message,
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    })?;
    check(&program).map_err(|diagnostics| {
        diagnostics
            .into_iter()
            .map(|diagnostic| {
                format_error(
                    &path,
                    &library_paths,
                    diagnostic.source.as_deref(),
                    diagnostic.span,
                    &diagnostic.message,
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    })?;
    let execution = Interpreter::new(CliHost).run_owned(program);
    let flush_result = io::stdout().flush().map_err(|error| error.to_string());
    execution.map_err(|error| {
        format_error(
            &path,
            &library_paths,
            error.source.as_deref(),
            error.span,
            &error.message,
        )
    })?;
    flush_result?;
    Ok(())
}
