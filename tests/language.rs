use potoo_jeem_interpreter::parse;

#[test]
fn public_api_parses_arabic_declaration_and_output() {
    parse("المتحول قيمة: صحيح\nأجعل قيمة = 42\nأكتب قيمة, سطر")
        .expect("Arabic declaration and output form should parse");
}
