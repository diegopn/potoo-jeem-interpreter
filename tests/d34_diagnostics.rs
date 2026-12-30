use potoo_jeem_interpreter::{Host, Interpreter, Span, check, parse, parse_with_library_loader};

struct QuietHost;

impl Host for QuietHost {
    fn input(&mut self) -> Result<String, String> {
        Ok(String::new())
    }
    fn output(&mut self, _: &str) -> Result<(), String> {
        Ok(())
    }
}

fn column(prefix: &str) -> usize {
    prefix.chars().count() + 1
}

#[test]
fn nested_includes_report_the_original_file_and_line() {
    let program = parse_with_library_loader("أدرج \"outer\"\nأكتب بعد", |name| {
        Ok(match name {
            "outer" => Some("!! outer\nأدرج \"inner\"\n".to_owned()),
            "inner" => Some("!! inner\nأكتب \"ع\"، مفقود\n".to_owned()),
            _ => None,
        })
    })
    .unwrap();
    let errors = check(&program).unwrap_err();
    let inner = errors
        .iter()
        .find(|error| error.source.as_deref() == Some("inner.jeem"))
        .unwrap();
    assert_eq!(
        inner.span,
        Span {
            line: 2,
            column: column("أكتب \"ع\"، ")
        }
    );
    assert!(inner.to_string().starts_with("inner.jeem:2:"));
    let root = errors.iter().find(|error| error.source.is_none()).unwrap();
    assert_eq!(
        root.span,
        Span {
            line: 2,
            column: column("أكتب ")
        }
    );
}

#[test]
fn parse_errors_in_nested_includes_keep_their_origin() {
    let errors = parse_with_library_loader("أدرج \"outer\"", |name| {
        Ok(match name {
            "outer" => Some("أدرج \"inner\"".to_owned()),
            "inner" => Some("!! تعليق\n  المتحول س: مجهول".to_owned()),
            _ => None,
        })
    })
    .unwrap_err();
    assert_eq!(errors[0].source.as_deref(), Some("inner.jeem"));
    assert_eq!(
        errors[0].span,
        Span {
            line: 2,
            column: column("  المتحول س: ")
        }
    );
}

#[test]
fn expansion_errors_keep_the_including_file() {
    let errors = parse_with_library_loader("أدرج \"outer\"", |name| {
        Ok((name == "outer").then(|| "!! تعليق\n  أدرج \"missing\"".to_owned()))
    })
    .unwrap_err();
    assert_eq!(errors[0].source.as_deref(), Some("outer.jeem"));
    assert_eq!(errors[0].span, Span { line: 2, column: 3 });
}

#[test]
fn runtime_errors_keep_the_included_source() {
    let program = parse_with_library_loader("أدرج \"outer\"", |name| {
        Ok((name == "outer").then(|| "!! تعليق\nأكتب 1 ÷ 0".to_owned()))
    })
    .unwrap();
    check(&program).unwrap();
    let error = Interpreter::new(QuietHost).run(&program).unwrap_err();
    assert_eq!(error.source.as_deref(), Some("outer.jeem"));
    assert_eq!(
        error.span,
        Span {
            line: 2,
            column: column("أكتب ")
        }
    );
}

#[test]
fn comments_and_substitutions_preserve_unicode_columns() {
    let source = "بدل اطبع بـ \"أكتب\"\n*( تعليق عربي )* اطبع \"ع\"، مفقود";
    let errors = check(&parse(source).unwrap()).unwrap_err();
    assert_eq!(
        errors[0].span,
        Span {
            line: 2,
            column: column("*( تعليق عربي )* اطبع \"ع\"، ")
        }
    );
    let errors = parse("  *( عربي )* المتحول س: مجهول").unwrap_err();
    assert_eq!(
        errors[0].span,
        Span {
            line: 1,
            column: column("  *( عربي )* المتحول س: ")
        }
    );
    let errors = parse("  *( عربي").unwrap_err();
    assert_eq!(errors[0].span, Span { line: 1, column: 3 });
}

#[test]
fn source_order_still_uses_expanded_order() {
    let program = parse_with_library_loader("أدرج \"defs\"\nأكتب ثابت", |name| {
        Ok((name == "defs").then(|| "!! تعريفات\nالثابت ثابت = 7".to_owned()))
    })
    .unwrap();
    check(&program).unwrap();
    let program = parse_with_library_loader("أكتب ثابت\nأدرج \"defs\"", |name| {
        Ok((name == "defs").then(|| "الثابت ثابت = 7".to_owned()))
    })
    .unwrap();
    let errors = check(&program).unwrap_err();
    assert_eq!(
        errors[0].span,
        Span {
            line: 1,
            column: column("أكتب ")
        }
    );
    assert!(errors[0].source.is_none());
}

#[test]
fn header_errors_point_to_the_invalid_part() {
    let errors = parse("التابع اختبار() nonsense -> صحيح\n{\n}").unwrap_err();
    assert_eq!(
        errors[0].span,
        Span {
            line: 1,
            column: column("التابع اختبار() ")
        }
    );
    let errors = parse("المتحول س: صفيفة[0] من صحيح").unwrap_err();
    assert_eq!(
        errors[0].span,
        Span {
            line: 1,
            column: column("المتحول س: صفيفة[")
        }
    );
}
