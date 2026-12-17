//! Inferring the signatures of the functions of a program of the test
//! dialect: callees first, open unknowns carried up through calls, the
//! unused-unknown check, recursion, and the entry function.

mod common;

use common::infer::{InferProgram, parse};
use kirin_ir::Function;
use kirin_test_languages::{InferCon, InferLanguage};
use kirin_types::{BaseTheory, InferError, Inference, IntKind};

type TestInference<'p> = Inference<'p, InferLanguage, IntKind, InferCon, BaseTheory>;

/// A parsed program, and inference over its one stage.
struct Fixture {
    program: InferProgram,
}

impl Fixture {
    fn new(source: &str) -> Self {
        Self {
            program: parse(source),
        }
    }

    fn inference(&self) -> TestInference<'_> {
        let stage = self.program.stage_by_name("source").expect("one stage");
        Inference::new(&self.program, stage, BaseTheory)
    }

    fn function(&self, name: &str) -> Function {
        self.program
            .lookup_function_by_name(name)
            .expect("function exists")
    }
}

/// The signature of `name`, rendered, once inferred.
fn shown(inference: &TestInference<'_>, function: Function) -> String {
    let sig = inference.signature(function).expect("inferred");
    inference.statics().display_function_sig(sig).to_string()
}

/// Infers `@f` of `source`, as the entry function if `entry`, and renders
/// its signature.
fn infer(source: &str, entry: bool) -> Result<String, InferError<IntKind>> {
    let fixture = Fixture::new(source);
    let mut inference = fixture.inference();
    let f = fixture.function("f");
    if entry {
        inference.infer_entry(f)?;
    } else {
        inference.infer(f)?;
    }
    Ok(shown(&inference, f))
}

/// The `shown` of an `Unused`, `EntryOpen` or `Undetermined` error.
fn unknown_error(err: InferError<IntKind>) -> (&'static str, String) {
    match err {
        InferError::Unused { shown, .. } => ("unused", shown),
        InferError::EntryOpen { shown, .. } => ("entry open", shown),
        InferError::Undetermined { shown, .. } => ("undetermined", shown),
        err => panic!("unexpected error {err:?}"),
    }
}

/// `pick() -> int(n)`, which leaves its local unknown to its callers.
const PICK: &str = "
stage @source fn @pick() -> _;
specialize @source fn @pick() -> _ {
  ^entry() {
    %u = unknown -> _;
    ret %u;
  }
}
";

/// `sink(int(n)) -> int(n)`, a function to pass a value to.
const SINK: &str = "
stage @source fn @sink(int(n)) -> _;
specialize @source fn @sink(int(n)) -> _ {
  ^entry(%x: int(n)) {
    ret %x;
  }
}
";

#[test]
fn a_callee_is_inferred_before_its_caller() {
    let source = "
stage @source fn @f(int(a), int(b)) -> _;
stage @source fn @g(int(a)) -> _;
specialize @source fn @f(int(a), int(b)) -> _ {
  ^entry(%x: int(a), %y: int(b)) {
    %c = constant 1 -> _;
    %s = add %x, %c -> _;
    %t = add %s, %y -> _;
    ret %t;
  }
}
specialize @source fn @g(int(a)) -> _ {
  ^entry(%x: int(a)) {
    %c = constant 2 -> _;
    %r = call @f(%x, %c) -> _;
    ret %r;
  }
}
";
    let fixture = Fixture::new(source);
    let mut inference = fixture.inference();
    let (f, g) = (fixture.function("f"), fixture.function("g"));
    inference.infer(g).expect("infers");
    assert_eq!(
        shown(&inference, f),
        "∀a0: int, a1: int. [int(a0), int(a1)] ⇒ [int(add(add(a0, Index(IntKindT(1))), a1))]"
    );
    assert_eq!(
        shown(&inference, g),
        "∀a0: int. [int(a0)] ⇒ \
         [int(add(add(a0, Index(IntKindT(1))), Index(IntKindT(2))))]"
    );
}

