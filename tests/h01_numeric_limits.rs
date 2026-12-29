use std::cell::RefCell;
use std::rc::Rc;

use potoo_jeem_interpreter::{Host, Interpreter, check, parse};

struct TestHost {
    input: String,
    output: Rc<RefCell<String>>,
}

impl Host for TestHost {
    fn input(&mut self) -> Result<String, String> {
        Ok(self.input.clone())
    }

    fn output(&mut self, text: &str) -> Result<(), String> {
        self.output.borrow_mut().push_str(text);
        Ok(())
    }
}

fn run(source: &str, input: &str) -> Result<String, String> {
    let program = parse(source).map_err(|errors| format!("{errors:?}"))?;
    check(&program).map_err(|errors| format!("{errors:?}"))?;
    let output = Rc::new(RefCell::new(String::new()));
    let host = TestHost {
        input: input.to_owned(),
        output: Rc::clone(&output),
    };
    Interpreter::new(host)
        .run(&program)
        .map_err(|error| error.to_string())?;
    let result = output.borrow().clone();
    Ok(result)
}

#[test]
fn assignments_accept_signed_boundaries_and_reject_values_outside_them() {
    for (ty, minimum, maximum, below, above) in [
        ("صغير", "-32768", "32767", "-32769", "32768"),
        (
            "صحيح",
            "-2147483648",
            "2147483647",
            "-2147483649",
            "2147483648",
        ),
    ] {
        for value in [minimum, maximum] {
            let source = format!("المتحول س: {ty}\nأجعل س = {value}\nأكتب س");
            assert_eq!(run(&source, "").unwrap(), value);
        }
        for value in [below, above] {
            let source = format!("المتحول س: {ty}\nأجعل س = {value}");
            assert!(run(&source, "").is_err(), "{ty} accepted {value}");
        }
    }
}

#[test]
fn input_obeys_the_declared_integer_width() {
    for (ty, value) in [("صغير", "32768"), ("صحيح", "2147483648")] {
        let source = format!("المتحول س: {ty}\nأقرأ س\nأكتب س");
        assert!(run(&source, value).is_err(), "{ty} accepted {value}");
    }
    assert_eq!(
        run("المتحول س: صغير\nأقرأ س\nأكتب س", "-32768").unwrap(),
        "-32768"
    );
}

#[test]
fn converted_arguments_and_integer_results_obey_their_width() {
    let routine = "الخوارزمية عرض(س: صغير)\n{\nأكتب س\n}\n";
    assert_eq!(run(&format!("{routine}عرض(32767)"), "").unwrap(), "32767");
    assert!(run(&format!("{routine}عرض(32768)"), "").is_err());
    assert_eq!(run("أكتب صحيح(-2147483648.0)", "").unwrap(), "-2147483648");
    assert!(run("أكتب صحيح(2147483648.0)", "").is_err());
}

#[test]
fn math_library_preserves_the_values_given_in_lesson_fifteen() {
    let source = "أدرج \"رياضيات\"\nأكتب أكبر_عدد_صغير، \" / \"، أكبر_عدد_صحيح";
    assert_eq!(run(source, "").unwrap(), "32768 / 2147483648");
}
