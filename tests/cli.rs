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
        stderr.contains(".jeem:1:1:"),
        "missing source line and column: {stderr}"
    );
    assert!(
        stderr.to_lowercase().contains("unsupported statement"),
        "missing useful diagnostic: {stderr}"
    );
}

#[test]
fn complex_magnitude_avoids_intermediate_overflow() {
    let output = run_source(
        "أدرج \"الأعداد العقدية\"\nالمتحول ز: عقدي\nأجعل_عقدي(ز، 10.0 ^ 200، 0)\nأكتب طويلة_عقدي(ز)\n",
        &[],
        None,
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let magnitude: f64 = String::from_utf8(output.stdout).unwrap().parse().unwrap();
    assert!((magnitude / 1e200 - 1.0).abs() < 1e-12);
}

#[test]
fn complex_output_separates_zero_and_negative_components() {
    for (imaginary, expected) in [("0", "1 + 0 ت"), ("2", "1 + 2 ت"), ("-2", "1-2 ت")] {
        let source = format!(
            "أدرج \"الأعداد العقدية\"\nالمتحول ز: عقدي\nأجعل_عقدي(ز، 1، {imaginary})\nأكتب_عقدي(ز)\n"
        );
        assert_output(&run_source(&source, &[], None), expected.as_bytes());
    }
}

#[test]
fn complex_overflow_is_reported_before_output() {
    let output = run_source(
        "أدرج \"الأعداد العقدية\"\nالمتحول ز: عقدي\nأجعل_عقدي(ز، 10.0 ^ 200، 0)\nأضرب_عقدي(ز، ز، ز)\nأكتب_عقدي(ز)\n",
        &[],
        None,
    );
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("not finite"));
}

#[test]
fn cli_distinguishes_empty_line_from_end_of_input() {
    let source = "أدرج \"حروف\"\nالمتحول ق: صفيفة[4] من حرف\nأقرأ ق\nأكتب طول_الكلمة(ق)\n";
    let empty_stream = run_source(source, &[], Some(b""));
    assert!(!empty_stream.status.success());
    assert!(String::from_utf8_lossy(&empty_stream.stderr).contains("end of input"));
    assert_output(&run_source(source, &[], Some(b"\n")), b"0");
    assert_output(&run_source(source, &[], Some(b"abc\n")), b"3");
}

#[test]
fn cli_rejects_extra_arguments() {
    let source = SourceFile::new("jeem", "أكتب 1\n");
    let output = Command::new(env!("CARGO_BIN_EXE_potoo-jeem"))
        .arg(&source.0)
        .arg("extra")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("usage:"));
    assert!(
        !Command::new(env!("CARGO_BIN_EXE_potoo-jeem"))
            .output()
            .unwrap()
            .status
            .success()
    );
}

#[test]
fn range_stops_when_next_value_would_overflow() {
    let source = "المتحول س: صحيح\nأكرر من س = 2147483646 إلى 2147483647 بخطوة 2\n{\nأكتب س\n}\n";
    assert_output(&run_source(source, &[], None), b"2147483646");
}

#[test]
fn tangent_preserves_sign_near_asymptote() {
    for (angle, positive) in [("1.57079", true), ("1.5708", false)] {
        let source = format!("أدرج \"رياضيات\"\nأكتب ظل({angle})\n");
        let output = run_source(&source, &[], None);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let result: f64 = String::from_utf8(output.stdout).unwrap().parse().unwrap();
        assert_eq!(result.is_sign_positive(), positive);
        assert!(result.abs() > 100_000.0 && result.abs() < 10_000_000.0);
    }
}

#[test]
fn cli_reports_the_path_and_position_of_an_included_file() {
    let library = SourceFile::new("jeem", "!! تعليق\nالمتحول س: مجهول");
    let name = library.0.file_stem().unwrap().to_str().unwrap();
    let output = run_source(&format!("أدرج \"{name}\""), &[], None);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let column = "المتحول س: ".chars().count() + 1;
    assert!(
        stderr.starts_with(&format!("{}:2:{column}:", library.0.display())),
        "{stderr}"
    );
}