#[test]
fn a_callees_guard_becomes_its_callers() {
    let source = "
stage @source fn @p(int(n)) -> _;
stage @source fn @f(int(a)) -> _;
specialize @source fn @p(int(n)) -> _ {
  ^entry(%x: int(n)) {
    %z = pred %x -> _;
    ret %z;
  }
}
specialize @source fn @f(int(a)) -> _ {
  ^entry(%x: int(a)) {
    %r = call @p(%x) -> _;
    ret %r;
  }
}
";
    assert_eq!(
        infer(source, false).unwrap(),
        "∀a0: int. ge(a0, Index(IntKindT(1))) ⊃ [int(a0)] ⇒ \
         [int(sub(a0, Index(IntKindT(1))))]"
    );
}

#[test]
fn an_open_unknown_is_carried_up_through_a_call() {
    let source = format!(
        "{PICK}
stage @source fn @f() -> _;
specialize @source fn @f() -> _ {{
  ^entry() {{
    %r = call @pick() -> _;
    ret %r;
  }}
}}
"
    );
    assert_eq!(
        infer(&source, false).unwrap(),
        "∀a0: int. [; int(a0)] ⇒ [int(a0)]"
    );
}

#[test]
fn an_open_unknown_is_carried_up_again() {
    let source = format!(
        "{PICK}
stage @source fn @p() -> _;
stage @source fn @f() -> _;
specialize @source fn @p() -> _ {{
  ^entry() {{
    %r = call @pick() -> _;
    ret %r;
  }}
}}
specialize @source fn @f() -> _ {{
  ^entry() {{
    %r = call @p() -> _;
    ret %r;
  }}
}}
"
    );
    let fixture = Fixture::new(&source);
    let mut inference = fixture.inference();
    inference.infer(fixture.function("f")).expect("infers");
    for name in ["pick", "p", "f"] {
        assert_eq!(
            shown(&inference, fixture.function(name)),
            "∀a0: int. [; int(a0)] ⇒ [int(a0)]",
            "{name}"
        );
    }
}

#[test]
fn a_caller_determines_its_callees_implicit() {
    let source = format!(
        "{PICK}
stage @source fn @f(int(a)) -> _;
specialize @source fn @f(int(a)) -> _ {{
  ^entry(%x: int(a)) {{
    %r = call @pick() -> _;
    same %r, %x;
    ret %r;
  }}
}}
"
    );
    assert_eq!(
        infer(&source, false).unwrap(),
        "∀a0: int. [int(a0)] ⇒ [int(a0)]"
    );
}

#[test]
fn a_static_only_statement_keeps_nothing_alive() {
    // the `ge` only computes the `require`'s condition, so it does not run
    let source = "
stage @source fn @f(int(a)) -> _;
specialize @source fn @f(int(a)) -> _ {
  ^entry(%x: int(a)) {
    %u = unknown -> _;
    %c = constant 0 -> _;
    %b = ge %u, %c -> _;
    require %b;
    ret %x;
  }
}
";
    assert_eq!(
        unknown_error(infer(source, false).unwrap_err()),
        ("unused", "%u.0".into())
    );
}

#[test]
fn an_equation_between_unknowns_is_not_a_use() {
    // `same` binds `%v`'s index to `%u`'s, which stays open, but `same` is
    // static-only, so nothing that runs uses it
    let source = "
stage @source fn @f(int(a)) -> _;
specialize @source fn @f(int(a)) -> _ {
  ^entry(%x: int(a)) {
    %u = unknown -> _;
    %v = unknown -> _;
    same %u, %v;
    ret %x;
  }
}
";
    assert_eq!(
        unknown_error(infer(source, false).unwrap_err()),
        ("unused", "%u.0".into())
    );
}

#[test]
fn a_value_nothing_uses_is_not_a_use() {
    let source = "
stage @source fn @f(int(a)) -> _;
specialize @source fn @f(int(a)) -> _ {
  ^entry(%x: int(a)) {
    %u = unknown -> _;
    %one = constant 1 -> _;
    %z = add %u, %one -> _;
    ret %x;
  }
}
";
    assert_eq!(
        unknown_error(infer(source, false).unwrap_err()),
        ("unused", "%u.0".into())
    );
}

#[test]
fn an_operand_of_a_call_is_a_use() {
    // the call is impure, so it runs though its result is unused
    let source = format!(
        "{SINK}
stage @source fn @f(int(a)) -> _;
specialize @source fn @f(int(a)) -> _ {{
  ^entry(%x: int(a)) {{
    %u = unknown -> _;
    %r = call @sink(%u) -> _;
    ret %x;
  }}
}}
"
    );
    assert_eq!(
        infer(&source, false).unwrap(),
        "∀a0: int, a1: int. [int(a0); int(a1)] ⇒ [int(a0)]"
    );
}

