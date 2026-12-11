//! Elaborating single-block functions of the test dialect into their
//! typings.

use std::collections::HashMap;

use kirin_chumsky::ParseProgramText;
use kirin_ir::{Function, GetInfo, Program, StageInfo, Symbol};
use kirin_test_languages::{InferCon, InferLanguage, InferTypeCon};
use kirin_types::{
    BaseSort, FunctionSig, FunctionTyping, Implicit, InferError, IntSort, SigContext, Sort,
    StaticTerm, StaticTermId, Statics, TypeSig,
};

type InferProgram = Program<StageInfo<InferLanguage>>;
type InferStatics = Statics<IntSort, InferCon>;

/// The functions whose signatures a test supplies, by name.
type Known = Vec<(&'static str, FunctionSig<IntSort>)>;

/// Elaborates the function `name` of `source`, given the signatures of the
/// functions it calls, with its parameters' indices `Runtime` if `runtime`.
fn elaborate(
    source: &str,
    name: &str,
    statics: &mut InferStatics,
    known: Known,
    runtime: bool,
) -> Result<FunctionTyping, InferError<IntSort>> {
    let mut program = InferProgram::new();
    program.parse(source).expect("program parses");
    let stage_id = program.stage_by_name("source").expect("one stage");
    let stage = program.stage(stage_id).expect("stage info");

    let lookup = |name: &str| -> Function {
        program
            .lookup_function_by_name(name)
            .expect("function exists")
    };
    let signatures: HashMap<_, _> = known
        .into_iter()
        .map(|(name, sig)| (lookup(name), sig))
        .collect();
    let resolve = |symbol: Symbol| program.resolve_function(stage, symbol);

    let specialization = program
        .unique_live_specialization::<InferLanguage>(lookup(name), stage_id)
        .expect("one live specialization");
    let function = *specialization.expect_info(stage).definition();
    FunctionTyping::elaborate(
        &mut SigContext::new(statics, &signatures, &resolve),
        stage,
        function,
        runtime,
    )
}

/// Elaborates and renders the function `name` of `source`.
fn render(source: &str, name: &str, known: Known) -> String {
    let mut statics = Statics::default();
    let typing = elaborate(source, name, &mut statics, known, false).expect("elaborates");
    typing.display(&statics).to_string()
}

fn int() -> Sort<IntSort> {
    Sort::Base(BaseSort::Index(IntSort))
}

fn con(statics: &mut InferStatics, con: InferTypeCon, args: Vec<StaticTermId>) -> StaticTermId {
    statics.alloc(StaticTerm::Constructor(con.into(), args))
}

/// A signature with no guards, existentials or asserts.
fn plain(
    quantifiers: Vec<Sort<IntSort>>,
    args: Vec<StaticTermId>,
    results: Vec<StaticTermId>,
) -> TypeSig<IntSort> {
    TypeSig {
        quantifiers,
        guards: vec![],
        args,
        existentials: vec![],
        asserts: vec![],
        results,
    }
}

#[test]
fn a_straight_line_function_equates_each_operand_with_its_argument_entry() {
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
    // `constant` has no quantifiers; each `add` has two, named after its
    // result: `%s.0` and `%s.1`, then `%t.0` and `%t.1`
    assert_eq!(
        render(source, "f", vec![]),
        "\
params: [int(a), int(b)]
indices:
  a: interface
  b: interface
  %s.0: determine
  %s.1: determine
  %t.0: determine
  %t.1: determine
constraints:
  a = %s.0
  Index(IntSortT(1)) = %s.1
  add(%s.0, %s.1) = %t.0
  b = %t.1
returns: [int(add(%t.0, %t.1))]"
    );
}

#[test]
fn a_runtime_function_has_runtime_parameter_indices() {
    let source = "
stage @source fn @main(int(a)) -> _;
specialize @source fn @main(int(a)) -> _ {
  ^entry(%x: int(a)) {
    %y = add %x, %x -> int(k);
    ret %y;
  }
}
";
    // only the parameters' indices are runtime: `k`, named by a result's
    // annotation, is still the body's to determine
    let mut statics = Statics::default();
    let typing = elaborate(source, "main", &mut statics, vec![], true).expect("elaborates");
    assert_eq!(
        typing.display(&statics).to_string(),
        "\
params: [int(a)]
indices:
  a: runtime
  %y.0: determine
  %y.1: determine
  k: determine
constraints:
  a = %y.0
  a = %y.1
  k = add(%y.0, %y.1)
returns: [int(k)]"
    );
}

#[test]
fn one_quantifier_can_be_equated_with_two_interface_indices() {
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
        render(source, "f", vec![]),
        "\
params: [int(a), int(b)]
indices:
  a: interface
  b: interface
  %0.0: determine
constraints:
  a = %0.0
  b = %0.0
returns: [int(a)]"
    );
}

