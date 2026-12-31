use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static COUNTS: Cell<Option<(usize, usize)>> = const { Cell::new(None) };
}
struct CountingAllocator;
fn record(size: usize) {
    let _ = COUNTS.try_with(|counts| {
        if let Some((calls, bytes)) = counts.get() {
            counts.set(Some((calls + 1, bytes + size)));
        }
    });
}
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record(layout.size());
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record(layout.size());
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        record(size);
        unsafe { System.realloc(pointer, layout, size) }
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) }
    }
}
#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;
fn measure<T>(work: impl FnOnce() -> T) -> (T, (usize, usize)) {
    COUNTS.with(|counts| counts.set(Some((0, 0))));
    let value = work();
    let counts = COUNTS.with(|counts| counts.replace(None).unwrap());
    (value, counts)
}

use potoo_jeem_interpreter::{Host, Interpreter, Value, check, parse};
struct QuietHost;
impl Host for QuietHost {
    fn input(&mut self) -> Result<String, String> {
        Err("unexpected input".into())
    }
    fn output(&mut self, _: &str) -> Result<(), String> {
        Ok(())
    }
}
#[test]
fn repeated_word_length_does_not_copy_array_storage() {
    let run = |iterations| {
        let source = format!(
            "أدرج \"حروف\"\nالمتحول ت: صفيفة[10000] من حرف\nالمتحول س: صحيح\nأنسخ_كلمة(\"abc\"، ت)\nأكرر {iterations} مرة\n{{\nأجعل س = طول_الكلمة(ت)\n}}\n"
        );
        let program = parse(&source).unwrap();
        check(&program).unwrap();
        let (execution, counts) = measure(|| Interpreter::new(QuietHost).run(&program));
        assert_eq!(
            execution.unwrap().variables.get("س"),
            Some(&Value::Integer(3))
        );
        counts
    };
    let one = run(1);
    let many = run(100);
    eprintln!("Jeem word length: 1={one:?}, 100={many:?}");
    assert!(
        many.1.saturating_sub(one.1) < 100_000,
        "array storage was copied: {one:?} vs {many:?}"
    );
}

#[test]
fn borrowed_word_length_counts_unicode_and_rejects_uninitialized_cells() {
    let source = "أدرج \"حروف\"\nالمتحول ت: صفيفة[4] من حرف\nالمتحول س: صحيح\nأنسخ_كلمة(\"é🙂\"، ت)\nأجعل س = طول_الكلمة(ت)";
    let program = parse(source).unwrap();
    check(&program).unwrap();
    let result = Interpreter::new(QuietHost).run(&program).unwrap();
    assert_eq!(result.variables.get("س"), Some(&Value::Integer(2)));
    let program = parse("أدرج \"حروف\"\nالمتحول ت: صفيفة[4] من حرف\nأكتب طول_الكلمة(ت)").unwrap();
    assert!(Interpreter::new(QuietHost).run(&program).is_err());
}