#[test]
fn a_statement_that_runs_needs_its_operands_producers() {
    let source = format!(
        "{SINK}
stage @source fn @f(int(a)) -> _;
specialize @source fn @f(int(a)) -> _ {{
  ^entry(%x: int(a)) {{
    %u = unknown -> _;
    %one = constant 1 -> _;
    %z = add %u, %one -> _;
    %r = call @sink(%z) -> _;
    ret %x;
  }}
}}
"
    );
    assert_eq!(
        infer(&source, false).unwrap(),
        "∀a0: int, a1: int. [int(a0); int(a1)] ⇒ [int(a0)]"
    );
}

#[test]
fn an_objective_is_a_use() {
    let source = "
stage @source fn @f(int(a)) -> _;
specialize @source fn @f(int(a)) -> _ {
  ^entry(%x: int(a)) {
    %u = unknown -> _;
    minimize %u;
    ret %x;
  }
}
";
    assert_eq!(
        infer(source, false).unwrap(),
        "∀a0: int, a1: int. minimize(a1) ⊃ [int(a0); int(a1)] ⇒ [int(a0)]"
    );
}

#[test]
fn a_function_calling_itself_is_recursive() {
    let source = "
stage @source fn @f(int(a)) -> _;
specialize @source fn @f(int(a)) -> _ {
  ^entry(%x: int(a)) {
    %r = call @f(%x) -> _;
    ret %r;
  }
}
";
    let fixture = Fixture::new(source);
    let f = fixture.function("f");
    let err = fixture.inference().infer(f).unwrap_err();
    assert_eq!(err, InferError::Recursive { cycle: vec![f] });
}

#[test]
fn functions_calling_each_other_are_recursive() {
    let source = "
stage @source fn @f(int(a)) -> _;
stage @source fn @g(int(a)) -> _;
specialize @source fn @f(int(a)) -> _ {
  ^entry(%x: int(a)) {
    %r = call @g(%x) -> _;
    ret %r;
  }
}
specialize @source fn @g(int(a)) -> _ {
  ^entry(%x: int(a)) {
    %r = call @f(%x) -> _;
    ret %r;
  }
}
";
    let fixture = Fixture::new(source);
    let (f, g) = (fixture.function("f"), fixture.function("g"));
    let err = fixture.inference().infer(f).unwrap_err();
    assert_eq!(err, InferError::Recursive { cycle: vec![f, g] });
}

#[test]
fn the_entry_functions_residue_is_a_check() {
    let source = "
stage @source fn @f(int(a)) -> _;
specialize @source fn @f(int(a)) -> _ {
  ^entry(%x: int(a)) {
    %z = pred %x -> _;
    ret %z;
  }
}
";
    let fixture = Fixture::new(source);
    let mut inference = fixture.inference();
    let f = fixture.function("f");
    inference.infer_entry(f).expect("infers");
    assert_eq!(
        shown(&inference, f),
        "∀a0: int. [int(a0)] ⇒ [int(sub(a0, Index(IntKindT(1))))]"
    );
    let checks = &inference.inferred(f).expect("inferred").simplified.checks;
    let checks: Vec<String> = checks
        .iter()
        .map(|check| inference.statics().display(check.prop, 0).to_string())
        .collect();
    assert_eq!(checks, ["ge(a, Index(IntKindT(1)))"]);
}

#[test]
fn an_open_unknown_in_the_entry_function_is_an_error() {
    let source = "
stage @source fn @f() -> _;
specialize @source fn @f() -> _ {
  ^entry() {
    %u = unknown -> _;
    ret %u;
  }
}
";
    assert_eq!(
        unknown_error(infer(source, true).unwrap_err()),
        ("entry open", "%u.0".into())
    );
}

#[test]
fn simplifications_errors_come_through() {
    let source = "
stage @source fn @f(int(a)) -> _;
specialize @source fn @f(int(a)) -> _ {
  ^entry(%x: int(a)) {
    %c = constant 10 -> int(add(a, k));
    ret %c;
  }
}
";
    assert_eq!(
        unknown_error(infer(source, false).unwrap_err()),
        ("undetermined", "k".into())
    );
}
