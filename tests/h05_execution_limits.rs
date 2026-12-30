use potoo_jeem_interpreter::{Host, Interpreter, check, parse};

struct QuietHost;

impl Host for QuietHost {
    fn input(&mut self) -> Result<String, String> {
        Err("unexpected input".into())
    }

    fn output(&mut self, _: &str) -> Result<(), String> {
        Ok(())
    }
}

fn run(source: &str, limit: u64) -> Result<u64, String> {
    let program = parse(source).map_err(|errors| format!("{errors:?}"))?;
    check(&program).map_err(|errors| format!("{errors:?}"))?;
    Interpreter::new(QuietHost)
        .with_step_limit(limit)
        .run(&program)
        .map(|execution| execution.executed_steps)
        .map_err(|error| error.to_string())
}

#[test]
fn step_limit_covers_empty_loops_and_final_condition_checks() {
    let while_loop = "أكرر طالما خطأ\n{\n}\n";
    assert_eq!(run(while_loop, 2).unwrap(), 2);
    assert!(
        run(while_loop, 1)
            .unwrap_err()
            .contains("execution step limit exceeded")
    );

    let counted_loop = "أكرر 3 مرة\n{\n}\n";
    assert_eq!(run(counted_loop, 4).unwrap(), 4);
    assert!(
        run(counted_loop, 3)
            .unwrap_err()
            .contains("execution step limit exceeded")
    );

    let infinite_loop = "أكرر طالما صواب\n{\n}\n";
    assert!(
        run(infinite_loop, 10)
            .unwrap_err()
            .contains("execution step limit exceeded")
    );
}

#[test]
fn deep_expressions_and_blocks_report_diagnostics() {
    for expression in [
        format!("{}1{}", "(".repeat(1000), ")".repeat(1000)),
        format!("{}1{}", "صحيح(".repeat(1000), ")".repeat(1000)),
        format!("{}1{}", "أ[".repeat(1000), "]".repeat(1000)),
        format!("{}1", "1 + ".repeat(1000)),
    ] {
        let errors = parse(&format!("أكتب {expression}")).unwrap_err();
        assert!(
            errors[0]
                .message
                .contains("expression nesting limit exceeded")
        );
    }

    let source = format!(
        "{}أكتب 1\n{}",
        "إذا صواب\n{\n".repeat(1000),
        "}\n".repeat(1000)
    );
    let errors = parse(&source).unwrap_err();
    assert!(errors[0].message.contains("block nesting limit exceeded"));
}

#[test]
fn recursive_routines_and_mixed_nesting_stop_before_stack_overflow() {
    for source in [
        "الخوارزمية اختبار()\n{\nاختبار()\n}\nاختبار()\n".to_owned(),
        "التابع اختبار() -> صحيح\n{\nأرجع اختبار()\n}\nأكتب اختبار()\n".to_owned(),
        format!(
            "الخوارزمية اختبار()\n{{\n{}اختبار()\n{}}}\nاختبار()\n",
            "إذا صواب\n{\n".repeat(8),
            "}\n".repeat(8)
        ),
    ] {
        assert!(
            run(&source, 10_000)
                .unwrap_err()
                .contains("execution nesting limit exceeded")
        );
    }

    let source = format!(
        "{}أكتب {}1{}\n{}",
        "إذا صواب\n{\n".repeat(6),
        "صحيح(".repeat(12),
        ")".repeat(12),
        "}\n".repeat(6)
    );
    assert!(run(&source, 100).is_ok());
}

#[test]
fn conservative_limits_work_on_a_small_thread_stack() {
    std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(|| {
            for blocks in [0, 4, 8, 12, 15] {
                let depth = 31 - 2 * blocks;
                let source = format!(
                    "{}أكتب {}1{}\n{}",
                    "إذا صواب\n{\n".repeat(blocks),
                    "صحيح(".repeat(depth),
                    ")".repeat(depth),
                    "}\n".repeat(blocks),
                );
                if let Err(error) = run(&source, 1000) {
                    assert!(
                        error.contains("execution nesting limit exceeded"),
                        "{error}"
                    );
                }
            }
            let source = "التابع اختبار() -> صحيح\n{\nأرجع اختبار()\n}\nأكتب اختبار()\n";
            assert!(
                run(source, 10_000)
                    .unwrap_err()
                    .contains("execution nesting limit exceeded")
            );
        })
        .unwrap()
        .join()
        .unwrap();
}
