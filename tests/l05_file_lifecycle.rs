use std::cell::{Cell, RefCell};
use std::rc::Rc;

use potoo_jeem_interpreter::{
    Execution, FileHandle, FileMode, Host, Interpreter, RuntimeError, Value, check, parse,
};

#[derive(Clone, Default)]
struct FileHost {
    events: Rc<RefCell<Vec<String>>>,
    next_handle: Rc<Cell<FileHandle>>,
    fail_close: bool,
}

impl Host for FileHost {
    fn input(&mut self) -> Result<String, String> {
        Err("unexpected input".into())
    }

    fn output(&mut self, _: &str) -> Result<(), String> {
        Ok(())
    }

    fn open_file(&mut self, path: &str, _: FileMode) -> Result<FileHandle, String> {
        let handle = self.next_handle.get() + 1;
        self.next_handle.set(handle);
        self.events
            .borrow_mut()
            .push(format!("open {path} {handle}"));
        Ok(handle)
    }

    fn close_file(&mut self, handle: FileHandle) -> Result<(), String> {
        self.events.borrow_mut().push(format!("close {handle}"));
        if self.fail_close {
            Err("flush failed".into())
        } else {
            Ok(())
        }
    }
}

fn run(source: &str, host: &FileHost, limit: u64) -> Result<Execution, RuntimeError> {
    let program = parse(source).unwrap();
    check(&program).unwrap();
    Interpreter::new(host.clone())
        .with_step_limit(limit)
        .run(&program)
}

const OPEN: &str = "المتحول ف: ملف\nأفتح ف للكتابة في \"x\"";

#[test]
fn remaining_files_close_on_normal_exit_and_do_not_escape_as_open() {
    let host = FileHost::default();
    let execution = run(OPEN, &host, 100).unwrap();
    assert_eq!(*host.events.borrow(), ["open x 1", "close 1"]);
    assert_eq!(execution.variables["ف"], Value::File(None));
}

#[test]
fn explicit_close_is_not_repeated_and_can_be_reopened() {
    let host = FileHost::default();
    run(
        &format!("{OPEN}\nأغلق ف\nأفتح ف للكتابة في \"y\"\nأغلق ف"),
        &host,
        100,
    )
    .unwrap();
    assert_eq!(
        *host.events.borrow(),
        ["open x 1", "close 1", "open y 2", "close 2"]
    );
}

#[test]
fn runtime_error_closes_files_and_preserves_the_original_error() {
    let host = FileHost {
        fail_close: true,
        ..FileHost::default()
    };
    let error = run(&format!("{OPEN}\nأكتب 1 ÷ 0"), &host, 100).unwrap_err();
    assert!(error.message.contains("division by zero"), "{error}");
    assert!(error.message.contains("flush failed"), "{error}");
    assert_eq!(*host.events.borrow(), ["open x 1", "close 1"]);
}

#[test]
fn close_failure_is_reported_and_not_retried() {
    for explicit in [false, true] {
        let host = FileHost {
            fail_close: true,
            ..FileHost::default()
        };
        let source = if explicit {
            format!("{OPEN}\nأغلق ف")
        } else {
            OPEN.to_owned()
        };
        let error = run(&source, &host, 100).unwrap_err();
        assert!(error.message.contains("flush failed"), "{error}");
        assert_eq!(*host.events.borrow(), ["open x 1", "close 1"]);
    }
}

#[test]
fn halt_and_step_limit_close_all_open_files() {
    for (ending, limit, fails) in [("أنتهي", 100, false), ("أكتب \"unreachable\"", 2, true)]
    {
        let host = FileHost::default();
        let source = format!("{OPEN}\nالمتحول ق: ملف\nأفتح ق للكتابة في \"y\"\n{ending}");
        let result = run(&source, &host, limit);
        assert_eq!(result.is_err(), fails);
        assert_eq!(
            *host.events.borrow(),
            ["open x 1", "open y 2", "close 2", "close 1"]
        );
    }
}

#[test]
fn closing_a_reference_updates_the_original_file_variable() {
    let host = FileHost::default();
    let source = format!(
        "الخوارزمية اغلاق(ق: ملف)\n{{\nأغلق ق\n}}\n{OPEN}\nاغلاق(ف)\nأفتح ف للكتابة في \"y\""
    );
    run(&source, &host, 100).unwrap();
    assert_eq!(
        *host.events.borrow(),
        ["open x 1", "close 1", "open y 2", "close 2"]
    );
}

#[test]
fn cleanup_attempts_every_close_even_when_the_host_rejects_them() {
    let host = FileHost {
        fail_close: true,
        ..FileHost::default()
    };
    let source = format!("{OPEN}\nالمتحول ق: ملف\nأفتح ق للكتابة في \"y\"");
    let error = run(&source, &host, 100).unwrap_err();
    assert_eq!(error.message.matches("flush failed").count(), 2);
    assert_eq!(
        *host.events.borrow(),
        ["open x 1", "open y 2", "close 2", "close 1"]
    );
}
