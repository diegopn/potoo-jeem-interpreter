use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use potoo_jeem_interpreter::{Host, Interpreter, Value, check, parse};

struct CountingAllocator;

static ALLOCATED_BYTES: AtomicUsize = AtomicUsize::new(0);
static ALLOCATION_CALLS: AtomicUsize = AtomicUsize::new(0);
static OUTPUT_CALLS: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATED_BYTES.fetch_add(layout.size(), Ordering::Relaxed);
        ALLOCATION_CALLS.fetch_add(1, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        ALLOCATED_BYTES.fetch_add(layout.size(), Ordering::Relaxed);
        ALLOCATION_CALLS.fetch_add(1, Ordering::Relaxed);
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        ALLOCATED_BYTES.fetch_add(size, Ordering::Relaxed);
        ALLOCATION_CALLS.fetch_add(1, Ordering::Relaxed);
        unsafe { System.realloc(pointer, layout, size) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

struct QuietHost;

impl Host for QuietHost {
    fn input(&mut self) -> Result<String, String> {
        Err("unexpected input".into())
    }

    fn output(&mut self, _text: &str) -> Result<(), String> {
        OUTPUT_CALLS.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
}

fn reset_allocations() {
    ALLOCATED_BYTES.store(0, Ordering::Relaxed);
    ALLOCATION_CALLS.store(0, Ordering::Relaxed);
}

#[test]
fn parsing_and_runtime_avoid_repeated_line_and_loop_allocations() {
    let source = (0..10_000)
        .map(|index| format!("المتحول قيمة{index}: صحيح\n"))
        .collect::<String>();

    reset_allocations();
    let program = parse(&source).expect("declarations should parse");
    let parse_calls = ALLOCATION_CALLS.load(Ordering::Relaxed);
    assert!(
        parse_calls < 25_000,
        "parsing 10,000 declarations used {parse_calls} allocations"
    );
    drop(program);

    let iterations = 10_000;
    let source = format!(
        "المتحول عداد: صحيح\nالمتحول مجموع: صحيح\nأجعل مجموع = 0\nأكرر من عداد = 1 إلى {iterations}\n{{\nأجعل مجموع = مجموع + 1\n}}\n"
    );
    let program = parse(&source).expect("loop should parse");
    check(&program).expect("loop should pass semantic checks");
    reset_allocations();
    let execution = Interpreter::new(QuietHost)
        .run(&program)
        .expect("loop should run");
    let loop_allocations = ALLOCATED_BYTES.load(Ordering::Relaxed);
    assert_eq!(
        execution.variables.get("مجموع"),
        Some(&Value::Integer(iterations))
    );
    assert!(
        loop_allocations < 5_000,
        "the assignment loop allocated {loop_allocations} bytes"
    );

    let source =
        format!("المتحول عداد: صحيح\nأكرر من عداد = 1 إلى {iterations}\n{{\nأكتب \"x\", سطر\n}}\n");
    let program = parse(&source).expect("output loop should parse");
    check(&program).expect("output loop should pass semantic checks");
    OUTPUT_CALLS.store(0, Ordering::Relaxed);
    reset_allocations();
    Interpreter::new(QuietHost)
        .run(&program)
        .expect("output loop should run");
    let output_allocations = ALLOCATED_BYTES.load(Ordering::Relaxed);
    assert_eq!(
        OUTPUT_CALLS.load(Ordering::Relaxed),
        iterations as usize * 2
    );
    assert!(
        output_allocations < 5_000,
        "the static output loop allocated {output_allocations} bytes"
    );

    let program =
        parse("المتحول بيانات: صفيفة[300000] من صحيح\n").expect("large array should parse");
    check(&program).expect("large array should pass semantic checks");
    reset_allocations();
    let execution = Interpreter::new(QuietHost)
        .run_owned(program)
        .expect("large array should run");
    let array_allocations = ALLOCATED_BYTES.load(Ordering::Relaxed);
    assert!(execution.variables.contains_key("بيانات"));
    assert!(
        array_allocations < 28_000_000,
        "initializing a 300,000-element array allocated {array_allocations} bytes"
    );

    let measure = |source: &str| {
        let program = parse(source).expect("performance source should parse");
        check(&program).expect("performance source should pass checks");
        reset_allocations();
        Interpreter::new(QuietHost)
            .run(&program)
            .expect("performance source should run");
        ALLOCATED_BYTES.load(Ordering::Relaxed)
    };
    let array_source = |iterations| {
        format!(
            "المتحول أ: صفيفة[10000] من صحيح\nالمتحول س: صحيح\nأجعل أ[1] = 1\nأكرر {iterations} مرة\n{{\nأجعل س = أ[1]\n}}"
        )
    };
    let one = measure(&array_source(1));
    let one_calls = ALLOCATION_CALLS.load(Ordering::Relaxed);
    let many = measure(&array_source(100));
    let many_calls = ALLOCATION_CALLS.load(Ordering::Relaxed);
    assert!(
        many.saturating_sub(one) < 30_000,
        "indexed reads copied the array: {one} vs {many}"
    );
    assert!(
        many_calls.saturating_sub(one_calls) < 200,
        "indexed reads allocated a key for every lookup: {one_calls} vs {many_calls}"
    );

    let routine_source = |iterations| {
        let inactive = "أكتب \"x\"\n".repeat(200);
        format!(
            "الخوارزمية اختبار()\n{{\nإذا خطأ\n{{\n{inactive}}}\n}}\nأكرر {iterations} مرة\n{{\nاختبار()\n}}"
        )
    };
    let one = measure(&routine_source(1));
    let many = measure(&routine_source(100));
    assert!(
        many.saturating_sub(one) < 100_000,
        "calls copied inactive routine bodies: {one} vs {many}"
    );

    let constants = (0..1_000)
        .map(|index| format!("الثابت قيمة{index} = {index}\n"))
        .collect::<String>();
    reset_allocations();
    let program = parse(&constants).expect("constants should parse");
    let parse_calls = ALLOCATION_CALLS.load(Ordering::Relaxed);
    assert!(
        parse_calls < 20_000,
        "constant parsing used {parse_calls} allocations"
    );
    check(&program).expect("constants should pass checks");
}
