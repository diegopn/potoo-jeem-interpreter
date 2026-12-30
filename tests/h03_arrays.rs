use std::cell::RefCell;
use std::rc::Rc;

use potoo_jeem_interpreter::{Host, Interpreter, check, parse};

struct Output(Rc<RefCell<String>>);

impl Host for Output {
    fn input(&mut self) -> Result<String, String> {
        Err("unexpected input".into())
    }

    fn output(&mut self, text: &str) -> Result<(), String> {
        self.0.borrow_mut().push_str(text);
        Ok(())
    }
}

fn run(source: &str) -> Result<String, String> {
    let program = parse(source).map_err(|error| format!("{error:?}"))?;
    check(&program).map_err(|error| format!("{error:?}"))?;
    let output = Rc::new(RefCell::new(String::new()));
    Interpreter::new(Output(Rc::clone(&output)))
        .run(&program)
        .map_err(|error| error.to_string())?;
    let result = output.borrow().clone();
    Ok(result)
}

#[test]
fn historical_dimensions_and_indexes_work_in_all_access_paths() {
    assert_eq!(run("الثابت ن = 2\nالنوع صف: صفيفة[3] من صحيح\nالمتحول م: صفيفة[ن][3][4] من صحيح\nالمتحول ع: صفيفة[2] من صف\nأجعل م[1][2][4] = 17\nأجعل م[2][3][1] = 29\nأجعل ع[2][3] = م[1][2][4]\nأكتب م[2][3][1]، \" \"، ع[2][3]")
        .unwrap(), "29 17");
}

#[test]
fn chained_indexes_obey_each_dimension_and_reject_missing_indexes() {
    for index in [
        "[0][1]",
        "[1][0]",
        "[3][1]",
        "[1][4]",
        "[-1][1]",
        "[1]",
        "[1][1][1]",
    ] {
        let source = format!("المتحول م: صفيفة[2][3] من صحيح\nأجعل م{index} = 1");
        assert!(run(&source).is_err(), "{index}");
    }
    for dimensions in ["[0][2]", "[2][-1]", "[2][]", "[2][", "[1001][1000]"] {
        let source = format!("المتحول م: صفيفة{dimensions} من صحيح");
        assert!(run(&source).is_err(), "{dimensions}");
    }
}

#[test]
fn chained_indexes_work_for_record_arrays_and_array_fields() {
    assert_eq!(run("النوع بيانات: مركب\n{\nق: صفيفة[2][3] من صحيح\n}\nالمتحول ر: صفيفة[2][2] من بيانات\nأجعل ر[2][1].ق[1][3] = 9\nأكتب ر[2][1].ق[1][3]").unwrap(), "9");
}

#[test]
fn historical_indexing_preserves_nested_indexes_and_comma_extension() {
    let source = "النوع صف: صفيفة[3] من صحيح\nالمتحول م: صفيفة[2] من صف\nالمتحول ع: صفيفة[2][3] من صحيح\nالمتحول ف: صفيفة[1] من صحيح\nف[1] = 2\nم[ف[1]][3] = 7\nع[1، 2] = م[2][3]\nأكتب ع[1][2]، م[2، 3]";
    assert_eq!(run(source).unwrap(), "77");
    assert_eq!(
        run("المتحول م: صفيفة[2] من صفيفة[3] من حقيقي\nم[2][3] = 5.5\nأكتب م[2][3]").unwrap(),
        "5.5"
    );
}

#[test]
fn text_uses_a_terminator_within_the_one_dimensional_capacity() {
    let source = "أدرج \"حروف\"\nالمتحول ت: صفيفة[4] من حرف\nأنسخ_كلمة(\"abc\"، ت)\nأكتب ت[1]، ت[3]، صحيح(ت[4])، طول_الكلمة(ت)";
    assert_eq!(run(source).unwrap(), "ac03");
    assert!(run("أدرج \"حروف\"\nالمتحول ت: صفيفة[4] من حرف\nأنسخ_كلمة(\"abcd\"، ت)").is_err());
    assert!(run("أدرج \"حروف\"\nالمتحول ت: صفيفة[2][3] من حرف\nأنسخ_كلمة(\"a\"، ت)").is_err());
}
