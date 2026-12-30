use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use potoo_jeem_interpreter::{
    DrawingCommand, FileHandle, FileMode, Host, Interpreter, Point, Rgb, check, parse,
};

#[derive(Default)]
struct State {
    output: String,
    commands: Vec<DrawingCommand>,
    file_values: VecDeque<String>,
    file_events: Vec<String>,
}

struct TestHost(Rc<RefCell<State>>);

impl Host for TestHost {
    fn input(&mut self) -> Result<String, String> {
        Err("unexpected input".into())
    }

    fn output(&mut self, text: &str) -> Result<(), String> {
        self.0.borrow_mut().output.push_str(text);
        Ok(())
    }

    fn draw_command(&mut self, command: DrawingCommand) -> Result<(), String> {
        self.0.borrow_mut().commands.push(command);
        Ok(())
    }

    fn drawing_bounds(&mut self) -> Result<(i64, i64), String> {
        Ok((640, 480))
    }

    fn open_file(&mut self, path: &str, mode: FileMode) -> Result<FileHandle, String> {
        self.0
            .borrow_mut()
            .file_events
            .push(format!("open {path} {mode:?}"));
        Ok(1)
    }

    fn read_file_value(&mut self, _: FileHandle) -> Result<String, String> {
        self.0.borrow_mut().file_events.push("read".into());
        self.0
            .borrow_mut()
            .file_values
            .pop_front()
            .ok_or("end of palette".into())
    }

    fn close_file(&mut self, _: FileHandle) -> Result<(), String> {
        self.0.borrow_mut().file_events.push("close".into());
        Ok(())
    }
}

fn run(source: &str, state: &Rc<RefCell<State>>) -> Result<(), String> {
    let program = parse(source).map_err(|errors| format!("{errors:?}"))?;
    check(&program).map_err(|errors| format!("{errors:?}"))?;
    Interpreter::new(TestHost(Rc::clone(state)))
        .run(&program)
        .map_err(|error| error.to_string())?;
    Ok(())
}

fn real_result(expression: &str) -> f64 {
    let state = Rc::new(RefCell::new(State::default()));
    run(&format!("أدرج \"رياضيات\"\nأكتب {expression}"), &state).unwrap();
    let result = state.borrow().output.parse().unwrap();
    result
}

#[test]
fn math_constants_and_singularities_follow_the_published_library() {
    let largest = 1.7_f64.powi(308);
    assert_eq!(real_result("أكبر_عدد_حقيقي"), largest);
    assert_eq!(real_result("أصغر_عدد_حقيقي"), 1.7_f64.powi(-308));
    for expression in ["تظل(0)", "تظل(0.000001)", "ظل(1.570796)", "ظل(1.570797)"] {
        assert_eq!(real_result(expression), largest, "{expression}");
    }
    assert!(real_result("تظل(0.000002)") > 100_000.0);
    assert!(real_result("ظل(1.57079)") > 100_000.0);
    assert!(real_result("ظل(1.5708)") < -100_000.0);
}

#[test]
fn color_selection_sends_low_bits_to_stroke_and_fill() {
    for index in 0..16 {
        let state = Rc::new(RefCell::new(State::default()));
        run(&format!("أدرج \"ألوان\"\nأنتقي_اللون({index})"), &state).unwrap();
        let color = Rgb {
            red: (index & 1) as f64 * 100.0,
            green: ((index >> 1) & 1) as f64 * 100.0,
            blue: ((index >> 2) & 1) as f64 * 100.0,
        };
        assert_eq!(
            state.borrow().commands,
            [
                DrawingCommand::SetStrokeColor(color),
                DrawingCommand::SetFillColor(color)
            ]
        );
    }
    let state = Rc::new(RefCell::new(State::default()));
    assert!(run("أدرج \"ألوان\"\nأنتقي_اللون(-1)", &state).is_err());
    assert!(state.borrow().commands.is_empty());
}

#[test]
fn bounds_points_labels_and_complex_lines_reach_the_host() {
    let state = Rc::new(RefCell::new(State::default()));
    run(
        "أدرج \"الأعداد العقدية\"\nالمتحول ع: عقدي\nأجعل_عقدي(ع، 3، 4)\nأكتب حدس، \" / \"، حدع\nأرسم النقطة (10، 20)\nأنقش عند (30، 40) \"a\"\nأنقش \"b\"\nأرسم_عقدي(ع)",
        &state,
    ).unwrap();
    let state = state.borrow();
    assert_eq!(state.output, "640 / 480");
    assert_eq!(
        state.commands,
        [
            DrawingCommand::Point(Point { x: 10.0, y: 20.0 }),
            DrawingCommand::Label {
                position: Some(Point { x: 30.0, y: 40.0 }),
                values: vec!["a".into()]
            },
            DrawingCommand::Label {
                position: None,
                values: vec!["b".into()]
            },
            DrawingCommand::Line(vec![
                Point { x: 320.0, y: 240.0 },
                Point { x: 323.0, y: 244.0 }
            ]),
        ]
    );
}

#[test]
fn palette_loading_checks_shape_and_closes_on_failure() {
    let state = Rc::new(RefCell::new(State {
        file_values: ["2", "100", "0", "0", "0", "100", "0"]
            .map(String::from)
            .into(),
        ..State::default()
    }));
    run(
        "أدرج \"ألوان\"\nالمتحول ل: لوحة_ألوان\nأكتب أقرأ_لوحة_ألوان(ل، \"palette\")، \" / \"، ل[1].ح، \" / \"، ل[2].خ",
        &state,
    ).unwrap();
    assert_eq!(state.borrow().output, "2 / 100 / 100");
    assert_eq!(
        state.borrow().file_events,
        [
            "open palette Read",
            "read",
            "read",
            "read",
            "read",
            "read",
            "read",
            "read",
            "close"
        ]
    );

    let state = Rc::new(RefCell::new(State {
        file_values: ["1", "100"].map(String::from).into(),
        ..State::default()
    }));
    assert!(
        run(
            "أدرج \"ألوان\"\nالمتحول ل: لوحة_ألوان\nأقرأ_لوحة_ألوان(ل، \"palette\")",
            &state,
        )
        .is_err()
    );
    assert_eq!(
        state.borrow().file_events,
        ["open palette Read", "read", "read", "read", "close"]
    );

    let state = Rc::new(RefCell::new(State::default()));
    assert!(
        run(
            "أدرج \"ألوان\"\nالمتحول ل: صفيفة[2][2] من لون\nأقرأ_لوحة_ألوان(ل، \"palette\")",
            &state,
        )
        .is_err()
    );
    assert!(state.borrow().file_events.is_empty());
}
