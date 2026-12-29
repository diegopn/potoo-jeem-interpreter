use std::cell::RefCell;
use std::rc::Rc;

use potoo_jeem_interpreter::{
    DrawingCommand, FileHandle, FileMode, Host, Interpreter, check, parse,
};

#[derive(Default, Clone)]
struct TestHost {
    events: Rc<RefCell<Vec<String>>>,
    output: Rc<RefCell<String>>,
}

impl Host for TestHost {
    fn input(&mut self) -> Result<String, String> {
        self.events.borrow_mut().push("input".into());
        Ok("x".into())
    }
    fn output(&mut self, text: &str) -> Result<(), String> {
        self.output.borrow_mut().push_str(text);
        Ok(())
    }
    fn open_file(&mut self, path: &str, mode: FileMode) -> Result<FileHandle, String> {
        self.events
            .borrow_mut()
            .push(format!("open {path} {mode:?}"));
        Ok(1)
    }
    fn write_file_text(&mut self, _: FileHandle, text: &str) -> Result<(), String> {
        self.events.borrow_mut().push(format!("write {text}"));
        Ok(())
    }
    fn read_file_value(&mut self, _: FileHandle) -> Result<String, String> {
        self.events.borrow_mut().push("read".into());
        Ok("42".into())
    }
    fn close_file(&mut self, _: FileHandle) -> Result<(), String> {
        self.events.borrow_mut().push("close".into());
        Ok(())
    }
    fn draw_command(&mut self, _: DrawingCommand) -> Result<(), String> {
        self.events.borrow_mut().push("draw".into());
        Ok(())
    }
}

fn run(source: &str) -> Result<TestHost, String> {
    let program = parse(source).map_err(|e| format!("{e:?}"))?;
    check(&program).map_err(|e| format!("{e:?}"))?;
    let host = TestHost::default();
    Interpreter::new(host.clone())
        .run(&program)
        .map_err(|e| e.to_string())?;
    Ok(host)
}

fn output(source: &str) -> String {
    run(source)
        .expect("program should run")
        .output
        .borrow()
        .clone()
}

#[test]
fn file_statements_reach_the_host_in_order() {
    let host = run("المتحول ف: ملف\nالمتحول س: صحيح\nأفتح ف للكتابة في \"x\"\nأكتب في ف : \"abc\"\nأغلق ف\nأفتح ف للقراءة من \"x\"\nأقرأ من ف : س\nأغلق ف\nأكتب س").unwrap();
    assert_eq!(
        *host.events.borrow(),
        [
            "open x Write",
            "write abc",
            "close",
            "open x Read",
            "read",
            "close"
        ]
    );
    assert_eq!(*host.output.borrow(), "42");
}

#[test]
fn global_cells_are_shared_without_caller_shadowing() {
    assert_eq!(
        output(
            "المتحول س: صحيح\nالخوارزمية تهيئة()\n{\nأجعل س = 1\n}\nالخوارزمية عرض()\n{\nأكتب س\n}\nالخوارزمية اختبار()\n{\nالمتحول س: صحيح\nأجعل س = 2\nعرض()\n}\nتهيئة()\nاختبار()\nأكتب س"
        ),
        "11"
    );
}

#[test]
fn local_constants_are_available_at_runtime() {
    assert_eq!(
        output("الخوارزمية اختبار()\n{\nالثابت س = 7\nالثابت ع = 2\nأكتب س + ع\n}\nاختبار()"),
        "9"
    );
}

#[test]
fn complex_destination_index_is_evaluated_once() {
    assert_eq!(
        output(
            "أدرج \"الأعداد العقدية\"\nالمتحول عداد: صحيح\nأجعل عداد = 0\nالتابع التالي() -> صحيح\n{\nأجعل عداد = عداد + 1\nأرجع عداد\n}\nالمتحول بيانات: صفيفة[2] من عقدي\nأجعل_عقدي(بيانات[التالي()]، 3، 4)\nأكتب عداد، \" \"، بيانات[1].ح"
        ),
        "1 3"
    );
}

#[test]
fn operators_respect_precedence_indexes_and_character_literals() {
    assert_eq!(
        output(
            "المتحول بيانات: صفيفة[3] من صحيح\nأجعل بيانات[2] = 7\nأكتب -2 + 3، \" \"، -2 ^ 2، \" \"، بيانات[1 + 1]، \" \"، '+'، ','، '×'"
        ),
        "1 4 7 +,×"
    );
    assert_eq!(output("إذا نفي صواب أو صواب\n{\nأكتب \"ok\"\n}"), "ok");
    assert_eq!(output("أكتب -9223372036854775808"), "-9223372036854775808");
}

