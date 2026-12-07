use potoo_jeem_interpreter::{Host, Interpreter, check, parse};

struct QuietHost;

impl Host for QuietHost {
    fn input(&mut self) -> Result<String, String> {
        Err("unexpected input".into())
    }

    fn output(&mut self, _text: &str) -> Result<(), String> {
        Ok(())
    }
}

#[test]
fn public_api_parses_arabic_declaration_and_output() {
    parse("المتحول قيمة: صحيح\nأجعل قيمة = 42\nأكتب قيمة, سطر")
        .expect("Arabic declaration and output form should parse");
}

#[test]
fn source_expansion_still_handles_comments_and_identifier_substitutions() {
    let source = "*( block\ncomment )*\n!! comment\nبدل اكتب بـ \"أكتب\"\nالمتحول قيمة: صحيح\nأجعل قيمة = 42\nاكتب \"!!\", قيمة, سطر\n";
    let program = parse(source).expect("comments and substitutions should parse");
    check(&program).expect("expanded program should pass semantic checks");
}

#[test]
fn owned_execution_matches_borrowed_execution_for_arrays_and_scalars() {
    let program = parse("المتحول قيمة: صحيح\nالمتحول بيانات: صفيفة[3] من صحيح\nأجعل قيمة = 42\n")
        .expect("program should parse");
    check(&program).expect("program should pass semantic checks");

    let borrowed = Interpreter::new(QuietHost)
        .run(&program)
        .expect("borrowed execution should run");
    let owned = Interpreter::new(QuietHost)
        .run_owned(program)
        .expect("owned execution should run");

    assert_eq!(borrowed.executed_steps, owned.executed_steps);
    assert_eq!(borrowed.variables, owned.variables);
}
