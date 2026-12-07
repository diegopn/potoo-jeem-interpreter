use std::env;
use std::fs;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

static NEXT_FILE: AtomicU64 = AtomicU64::new(0);

struct SourceFile(PathBuf);

impl SourceFile {
    fn new(extension: &str, source: &str) -> Self {
        let id = NEXT_FILE.fetch_add(1, Ordering::Relaxed);
        let path = env::temp_dir().join(format!(
            "potoo-potoo-jeem-{}-{id}.{extension}",
            std::process::id()
        ));
        fs::write(&path, source).expect("temporary source should be writable");
        Self(path)
    }
}

impl Drop for SourceFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn run_source(source: &str, prefix_args: &[&str], input: Option<&[u8]>) -> Output {
    let source = SourceFile::new("jeem", source);
    let mut child = Command::new(env!("CARGO_BIN_EXE_potoo-jeem"))
        .args(prefix_args)
        .arg(&source.0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("CLI should start");
    if let Some(input) = input {
        child
            .stdin
            .as_mut()
            .expect("stdin should be piped")
            .write_all(input)
            .expect("test input should be writable");
    }
    drop(child.stdin.take());
    child.wait_with_output().expect("CLI should finish")
}

fn assert_output(output: &Output, expected: &[u8]) {
    assert!(
        output.status.success(),
        "CLI failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stdout, expected);
}

#[test]
fn cli_runs_documented_example_and_matches_exact_stdout() {
    let output = run_source("أكتب \"مرحبا\"\n", &[], None);
    assert_output(&output, b"\xd9\x85\xd8\xb1\xd8\xad\xd8\xa8\xd8\xa7");
}

#[test]
fn cli_reads_standard_input_and_matches_exact_stdout() {
    let output = run_source(
        "المتحول قيمة: صحيح\nأقرأ قيمة\nأكتب قيمة\n",
        &[],
        Some(b"42\n"),
    );
    assert_output(&output, b"42");
}

#[test]
fn cli_flushes_output_before_waiting_for_input() {
    let source = SourceFile::new(
        "jeem",
        "المتحول قيمة: صحيح\nأكتب \"prompt\"\nأقرأ قيمة\nأكتب قيمة\n",
    );
    let mut child = Command::new(env!("CARGO_BIN_EXE_potoo-jeem"))
        .arg(&source.0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("CLI should start");
    let mut stdin = child.stdin.take().expect("stdin should be piped");
    let mut stdout = child.stdout.take().expect("stdout should be piped");
    let (prompt_sender, prompt_receiver) = mpsc::channel();
    let (rest_sender, rest_receiver) = mpsc::channel();
    let reader = thread::spawn(move || {
        let mut prompt = [0; 6];
        let prompt_result = stdout.read_exact(&mut prompt).map(|_| prompt);
        let _ = prompt_sender.send(prompt_result);
        let mut rest = Vec::new();
        let _ = rest_sender.send(stdout.read_to_end(&mut rest).map(|_| rest));
    });

    let prompt = match prompt_receiver.recv_timeout(Duration::from_secs(5)) {
        Ok(Ok(prompt)) => prompt,
        result => {
            let _ = child.kill();
            let _ = child.wait();
            panic!("CLI did not flush its prompt before input: {result:?}");
        }
    };
    if &prompt != b"prompt" {
        let _ = child.kill();
        let _ = child.wait();
        panic!("CLI emitted an unexpected prompt: {prompt:?}");
    }
    stdin
        .write_all(b"42\n")
        .expect("test input should be writable");
    drop(stdin);

    let status = child.wait().expect("CLI should finish");
    assert!(status.success(), "CLI failed with {status}");
    let remaining = rest_receiver
        .recv_timeout(Duration::from_secs(5))
        .expect("CLI output should close")
        .expect("CLI output should be readable");
    assert_eq!(remaining, b"42");
    reader.join().expect("output reader should finish");
}

#[test]
fn cli_preserves_output_when_execution_fails_after_writing() {
    let output = run_source(
        "المتحول قيمة: صحيح\nالمتحول نتيجة: حقيقي\nأقرأ قيمة\nأكتب قيمة\nأجعل نتيجة = 10 ÷ قيمة\n",
        &[],
        Some(b"0\n"),
    );

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(output.stdout, b"0");
    assert!(String::from_utf8_lossy(&output.stderr).contains("division by zero"));
}

#[test]
fn cli_executes_reference_feature_and_matches_exact_stdout() {
    let output = run_source("أكرر 3 مرة\n{\nأكتب 42, سطر\n}\n", &[], None);
    assert_output(&output, b"42\n42\n42\n");
}

#[test]
fn cli_rejects_malformed_source_with_useful_diagnostic() {
    let output = run_source("أكتب\n", &[], None);
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.starts_with("1:"),
        "missing source line and column: {stderr}"
    );
    assert!(
        stderr.to_lowercase().contains("unsupported statement"),
        "missing useful diagnostic: {stderr}"
    );
}
