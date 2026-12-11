//! Generalizing simplified typings of single-block functions of the test
//! dialect into function signatures.

mod common;

use common::infer::{InferStatics, elaborate};
use kirin_types::{BaseTheory, FunctionSig, IntSort};

/// Elaborates, simplifies with [`BaseTheory`] and generalizes `@f` of
/// `source`, as the entry function if `runtime`.
fn generalize(source: &str, runtime: bool) -> (FunctionSig<IntSort>, InferStatics) {
    let mut statics = InferStatics::default();
    let typing = elaborate(source, "f", &mut statics, vec![], runtime).expect("elaborates");
    let simplified = typing
        .simplify(&mut statics, &BaseTheory)
        .expect("simplifies");
    let sig = typing
        .generalize(&simplified, &mut statics)
        .expect("generalizes");
    (sig, statics)
}

/// The signature of `@f` of `source`, rendered.
fn render(source: &str) -> String {
    let (sig, statics) = generalize(source, false);
    statics.display_function_sig(&sig).to_string()
}

#[test]
fn a_function_is_polymorphic_in_its_parameters_indices() {
    let source = "
stage @source fn @f(int(a), int(b)) -> _;
specialize @source fn @f(int(a), int(b)) -> _ {
  ^entry(%x: int(a), %y: int(b)) {
    %c = constant 1 -> _;
    %s = add %x, %c -> _;
    %t = add %s, %y -> _;
    ret %t;
  }
}
";
    assert_eq!(
        render(source),
        "∀a0: int, a1: int. [int(a0), int(a1)] ⇒ [int(add(add(a0, Index(IntSortT(1))), a1))]"
    );
}

#[test]
fn an_equation_between_interface_indices_is_a_guard() {
    let source = "
stage @source fn @f(int(a), int(b)) -> _;
specialize @source fn @f(int(a), int(b)) -> _ {
  ^entry(%x: int(a), %y: int(b)) {
    same %x, %y;
    ret %x;
  }
}
";
    assert_eq!(
        render(source),
        "∀a0: int, a1: int. eq(a1, a0) ⊃ [int(a0), int(a1)] ⇒ [int(a0)]"
    );
}

#[test]
fn a_primitives_guard_is_a_guard() {
    let source = "
stage @source fn @f(int(a)) -> _;
specialize @source fn @f(int(a)) -> _ {
  ^entry(%x: int(a)) {
    %z = pred %x -> _;
    ret %z;
  }
}
";
    assert_eq!(
        render(source),
        "∀a0: int. ge(a0, Index(IntSortT(1))) ⊃ [int(a0)] ⇒ [int(sub(a0, Index(IntSortT(1))))]"
    );
}

#[test]
fn an_open_unknown_is_an_implicit_quantifier() {
    let source = "
stage @source fn @f() -> _;
specialize @source fn @f() -> _ {
  ^entry() {
    %u = unknown -> _;
    ret %u;
  }
}
";
    let (sig, statics) = generalize(source, false);
    assert_eq!(
        statics.display_function_sig(&sig).to_string(),
        "∀a0: int. [; int(a0)] ⇒ [int(a0)]"
    );
    assert_eq!(sig.implicit.len(), 1);
    assert_eq!(sig.implicit[0].quantifier, 0);
    // callers write no argument for it: only the realized function has one
    assert!(sig.sig.args.is_empty());
    assert_eq!(sig.realized_args(), vec![sig.implicit[0].ty]);
}

#[test]
fn implicit_quantifiers_come_after_the_parameters_indices() {
    let source = "
stage @source fn @f(int(a)) -> _;
specialize @source fn @f(int(a)) -> _ {
  ^entry(%x: int(a)) {
    %u = unknown -> _;
    %s = add %u, %x -> _;
    ret %s;
  }
}
";
    let (sig, statics) = generalize(source, false);
    assert_eq!(
        statics.display_function_sig(&sig).to_string(),
        "∀a0: int, a1: int. [int(a0); int(a1)] ⇒ [int(add(a1, a0))]"
    );
    assert_eq!(sig.implicit[0].quantifier, 1);
}

#[test]
fn an_objective_is_a_guard() {
    let source = "
stage @source fn @f() -> _;
specialize @source fn @f() -> _ {
  ^entry() {
    %u = unknown -> _;
    minimize %u;
    ret %u;
  }
}
";
    assert_eq!(
        render(source),
        "∀a0: int. minimize(a0) ⊃ [; int(a0)] ⇒ [int(a0)]"
    );
}

#[test]
fn a_determined_unknown_is_no_quantifier() {
    let source = "
stage @source fn @f(int(a)) -> _;
specialize @source fn @f(int(a)) -> _ {
  ^entry(%x: int(a)) {
    %u = unknown -> _;
    same %u, %x;
    ret %u;
  }
}
";
    assert_eq!(render(source), "∀a0: int. [int(a0)] ⇒ [int(a0)]");
}

#[test]
fn the_entry_functions_checks_are_not_in_its_signature() {
    let source = "
stage @source fn @f(int(a)) -> _;
specialize @source fn @f(int(a)) -> _ {
  ^entry(%x: int(a)) {
    %z = pred %x -> _;
    ret %z;
  }
}
";
    let (sig, statics) = generalize(source, true);
    assert_eq!(
        statics.display_function_sig(&sig).to_string(),
        "∀a0: int. [int(a0)] ⇒ [int(sub(a0, Index(IntSortT(1))))]"
    );
}