#[test]
fn line_comments_do_not_open_multiline_comments() {
    assert_eq!(output("!! *(\nأكتب \"ok\" !! *(\n"), "ok");
}

#[test]
fn text_arguments_and_character_assignments_work() {
    assert_eq!(
        output(
            "أدرج \"حروف\"\nالثابت نص = \"abc\"\nالمتحول س: صحيح\nالمتحول ح: حرف\nأجعل س = 'أ'\nأجعل ح = 65\nأكتب طول_الكلمة(\"abc\")، طول_الكلمة(نص)، \" \"، س، \" \"، ح"
        ),
        "33 195 A"
    );
    assert!(run("المتحول ح: حرف\nأجعل ح = -1").is_err());
}

#[test]
fn invalid_label_and_return_are_reported_during_check() {
    let label = parse("أنقش مفقود").unwrap();
    assert!(check(&label).is_err());
    let routine = parse("التابع اختبار() -> صحيح\n{\nأرجع مفقود\n}\nأكتب اختبار()").unwrap();
    let errors = check(&routine).unwrap_err();
    assert_eq!(errors.len(), 1, "{errors:?}");
}

#[test]
fn malformed_calls_and_headers_are_rejected() {
    assert!(parse("التابع قيمة() nonsense -> صحيح\n{\nأرجع 1\n}").is_err());
    assert!(parse("اختبار(1,,2)").is_err());
    assert!(parse("اختبار()").is_ok());
}

#[test]
fn palette_rejects_negative_indices_without_drawing() {
    for index in [-1, -8] {
        assert!(run(&format!("أدرج \"ألوان\"\nأنتقي_اللون({index})")).is_err());
    }
    for index in [0, 7, 8] {
        let host = run(&format!("أدرج \"ألوان\"\nأنتقي_اللون({index})")).unwrap();
        assert_eq!(*host.events.borrow(), ["draw", "draw"]);
    }
}

#[test]
fn powers_with_dynamic_or_negative_exponents_have_real_type() {
    assert_eq!(
        output("المتحول ن: صحيح\nالمتحول س: حقيقي\nأجعل ن = -1\nأجعل س = 2 ^ ن\nأكتب س"),
        "0.5"
    );
    assert!(run("المتحول س: صحيح\nأجعل س = 2 ^ -1").is_err());
    assert_eq!(output("المتحول س: صحيح\nأجعل س = 2 ^ 3\nأكتب س"), "8");
}

#[test]
fn termination_in_an_expression_stops_the_program() {
    assert_eq!(
        output("التابع توقف() -> صحيح\n{\nأنتهي\n}\nأكتب توقف() + 1\nأكتب \"after\""),
        ""
    );
    assert_eq!(
        output(
            "التابع توقف() -> منطقي\n{\nأنتهي\n}\nإذا توقف()\n{\nأكتب \"bad\"\n}\nأكتب \"after\""
        ),
        ""
    );
}

#[test]
fn file_assignment_and_misplaced_postconditions_are_rejected() {
    assert!(run("المتحول ف، ق: ملف\nأفتح ف للكتابة في \"x\"\nأجعل ق = ف\nأغلق ف\nأغلق ق").is_err());
    assert!(parse("أكرر\n{\nإذا صواب\n{\nأكتب \"x\"\n}حتى صواب\n}").is_err());
    assert!(parse("أكرر\n{\nإذا صواب\n{\nأكتب \"x\"\n}\n}حتى صواب").is_ok());
}

#[test]
fn invalid_input_targets_do_not_consume_host_input() {
    for source in [
        "النوع بيانات١: مركب\n{\nس: صحيح\n}\nالمتحول ر: بيانات١\nأقرأ ر",
        "المتحول ر: صفيفة[2، 2] من حرف\nأقرأ ر",
    ] {
        let program = parse(source).unwrap();
        let host = TestHost::default();
        assert!(Interpreter::new(host.clone()).run(&program).is_err());
        assert!(host.events.borrow().is_empty());
    }
    let host = run("المتحول ر: صفيفة[4] من حرف\nأقرأ ر\nأكتب ر[1]").unwrap();
    assert_eq!(*host.output.borrow(), "x");
}

#[test]
fn word_operations_reject_multidimensional_arrays() {
    assert_eq!(
        output("أدرج \"حروف\"\nالمتحول أ: صفيفة[4] من حرف\nأقرأ أ\nأكتب طول_الكلمة(أ)"),
        "1"
    );
    assert!(run("أدرج \"حروف\"\nالمتحول أ: صفيفة[2، 2] من حرف\nأنسخ_كلمة(\"x\"، أ)").is_err());
}