#[test]
fn guards_are_obligations_and_asserts_are_hypotheses_in_program_order() {
    let source = "
stage @source fn @f(int(a), int(b)) -> _;
specialize @source fn @f(int(a), int(b)) -> _ {
  ^entry(%x: int(a), %y: int(b)) {
    %g = ge %x, %y -> _;
    check %g;
    %p = pred %x -> _;
    ret %p;
  }
}
";
    // `check`'s hypothesis comes after its operand's equation, and `pred`'s
    // obligation before its own
    assert_eq!(
        render(source, "f", vec![]),
        "\
params: [int(a), int(b)]
indices:
  a: interface
  b: interface
  %g.0: determine
  %g.1: determine
  %1.0: determine
  %p.0: determine
constraints:
  a = %g.0
  b = %g.1
  ge(%g.0, %g.1) = %1.0
  assume %1.0
  prove ge(%p.0, Index(IntSortT(1)))
  a = %p.0
returns: [int(sub(%p.0, Index(IntSortT(1))))]"
    );
}

#[test]
fn an_annotated_result_keeps_its_annotation_and_matches_its_entry() {
    let source = "
stage @source fn @f(int(a)) -> _;
specialize @source fn @f(int(a)) -> _ {
  ^entry(%x: int(a)) {
    %c = constant 1 -> int(k);
    %s = add %x, %c -> int(add(a, k));
    ret %s;
  }
}
";
    // `k` is first named in a result, so the body chooses it; `a` stays the
    // parameter's
    assert_eq!(
        render(source, "f", vec![]),
        "\
params: [int(a)]
indices:
  a: interface
  k: determine
  %s.0: determine
  %s.1: determine
constraints:
  k = Index(IntSortT(1))
  a = %s.0
  k = %s.1
  add(a, k) = add(%s.0, %s.1)
returns: [int(add(a, k))]"
    );
}

#[test]
fn open_unknowns_are_marked_as_implicit_parameters() {
    let source = "
stage @source fn @pick() -> _;
stage @source fn @f() -> _;
specialize @source fn @f() -> _ {
  ^entry() {
    %u = unknown -> int(u);
    %r = call @pick() -> _;
    ret %u, %r;
  }
}
";
    // pick : ∀n:int. [] ⇒ [int(n)], with `n` implicit
    let mut statics = Statics::default();
    let n = statics.alloc(StaticTerm::Bound(0));
    let int_n = con(&mut statics, InferTypeCon::Int, vec![n]);
    let pick = FunctionSig {
        sig: plain(vec![int()], vec![], vec![int_n]),
        implicit: vec![Implicit {
            quantifier: 0,
            ty: int_n,
        }],
    };
    let typing =
        elaborate(source, "f", &mut statics, vec![("pick", pick)], false).expect("elaborates");
    // the local unknown's and the call's quantifiers may stay open; `u`,
    // which only the annotation names, may not. The call's result is
    // unannotated, so it adds no equation
    assert_eq!(
        typing.display(&statics).to_string(),
        "\
params: []
indices:
  %u.0: implicit int(%u.0)
  u: determine
  %r.0: implicit int(%r.0)
constraints:
  u = %u.0
returns: [int(u), int(%r.0)]"
    );
}

