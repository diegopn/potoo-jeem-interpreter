//! Interpreter for the source-attested subset of the historical Jeem language.

mod implementation {
    use std::cell::RefCell;
    use std::collections::{HashMap, HashSet};
    use std::fmt;
    use std::rc::Rc;

    include!("implementation/model.rs");
    include!("implementation/syntax/parser.rs");
    include!("implementation/analysis.rs");
    include!("implementation/runtime.rs");
}

pub use implementation::*;
