use std::cell::RefCell;
use std::rc::Rc;

use potoo_jeem_interpreter::{Host, Interpreter, check, parse};

struct OutputHost(Rc<RefCell<String>>);

impl Host for OutputHost {
    fn input(&mut self) -> Result<String, String> {
        Err("unexpected input".to_owned())
    }

    fn output(&mut self, text: &str) -> Result<(), String> {
        self.0.borrow_mut().push_str(text);
        Ok(())
    }
}

fn run(source: &str) -> Result<String, String> {
    let program = parse(source).map_err(|errors| format!("{errors:?}"))?;
    check(&program).map_err(|errors| format!("{errors:?}"))?;
    let output = Rc::new(RefCell::new(String::new()));
    Interpreter::new(OutputHost(Rc::clone(&output)))
        .run(&program)
        .map_err(|error| error.to_string())?;
    let result = output.borrow().clone();
    Ok(result)
}

#[test]
fn signs_bind_before_powers_as_in_the_course() {
    assert_eq!(
        run("أكتب -2 ^ 2، \" / \"، -(2 ^ 2)، \" / \"، +3 ^ 2، \" / \"، 2 ^ (-2)").unwrap(),
        "4 / -4 / 9 / 0.25"
    );
    assert_eq!(run("أكتب -1 ^ 0، -1 ^ 1، -1 ^ 2").unwrap(), "1-11");
    assert_eq!(run("الثابت س = -2 ^ 2\nأكتب س").unwrap(), "4");
    assert!(run("أكتب +صواب").is_err());
}

#[test]
fn character_codes_follow_the_course_windows_page() {
    let source = "المتحول س: صحيح\nالمتحول ح: حرف\nأجعل س = 'أ'\nأجعل ح = 237\nأكتب س، \" / \"، ح، \" / \"، 'أ' + 1\nإذا 'أ' < 196\n{\nأكتب \" ok\"\n}";
    assert_eq!(run(source).unwrap(), "195 / ي / 196 ok");
    for code in ["-1", "256"] {
        assert!(run(&format!("المتحول ح: حرف\nأجعل ح = {code}")).is_err());
    }
    assert!(run("المتحول س: صحيح\nأجعل س = '😀'").is_err());
    assert_eq!(
        run("أدرج \"رياضيات\"\nأكتب صحيح('أ')، \" / \"، باقي('أ'، 10)").unwrap(),
        "195 / 5"
    );
}

#[test]
fn integer_conversion_and_quotient_keep_the_documented_profile() {
    assert_eq!(
        run("أكتب صحيح(2.9)، \" / \"، صحيح(-2.9)، \" / \"، -7 \\ 3").unwrap(),
        "2 / -2 / -2"
    );
    assert_eq!(
        run("أدرج \"رياضيات\"\nأكتب باقي(-7، 3)، \" / \"، تدوير(7، 3)، \" / \"، تدوير(6، 3)")
            .unwrap(),
        "-1 / 9 / 6"
    );
}