#[test]
fn a_function_over_plain_types_has_no_index_equations() {
    let source = "
stage @source fn @scale(float) -> float;
stage @source fn @f(float) -> float;
specialize @source fn @f(float) -> float {
  ^entry(%z: float) {
    %w = call @scale(%z) -> _;
    ret %w;
  }
}
";
    // scale : [float] ⇒ [float]
    let mut statics = Statics::default();
    let float = con(&mut statics, InferTypeCon::Float, vec![]);
    let scale = FunctionSig {
        sig: plain(vec![], vec![float], vec![float]),
        implicit: vec![],
    };
    let typing =
        elaborate(source, "f", &mut statics, vec![("scale", scale)], false).expect("elaborates");
    assert!(typing.indices.is_empty());
    assert!(typing.constraints.is_empty());
    assert_eq!(
        typing.display(&statics).to_string(),
        "params: [float]\nindices:\nconstraints:\nreturns: [float]"
    );
}

#[test]
fn a_body_of_several_blocks_is_unsupported() {
    let source = "
stage @source fn @f(int(a)) -> _;
specialize @source fn @f(int(a)) -> _ {
  ^entry(%x: int(a)) {
    ret %x;
  }
  ^other(%y: int(a)) {
    ret %y;
  }
}
";
    let err = elaborate(source, "f", &mut Statics::default(), vec![], false).unwrap_err();
    assert!(
        matches!(err, InferError::UnsupportedBody { .. }),
        "got {err:?}"
    );
}

#[test]
fn a_parameter_without_an_annotation_is_an_error() {
    let source = "
stage @source fn @f(_) -> _;
specialize @source fn @f(_) -> _ {
  ^entry(%x: _) {
    ret %x;
  }
}
";
    let err = elaborate(source, "f", &mut Statics::default(), vec![], false).unwrap_err();
    assert!(
        matches!(err, InferError::MissingAnnotation { .. }),
        "got {err:?}"
    );
}

#[test]
fn an_add_on_a_boolean_is_a_clash() {
    let source = "
stage @source fn @f(int(a), int(b)) -> _;
specialize @source fn @f(int(a), int(b)) -> _ {
  ^entry(%x: int(a), %y: int(b)) {
    %g = ge %x, %y -> _;
    %s = add %g, %x -> _;
    ret %s;
  }
}
";
    let err = elaborate(source, "f", &mut Statics::default(), vec![], false).unwrap_err();
    let InferError::Clash { left, right, .. } = err else {
        panic!("expected a clash, got {err:?}");
    };
    assert_eq!(
        (left.as_str(), right.as_str()),
        ("bool(ge(%g.0, %g.1))", "int(%s.0)")
    );
}

#[test]
fn a_call_without_its_callees_results_is_a_field_mismatch() {
    let source = "
stage @source fn @scale(float) -> float;
stage @source fn @f(float) -> float;
specialize @source fn @f(float) -> float {
  ^entry(%z: float) {
    call @scale(%z);
    ret %z;
  }
}
";
    let mut statics = Statics::default();
    let float = con(&mut statics, InferTypeCon::Float, vec![]);
    let scale = FunctionSig {
        sig: plain(vec![], vec![float], vec![float]),
        implicit: vec![],
    };
    let err = elaborate(source, "f", &mut statics, vec![("scale", scale)], false).unwrap_err();
    let InferError::FieldMismatch {
        side, field, entry, ..
    } = err
    else {
        panic!("expected a field mismatch, got {err:?}");
    };
    assert_eq!((side, field, entry.as_str()), ("result", 0, "[float]"));
}