#[test]
fn constants_and_libraries_must_precede_use() {
    let program = parse("أكتب ث\nالثابت ث = 42").unwrap();
    assert!(check(&program).is_err());
    let program = parse("الخوارزمية اختبار()\n{\nأكتب ث\nالثابت ث = 42\n}\nاختبار()").unwrap();
    assert!(check(&program).is_err());
    assert_eq!(output("الثابت ث = 42\nأكتب ث"), "42");

    let missing = parse("أكتب ظل(0)").unwrap();
    assert!(check(&missing).is_err());
    let late = parse("أكتب ظل(0)\nأدرج \"رياضيات\"").unwrap();
    assert!(check(&late).is_err());
    assert!(Interpreter::new(TestHost::default()).run(&late).is_err());
    assert!(parse("الثابت ث = ظل(0)\nأدرج \"رياضيات\"").is_err());
    assert_eq!(output("أدرج \"رياضيات\"\nالثابت ث = ظل(0)\nأكتب ث"), "0");
}

#[test]
fn record_array_fields_can_be_indexed_and_read() {
    assert_eq!(
        output(
            "النوع بيانات١: مركب\n{\nق: صفيفة[3] من حرف\n}\nالمتحول ر: بيانات١\nأجعل ر.ق[2] = 'x'\nأكتب ر.ق[1 + 1]"
        ),
        "x"
    );
    assert_eq!(
        output(
            "النوع بيانات١: مركب\n{\nق: صفيفة[3] من حرف\n}\nالمتحول ر: صفيفة[2] من بيانات١\nأقرأ ر[2].ق\nأكتب ر[2].ق[1]"
        ),
        "x"
    );
}

#[test]
fn diagnostics_use_unicode_scalar_columns_and_real_literal_positions() {
    let source = "أدرج \"حروف\"\nأكتب طول_الكلمة(1)";
    let errors = check(&parse(source).unwrap()).unwrap_err();
    let expected_column = "أكتب طول_الكلمة(".chars().count() + 1;
    assert_eq!(errors[0].span.line, 2);
    assert_eq!(errors[0].span.column, expected_column);
    let error = parse("عرب *( unfinished").unwrap_err();
    assert_eq!(error[0].span.column, 5);
}

#[test]
fn array_dimensions_and_parameters_obey_source_constraints() {
    assert!(parse("المتحول أ: صفيفة[باقي(4، 2) + 1] من صحيح").is_err());
    assert!(parse("أدرج \"رياضيات\"\nالمتحول أ: صفيفة[باقي(4، 2) + 1] من صحيح").is_ok());
    assert!(parse("الخوارزمية اختبار(، س: صحيح)\n{\n}").is_err());
    let matrix = parse("المتحول أ: صفيفة[2، 2] من حرف\nأقرأ أ").unwrap();
    assert!(check(&matrix).is_err());
    assert_eq!(output("إذا نفي 1 =؟ 2\n{\nأكتب \"ok\"\n}"), "ok");
}

#[test]
fn local_library_overrides_a_builtin_without_importing_its_constants() {
    use potoo_jeem_interpreter::parse_with_library_loader;

    let program =
        parse_with_library_loader("أدرج \"رياضيات\"\nأكتب خاص", |name| {
            Ok((name == "رياضيات").then(|| "الثابت خاص = 7".to_owned()))
        })
        .unwrap();
    check(&program).unwrap();
    let host = TestHost::default();
    Interpreter::new(host.clone()).run(&program).unwrap();
    assert_eq!(*host.output.borrow(), "7");

    let builtin =
        parse_with_library_loader("أدرج \"رياضيات\"\nأكتب بي", |_| Ok(None)).unwrap();
    check(&builtin).unwrap();
    let host = TestHost::default();
    Interpreter::new(host.clone()).run(&builtin).unwrap();
    assert_eq!(*host.output.borrow(), "3.141593");
}

#[test]
fn recursive_local_override_is_rejected() {
    let result =
        potoo_jeem_interpreter::parse_with_library_loader("أدرج \"رياضيات\"", |_| {
            Ok(Some("أدرج \"رياضيات\"".to_owned()))
        });
    assert!(result.is_err());
}

#[test]
fn inline_conditions_handle_compound_expressions_and_else() {
    assert_eq!(output("إذا صواب أكتب 1"), "1");
    assert_eq!(output("إذا صواب و خطأ أكتب 1 وإلا أكتب 2"), "2");
    assert_eq!(
        output("إذا صواب أكتب \"قبل وإلا بعد\" وإلا أكتب 2"),
        "قبل وإلا بعد"
    );
    assert_eq!(output("المتحول س: صحيح\nإذا صواب أجعل س = 4\nأكتب س"), "4");
}
