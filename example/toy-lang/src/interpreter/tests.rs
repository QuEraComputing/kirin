use std::collections::HashMap;

use kirin::prelude::{ParseProgramText, Program, SSAValue, Signature};
use kirin_arith::ArithType;
use kirin_function::{Call, Function, Return};
use kirin_interpreter::{Body, CrossStageLinker};

use crate::interpreter::{ToyConstProp, analyze_constprop, run_i64, run_source_i64};
use crate::language::LowLevel;
use crate::stage::Stage;

/// The toy programs compute on `i64`, so the tests run constant propagation over it.
type ConstProp = kirin_constprop::ConstPropValue<i64>;

const ADD_LOWERED: &str = r#"
stage @lowered fn @add(i64, i64) -> i64;

specialize @lowered fn @add(i64, i64) -> i64 cfg {
  ^entry(%a: i64, %b: i64) {
    %result = add %a, %b -> i64;
    ret %result;
  }
}
"#;

const BRANCH_LOWERED: &str = r#"
stage @lowered fn @sign(i64) -> i64;

specialize @lowered fn @sign(i64) -> i64 cfg {
  ^entry(%x: i64) {
    %zero = constant 0 -> i64;
    %is_neg = lt %x, %zero -> i64;
    cond_br %is_neg then=^neg() else=^pos();
  }
  ^neg() {
    %one = constant 1 -> i64;
    ret %one;
  }
  ^pos() {
    %zero2 = constant 0 -> i64;
    ret %zero2;
  }
}
"#;

const SAME_BRANCH_LOWERED: &str = r#"
stage @lowered fn @same(i64) -> i64;
specialize @lowered fn @same(i64) -> i64 cfg {
  ^entry(%x: i64) {
    %zero = constant 0 -> i64;
    %is_neg = lt %x, %zero -> i64;
    cond_br %is_neg then=^lhs() else=^rhs();
  }
  ^lhs() { %one = constant 1 -> i64; ret %one; }
  ^rhs() { %also_one = constant 1 -> i64; ret %also_one; }
}
"#;

// A successor block that directly uses `%v` — defined in the dominating `^entry`
// block and **not** passed as a block argument (a direct dominated cross-block
// SSA use, which Kirin supports). Guards that block-owner convergence reschedules
// on directly-read external facts, not only on block-parameter edges.
const CROSS_BLOCK_DIRECT_USE: &str = r#"
stage @lowered fn @cross(i64) -> i64;

specialize @lowered fn @cross(i64) -> i64 cfg {
  ^entry(%x: i64) {
    %v = add %x, %x -> i64;
    %zero = constant 0 -> i64;
    %is_neg = lt %x, %zero -> i64;
    cond_br %is_neg then=^then() else=^else();
  }
  ^then() {
    ret %v;
  }
  ^else() {
    ret %v;
  }
}
"#;

// A loop where a value defined in the loop head (`%doubled`, NOT a block param)
// is read directly in the exit block, and *rises* across iterations as the
// loop-carried `%acc` widens to `Top`. The exit block has no parameters, so its
// block-entry never changes — under CFG-successor-edge scheduling alone it runs
// once (reading the early `%doubled`) and is never rerun when `%doubled` rises.
// Sound analysis must still return `Top`. This is the M3b acceptance stress test
// for value/def-use deps; it exposes the gap the retained `AbstractCFGFrame`
// worklist has, which M3b's Block owners + value-reader deps close.
const LOOP_CARRIED_CROSS_BLOCK_RISE: &str = r#"
stage @lowered fn @rise(i64) -> i64;

specialize @lowered fn @rise(i64) -> i64 cfg {
  ^entry(%n: i64) {
    %z = constant 0 -> i64;
    br ^head(%z);
  }
  ^head(%acc: i64) {
    %doubled = add %acc, %acc -> i64;
    %lt = lt %acc, %n -> i64;
    cond_br %lt then=^body() else=^exit();
  }
  ^body() {
    %one = constant 1 -> i64;
    %next = add %acc, %one -> i64;
    br ^head(%next);
  }
  ^exit() {
    ret %doubled;
  }
}
"#;

const SOURCE_FOR_CARRIED_STABLE: &str = r#"
stage @source fn @stable(i64, i64, i64) -> i64;

specialize @source fn @stable(i64, i64, i64) -> i64 cfg {
  ^entry(%lo: i64, %hi: i64, %s: i64) {
    %init = constant 0 -> i64;
    %sum = for %lo..%hi step %s iter_args(%init) do block ^body(%i: i64, %acc: i64) {
      yield %acc;
    } -> i64;
    ret %sum;
  }
}
"#;

// An `scf.if` whose condition is the (unknown-under-constprop) argument, both
// arms yielding the *same* constant. Exercises `AbstractScfIfFrame` exploring
// both arms and joining identical finishes -> `Const(1)`.
const SOURCE_IF_SAME_CONST: &str = r#"
stage @source fn @if_same(i64) -> i64;

specialize @source fn @if_same(i64) -> i64 cfg {
  ^entry(%cond: i64) {
    %result = if %cond then block ^then() {
      %a = constant 1 -> i64;
      yield %a;
    } else block ^else() {
      %b = constant 1 -> i64;
      yield %b;
    } -> i64;
    ret %result;
  }
}
"#;

// The same shape, but the arms yield *different* constants: joining them is
// `Top`.
const SOURCE_IF_DIFF_CONST: &str = r#"
stage @source fn @if_diff(i64) -> i64;

specialize @source fn @if_diff(i64) -> i64 cfg {
  ^entry(%cond: i64) {
    %result = if %cond then block ^then() {
      %a = constant 1 -> i64;
      yield %a;
    } else block ^else() {
      %b = constant 2 -> i64;
      yield %b;
    } -> i64;
    ret %result;
  }
}
"#;

const SOURCE_FLOAT_DIV: &str = r#"
stage @source fn @half() -> f64;

specialize @source fn @half() -> f64 cfg {
  ^entry() {
    %one = constant 1.0 -> f64;
    %two = constant 2.0 -> f64;
    %half = div %one, %two -> f64;
    ret %half;
  }
}
"#;

const CROSS_STAGE_CALLS: &str = r#"
stage @source fn @source_to_lowered_to_source(i64) -> i64;
stage @source fn @low_then_high(i64) -> i64;
stage @source fn @source_abs(i64) -> i64;
stage @lowered fn @low_then_high(i64) -> i64;
stage @lowered fn @source_abs(i64) -> i64;

specialize @source fn @source_to_lowered_to_source(i64) -> i64 cfg {
  ^entry(%x: i64) {
    %result = call.named @low_then_high(%x) -> i64;
    ret %result;
  }
}

specialize @source fn @source_abs(i64) -> i64 cfg {
  ^entry(%x: i64) {
    %zero = constant 0 -> i64;
    %is_neg = lt %x, %zero -> i64;
    %result = if %is_neg then block ^then() {
      %negated = neg %x -> i64;
      yield %negated;
    } else block ^else() {
      yield %x;
    } -> i64;
    ret %result;
  }
}

specialize @lowered fn @low_then_high(i64) -> i64 cfg {
  ^entry(%x: i64) {
    %abs = call.named @source_abs(%x) -> i64;
    %one = constant 1 -> i64;
    %result = add %abs, %one -> i64;
    ret %result;
  }
}
"#;

const CROSS_STAGE_SPECIALIZED_CALLS: &str = r#"
stage @source fn @source_direct_specialized(i64) -> i64;
stage @source fn @dual_impl(i64) -> i64;
stage @lowered fn @dual_impl(i64) -> i64;

specialize @source fn @dual_impl(i64) -> i64 cfg {
  ^entry(%x: i64) {
    %one = constant 1 -> i64;
    %result = add %x, %one -> i64;
    ret %result;
  }
}

specialize @lowered fn @dual_impl(i64) -> i64 cfg {
  ^entry(%x: i64) {
    %hundred = constant 100 -> i64;
    %result = add %x, %hundred -> i64;
    ret %result;
  }
}
"#;

fn build_program(src: &str) -> Program<Stage> {
    let mut program = Program::new();
    ParseProgramText::parse(&mut program, src).expect("parse failed");
    program
}

fn build_cross_stage_specialized_program() -> Program<Stage> {
    let mut program = build_program(CROSS_STAGE_SPECIALIZED_CALLS);
    let source_stage = program.stage_by_name("source").unwrap();
    let lowered_stage = program.stage_by_name("lowered").unwrap();
    let caller = program
        .resolve_staged_function("source_direct_specialized", source_stage)
        .unwrap();
    let dual_impl = program.lookup_function_by_name("dual_impl").unwrap();
    let lowered_specialized = program
        .unique_live_specialization::<LowLevel>(dual_impl, lowered_stage)
        .unwrap();

    let Stage::Source(source_info) = program.stage_mut(source_stage).unwrap() else {
        unreachable!("source stage id resolved to a non-source stage");
    };
    source_info
        .with_builder(|builder| {
            let x = builder.block_argument().index(0);
            let call = Call::<ArithType>::build(builder)
                .in_stage(lowered_stage)
                .specialized(lowered_specialized)
                .args(vec![x])
                .results(1)
                .insert();
            let ret = Return::<ArithType>::new(builder, vec![call.results[0].into()]);
            let block = builder
                .block()
                .argument(ArithType::I64)
                .stmt(call)
                .terminator(ret)
                .new();
            let cfg = builder.cfg().add_block(block).new();
            let definition = Function::<ArithType>::new(
                builder,
                cfg,
                Signature::new()
                    .takes([ArithType::I64])
                    .returns(ArithType::I64),
            );
            builder
                .specialize()
                .staged_func(caller)
                .definition(definition)
                .new()
                .unwrap();
        })
        .expect("the session builds valid IR");

    program
}

#[test]
fn runs_source_add() {
    let program = build_program(include_str!("../../programs/add.kirin"));
    let result = run_source_i64(&program, "main", &[3, 5]).unwrap();
    assert_eq!(result, 8);
}

#[test]
fn runs_source_branching() {
    let program = build_program(include_str!("../../programs/branching.kirin"));
    assert_eq!(run_source_i64(&program, "abs", &[-7]).unwrap(), 7);
    assert_eq!(run_source_i64(&program, "abs", &[7]).unwrap(), 7);
}

#[test]
fn runs_source_recursive_factorial() {
    let program = build_program(include_str!("../../programs/factorial.kirin"));
    let result = run_source_i64(&program, "factorial", &[5]).unwrap();
    assert_eq!(result, 120);
}

#[test]
fn constprop_source_recursive_factorial() {
    // Bounded arg-tuple context sensitivity unfolds factorial(5) → 4 → 3 → 2 → 1
    // under distinct summary keys, so the analysis folds the result back
    // precisely instead of collapsing the entry argument to Top.
    let program = build_program(include_str!("../../programs/factorial.kirin"));
    let result =
        analyze_constprop(&program, "source", "factorial", &[ConstProp::Const(5)]).unwrap();
    assert_eq!(result, ConstProp::Const(120));
}

#[test]
fn constprop_source_recursive_factorial_unknown_is_top() {
    // An unknown argument keys the single shared (Unknown) context, so the
    // recursive call lands on the *same* key. The self-dependency fix (a
    // same-key caller re-enqueues its own summary as the return value rises)
    // converges this soundly to `Top` — not a bogus `Const` from seeing only
    // the base case — and terminates.
    let program = build_program(include_str!("../../programs/factorial.kirin"));
    let result = analyze_constprop(&program, "source", "factorial", &[ConstProp::Top]).unwrap();
    assert_eq!(result, ConstProp::Top);
}

#[test]
fn runs_source_recursive_fibonacci() {
    let program = build_program(include_str!("../../programs/fibonacci.kirin"));
    let result = run_source_i64(&program, "fib", &[10]).unwrap();
    assert_eq!(result, 55);
}

#[test]
fn constprop_source_recursive_fibonacci() {
    // Fibonacci recursion is an overlapping-subproblem DAG: fib(n-1) and fib(n-2)
    // both recompute fib(n-3), fib(n-4), ... Bounded arg-tuple context sensitivity
    // keys each fib(k) under a distinct summary, so every constant argument is
    // analyzed once and folded back precisely (fib(10) = 55) — the two recursive
    // call sites reuse the memoized per-constant summaries instead of joining
    // their entry arguments to Top.
    let program = build_program(include_str!("../../programs/fibonacci.kirin"));
    let result = analyze_constprop(&program, "source", "fib", &[ConstProp::Const(10)]).unwrap();
    assert_eq!(result, ConstProp::Const(55));
}

#[test]
fn constprop_source_recursive_fibonacci_unknown_is_top() {
    // An unknown argument keys the single shared (Unknown) context. Both
    // recursive call sites (fib(n-1), fib(n-2)) land back on that same key, so
    // the self-dependency fix re-enqueues the summary as its return value rises
    // and converges soundly to `Top` (and terminates), rather than reporting a
    // bogus `Const` from seeing only the base case.
    let program = build_program(include_str!("../../programs/fibonacci.kirin"));
    let result = analyze_constprop(&program, "source", "fib", &[ConstProp::Top]).unwrap();
    assert_eq!(result, ConstProp::Top);
}

#[test]
fn constprop_source_add() {
    let program = build_program(include_str!("../../programs/add.kirin"));
    let result = analyze_constprop(
        &program,
        "source",
        "main",
        &[ConstProp::Const(3), ConstProp::Const(5)],
    )
    .unwrap();
    assert_eq!(result, ConstProp::Const(8));
}

#[test]
fn constprop_source_add_with_unknown() {
    let program = build_program(include_str!("../../programs/add.kirin"));
    let result = analyze_constprop(
        &program,
        "source",
        "main",
        &[ConstProp::Top, ConstProp::Const(5)],
    )
    .unwrap();
    assert_eq!(result, ConstProp::Top);
}

#[test]
fn constprop_direct_dominated_cross_block_use() {
    // `^then`/`^else` read `%v` directly from the dominating `^entry` block
    // without it being a block argument. Constprop must propagate the fact across
    // the CFG edge: `%v = %x + %x`, so `@cross(Const(3)) == Const(6)`, and an
    // unknown input widens to `Top`. (Regression for M3b block-owner convergence:
    // a directly-read external fact must reach the reading block.)
    let program = build_program(CROSS_BLOCK_DIRECT_USE);
    assert_eq!(
        analyze_constprop(&program, "lowered", "cross", &[ConstProp::Const(3)]).unwrap(),
        ConstProp::Const(6)
    );
    assert_eq!(
        analyze_constprop(&program, "lowered", "cross", &[ConstProp::Top]).unwrap(),
        ConstProp::Top
    );
}

#[test]
fn constprop_loop_carried_cross_block_rise_is_top() {
    let program = build_program(LOOP_CARRIED_CROSS_BLOCK_RISE);
    // `%acc` widens to Top, so `%doubled = %acc + %acc` is Top, and `ret %doubled`
    // must be Top. (M3a returns a stale early constant — the gap M3b closes.)
    assert_eq!(
        analyze_constprop(&program, "lowered", "rise", &[ConstProp::Top]).unwrap(),
        ConstProp::Top
    );
}

#[test]
fn constprop_source_known_branch() {
    let program = build_program(include_str!("../../programs/branching.kirin"));
    assert_eq!(
        analyze_constprop(&program, "source", "abs", &[ConstProp::Const(-7)]).unwrap(),
        ConstProp::Const(7)
    );
    assert_eq!(
        analyze_constprop(&program, "source", "abs", &[ConstProp::Const(7)]).unwrap(),
        ConstProp::Const(7)
    );
}

#[test]
fn constprop_source_unknown_branch_joins_yields() {
    let program = build_program(include_str!("../../programs/branching.kirin"));
    let result = analyze_constprop(&program, "source", "abs", &[ConstProp::Top]).unwrap();
    assert_eq!(result, ConstProp::Top);
}

// `AbstractScfIfFrame` owns the "explore both arms + join" behavior that used to
// live in the removed `SparseForwardEffect::EnterAny` / framework alternatives frame.
// With an unknown condition both arms are explored and their finishes joined.

#[test]
fn constprop_unknown_if_same_constant_joins_to_that_constant() {
    // if %unknown { yield 1 } else { yield 1 } -> join(Const(1), Const(1)) = Const(1)
    let program = build_program(SOURCE_IF_SAME_CONST);
    let result = analyze_constprop(&program, "source", "if_same", &[ConstProp::Top]).unwrap();
    assert_eq!(result, ConstProp::Const(1));
}

#[test]
fn constprop_unknown_if_different_constants_join_to_top() {
    // if %unknown { yield 1 } else { yield 2 } -> join(Const(1), Const(2)) = Top
    let program = build_program(SOURCE_IF_DIFF_CONST);
    let result = analyze_constprop(&program, "source", "if_diff", &[ConstProp::Top]).unwrap();
    assert_eq!(result, ConstProp::Top);
}

#[test]
fn constprop_float_division_is_top() {
    // Folding the f64 literals as integers would give Const(0).
    let program = build_program(SOURCE_FLOAT_DIV);
    let result: ConstProp = analyze_constprop(&program, "source", "half", &[]).unwrap();
    assert_eq!(result, ConstProp::Top);
}

#[test]
fn constprop_source_for_keeps_stable_carried_value() {
    let program = build_program(SOURCE_FOR_CARRIED_STABLE);
    let result = analyze_constprop(
        &program,
        "source",
        "stable",
        &[ConstProp::Const(0), ConstProp::Top, ConstProp::Const(1)],
    )
    .unwrap();
    assert_eq!(result, ConstProp::Const(0));
}

#[test]
fn runs_cross_stage_source_to_lowered_to_source_concretely() {
    let program = build_program(CROSS_STAGE_CALLS);

    // source_to_lowered_to_source(-7) calls @low_then_high (bodied at
    // lowered) which calls @source_abs (bodied at source). The cross-stage
    // linker must route both calls to their bodied stages.
    let result = run_i64(&program, "source", "source_to_lowered_to_source", &[-7]).unwrap();
    assert_eq!(result, 8);

    let lowered_result = run_i64(&program, "lowered", "low_then_high", &[-4]).unwrap();
    assert_eq!(lowered_result, 5);
}

#[test]
fn constprop_cross_stage_calls_between_source_and_lowered() {
    let program = build_program(CROSS_STAGE_CALLS);

    let source_result = analyze_constprop(
        &program,
        "source",
        "source_to_lowered_to_source",
        &[ConstProp::Const(-7)],
    )
    .unwrap();
    assert_eq!(source_result, ConstProp::Const(8));

    let lowered_result = analyze_constprop(
        &program,
        "lowered",
        "low_then_high",
        &[ConstProp::Const(-4)],
    )
    .unwrap();
    assert_eq!(lowered_result, ConstProp::Const(5));
}

/// One cross-stage analysis holds facts at both stages, and SSA ids are
/// allocated per stage, so one id names different values at `source` and
/// `lowered`. The stage-keyed read returns each stage's own facts.
#[test]
fn joined_fact_at_reads_each_stages_own_facts_for_overlapping_ssa_ids() {
    let program = build_program(CROSS_STAGE_CALLS);
    let source = program.stage_by_name("source").unwrap();
    let lowered = program.stage_by_name("lowered").unwrap();
    let engine: ToyConstProp<'_, i64> = ToyConstProp::new(&program).with_linker(CrossStageLinker);
    let analyzed = engine
        .analyze_by_name(
            "source",
            "source_to_lowered_to_source",
            [ConstProp::Const(-7)],
        )
        .unwrap();

    // Each stage's facts, joined over the callables reached at that stage.
    let stage_facts = |stage| -> HashMap<SSAValue, ConstProp> {
        analyzed
            .callables()
            .filter(|callable| callable.stage == stage)
            .flat_map(|callable| {
                let facts = analyzed.joined_facts(callable);
                facts
                    .iter()
                    .map(|(value, fact)| (value, fact.clone()))
                    .collect::<Vec<_>>()
            })
            .collect()
    };
    let source_facts = stage_facts(source);
    let lowered_facts = stage_facts(lowered);

    // Some SSA id carries a fact at both stages, and the two facts differ.
    assert!(
        lowered_facts
            .iter()
            .any(|(value, fact)| { source_facts.get(value).is_some_and(|other| other != fact) })
    );
    for (stage, facts) in [(source, &source_facts), (lowered, &lowered_facts)] {
        for (value, fact) in facts {
            assert_eq!(analyzed.joined_fact_at(stage, *value).as_ref(), Some(fact));
        }
    }
}

#[test]
fn constprop_cross_stage_call_specialized_uses_direct_target() {
    let program = build_cross_stage_specialized_program();

    let result = analyze_constprop(
        &program,
        "source",
        "source_direct_specialized",
        &[ConstProp::Const(5)],
    )
    .unwrap();

    assert_eq!(result, ConstProp::Const(105));
}

#[test]
fn constprop_lowered_add() {
    let program = build_program(ADD_LOWERED);
    let result = analyze_constprop(
        &program,
        "lowered",
        "add",
        &[ConstProp::Const(2), ConstProp::Const(3)],
    )
    .unwrap();
    assert_eq!(result, ConstProp::Const(5));
}

#[test]
fn constprop_lowered_known_cf_branch() {
    let program = build_program(BRANCH_LOWERED);
    assert_eq!(
        analyze_constprop(&program, "lowered", "sign", &[ConstProp::Const(-3)]).unwrap(),
        ConstProp::Const(1)
    );
    assert_eq!(
        analyze_constprop(&program, "lowered", "sign", &[ConstProp::Const(5)]).unwrap(),
        ConstProp::Const(0)
    );
}

#[test]
fn constprop_lowered_unknown_cf_branch_returns_top() {
    let program = build_program(BRANCH_LOWERED);
    let result = analyze_constprop(&program, "lowered", "sign", &[ConstProp::Top]).unwrap();
    assert_eq!(result, ConstProp::Top);
}

#[test]
fn constprop_lowered_unknown_cf_branch_joins_matching_returns() {
    let program = build_program(SAME_BRANCH_LOWERED);
    let result = analyze_constprop(&program, "lowered", "same", &[ConstProp::Top]).unwrap();
    assert_eq!(result, ConstProp::Const(1));
}

#[test]
fn forward_traps_end_only_the_current_branch() {
    let cfg = r#"
stage @lowered fn @branch(i64) -> i64;
specialize @lowered fn @branch(i64) -> i64 cfg {
  ^entry(%cond: i64) {
    cond_br %cond then=^then() else=^else();
  }
  ^then() {
    %one = constant 1 -> i64;
    %zero = constant 0 -> i64;
    %unused = div %one, %zero -> i64;
    br ^merge(%one);
  }
  ^else() {
    %two = constant 2 -> i64;
    br ^merge(%two);
  }
  ^merge(%result: i64) { ret %result; }
}
"#;
    let scf = r#"
stage @source fn @branch(i64) -> i64;
specialize @source fn @branch(i64) -> i64 cfg {
  ^entry(%cond: i64) {
    %result = if %cond then block ^then() {
      %one = constant 1 -> i64;
      %zero = constant 0 -> i64;
      %unused = rem %one, %zero -> i64;
      yield %one;
    } else block ^else() {
      %two = constant 2 -> i64;
      yield %two;
    } -> i64;
    ret %result;
  }
}
"#;
    for (stage, text) in [("lowered", cfg), ("source", scf)] {
        let program = build_program(text);
        for (cond, expected) in [
            (ConstProp::Const(0), Some(ConstProp::Const(2))),
            (ConstProp::Const(1), None),
            (ConstProp::Top, Some(ConstProp::Const(2))),
        ] {
            let analyzed = ToyConstProp::new(&program)
                .analyze_by_name(stage, "branch", [cond])
                .unwrap();
            let response = analyzed.response(analyzed.root());
            assert_eq!(
                response.as_ref().map(|values| values.as_slice()),
                expected.as_ref().map(std::slice::from_ref)
            );
        }
        let error = run_i64(&program, stage, "branch", &[1]).unwrap_err();
        assert_eq!(error.to_string(), "division by zero");
    }
}

#[test]
fn constprop_known_zero_divisor_traps_with_unknown_dividend() {
    let program = build_program(
        r#"
stage @lowered fn @branch(i64, i64) -> i64;
specialize @lowered fn @branch(i64, i64) -> i64 cfg {
  ^entry(%cond: i64, %dividend: i64) {
    cond_br %cond then=^then() else=^else();
  }
  ^then() {
    %zero = constant 0 -> i64;
    %unused = div %dividend, %zero -> i64;
    %one = constant 1 -> i64;
    ret %one;
  }
  ^else() {
    %two = constant 2 -> i64;
    ret %two;
  }
}
"#,
    );
    assert_eq!(
        analyze_constprop(
            &program,
            "lowered",
            "branch",
            &[ConstProp::Top, ConstProp::Top]
        )
        .unwrap(),
        ConstProp::Const(2)
    );
}

#[test]
fn scf_if_trap_and_early_return_leave_no_fallthrough() {
    let program = build_program(
        r#"
stage @source fn @branch(i64) -> i64;
specialize @source fn @branch(i64) -> i64 cfg {
  ^entry(%cond: i64) {
    %unused = if %cond then block ^then() {
      %one = constant 1 -> i64;
      %zero = constant 0 -> i64;
      %quotient = div %one, %zero -> i64;
      yield %quotient;
    } else block ^else() {
      %seven = constant 7 -> i64;
      ret %seven;
    } -> i64;
    %fallback = constant 99 -> i64;
    ret %fallback;
  }
}
"#,
    );

    assert_eq!(run_source_i64(&program, "branch", &[0]).unwrap(), 7);
    let error = run_source_i64(&program, "branch", &[1]).unwrap_err();
    assert_eq!(error.to_string(), "division by zero");

    for (cond, expected) in [
        (ConstProp::Const(0), Some(ConstProp::Const(7))),
        (ConstProp::Const(1), None),
        (ConstProp::Top, Some(ConstProp::Const(7))),
    ] {
        let analyzed = ToyConstProp::new(&program)
            .analyze_by_name("source", "branch", [cond])
            .unwrap();
        let response = analyzed.response(analyzed.root());
        assert_eq!(
            response.as_ref().map(|values| values.as_slice()),
            expected.as_ref().map(std::slice::from_ref)
        );
    }
}

#[test]
fn constprop_revisits_a_trap_when_its_divisor_widens() {
    let program = build_program(
        r#"
stage @lowered fn @divide(i64) -> i64;
specialize @lowered fn @divide(i64) -> i64 cfg {
  ^entry(%cond: i64) {
    %zero = constant 0 -> i64;
    cond_br %cond then=^divide(%zero) else=^forward();
  }
  ^forward() { br ^nonzero(); }
  ^nonzero() {
    %one = constant 1 -> i64;
    br ^divide(%one);
  }
  ^divide(%divisor: i64) {
    %seven = constant 7 -> i64;
    %result = div %seven, %divisor -> i64;
    ret %result;
  }
}
"#,
    );
    assert_eq!(
        analyze_constprop(&program, "lowered", "divide", &[ConstProp::Top]).unwrap(),
        ConstProp::Top
    );
}

#[test]
fn constprop_waits_for_a_zero_result_call_to_return() {
    let program = build_program(
        r#"
stage @lowered fn @main(i64, i64) -> i64;
stage @lowered fn @maybe_return(i64);
specialize @lowered fn @main(i64, i64) -> i64 cfg {
  ^entry(%cond: i64, %divisor: i64) {
    call.named @maybe_return(%cond);
    %seven = constant 7 -> i64;
    %result = div %seven, %divisor -> i64;
    ret %result;
  }
}
specialize @lowered fn @maybe_return(i64) cfg {
  ^entry(%cond: i64) {
    cond_br %cond then=^done() else=^loop();
  }
  ^done() { ret; }
  ^loop() { br ^loop(); }
}
"#,
    );
    for divisor in [0, 1] {
        let analyzed = ToyConstProp::new(&program)
            .analyze_by_name(
                "lowered",
                "main",
                [ConstProp::Const(0), ConstProp::Const(divisor)],
            )
            .unwrap();
        assert!(analyzed.response(analyzed.root()).is_none());
    }
    assert_eq!(
        analyze_constprop(
            &program,
            "lowered",
            "main",
            &[ConstProp::Const(1), ConstProp::Const(1)]
        )
        .unwrap(),
        ConstProp::Const(7)
    );
}

#[test]
fn constprop_recursive_summary_budget_overflow_converges() {
    let program = build_program(include_str!("../../programs/factorial.kirin"));
    let analyzed = ToyConstProp::new(&program)
        .analyze_by_name("source", "factorial", [ConstProp::Const(66)])
        .unwrap();
    let target = analyzed.root().target();
    assert_eq!(analyzed.contexts_of(target).count(), 65);
    let overflow = analyzed
        .contexts_of(target)
        .find(|key| key.arguments().is_none())
        .expect("factorial exceeds the default summary budget");
    let Body::CFG(cfg) = target.body(&program).unwrap() else {
        panic!("factorial has a CFG body");
    };
    let parameter = demand::entry_params(&program, cfg)[0];
    assert_eq!(analyzed.fact(overflow, parameter), Some(&ConstProp::Top));
    assert_eq!(
        analyzed.response(overflow).unwrap().as_slice(),
        &[ConstProp::Top]
    );

    let analyzed = ToyConstProp::new_with_analysis(
        &program,
        kirin_constprop::ConstPropAnalysis::with_budget(66),
    )
    .with_linker(CrossStageLinker)
    .analyze_by_name("source", "factorial", [ConstProp::Const(66)])
    .unwrap();
    assert_eq!(analyzed.contexts_of(target).count(), 66);
    assert!(
        analyzed
            .contexts_of(target)
            .all(|key| key.arguments().is_some())
    );
}

// ===========================================================================
// Strong liveness (sparse backward demand) over source-stage programs with
// structured control flow — transfer dispatched through the dialects'
// `Interpretable<I, StrongDemand>` rules, scf handled by rules alone (the
// value worklist converges loop-carried demand without frames).
// ===========================================================================

mod demand {
    use std::collections::HashSet;

    use kirin::prelude::{
        CFG, CompileStage, GetInfo, HasBlocks, HasCFG, HasDigraphs, HasResults, HasUngraphs,
        ParseProgramText, Program, SSAValue, Statement,
    };
    use kirin_arith::{Arith, ArithValue};
    use kirin_demand::{Demand, DemandAnalysis};
    use kirin_function::Lexical;
    use kirin_interpreter::{Body, Callee, LinkTarget};

    use crate::language::HighLevel;
    use crate::stage::Stage;

    pub(super) fn parse(source: &str) -> Program<Stage> {
        let mut program: Program<Stage> = Program::new();
        ParseProgramText::parse(&mut program, source).expect("program parses");
        program
    }

    /// A source-stage callable root. Body discovery belongs to the interpreter,
    /// so this helper deliberately stops at the program-level function handle.
    pub(super) fn source_root(program: &Program<Stage>, name: &str) -> (CompileStage, Callee) {
        let stage_id = program.stage_by_name("source").expect("source stage");
        let function = program
            .lookup_function_by_name(name)
            .expect("program function");
        (stage_id, Callee::Function(function))
    }

    /// Extract a CFG only after the interpreter has resolved the callable and
    /// reported the target it actually analyzed.
    pub(super) fn cfg_scope(program: &Program<Stage>, target: LinkTarget) -> (CompileStage, CFG) {
        let Ok(Body::CFG(cfg)) = target.body(program) else {
            panic!("expected analysis root to resolve to a CFG, got {target:?}");
        };
        (target.stage, cfg)
    }

    /// The parameters of the CFG's entry block.
    pub(super) fn entry_params(program: &Program<Stage>, cfg: CFG) -> Vec<SSAValue> {
        let stage_id = program.stage_by_name("source").expect("source stage");
        let Stage::Source(info) = program.stage(stage_id).expect("stage info") else {
            panic!("source stage holds HighLevel");
        };
        let block = cfg.blocks(info).next().expect("entry block");
        block
            .expect_info(info)
            .arguments()
            .iter()
            .copied()
            .map(SSAValue::from)
            .collect()
    }

    /// Find something by walking statement definitions anywhere in the CFG,
    /// including bodies nested under statements.
    fn find_in_body<R>(
        program: &Program<Stage>,
        cfg: CFG,
        mut select: impl FnMut(Statement, &HighLevel) -> Option<R>,
    ) -> R {
        let stage_id = program.stage_by_name("source").expect("source stage");
        let Stage::Source(info) = program.stage(stage_id).expect("stage info") else {
            panic!("source stage holds HighLevel");
        };

        let mut bodies = vec![Body::CFG(cfg)];
        let mut visited = HashSet::new();
        while let Some(body) = bodies.pop() {
            if !visited.insert(body) {
                continue;
            }

            let statements: Vec<Statement> = match body {
                Body::CFG(cfg) => {
                    bodies.extend(cfg.blocks(info).map(Body::Block));
                    continue;
                }
                Body::Block(block) => {
                    let mut statements: Vec<Statement> = block.statements(info).collect();
                    if let Some(terminator) = block.terminator(info) {
                        statements.push(terminator);
                    }
                    statements
                }
                Body::DiGraph(graph) => graph
                    .expect_info(info)
                    .graph()
                    .node_weights()
                    .copied()
                    .collect(),
                Body::UnGraph(graph) => graph
                    .expect_info(info)
                    .graph()
                    .node_weights()
                    .copied()
                    .collect(),
            };

            for statement in statements {
                let definition = statement.definition(info);
                if let Some(value) = select(statement, definition) {
                    return value;
                }
                bodies.extend(definition.blocks().copied().map(Body::Block));
                bodies.extend(definition.cfgs().copied().map(Body::CFG));
                bodies.extend(definition.digraphs().copied().map(Body::DiGraph));
                bodies.extend(definition.ungraphs().copied().map(Body::UnGraph));
            }
        }
        panic!("no matching statement in cfg");
    }

    pub(super) fn find_value<R>(
        program: &Program<Stage>,
        cfg: CFG,
        select: impl FnMut(&HighLevel) -> Option<R>,
    ) -> R {
        let mut select = select;
        find_in_body(program, cfg, |_, definition| select(definition))
    }

    pub(super) fn find_statement(
        program: &Program<Stage>,
        cfg: CFG,
        select: impl FnMut(&HighLevel) -> bool,
    ) -> Statement {
        let mut select = select;
        find_in_body(program, cfg, |statement, definition| {
            select(definition).then_some(statement)
        })
    }

    /// The result of the `constant <value> -> i64` statement.
    pub(super) fn constant_result(program: &Program<Stage>, cfg: CFG, value: i64) -> SSAValue {
        find_value(program, cfg, |definition| match definition {
            HighLevel::Constant(constant) if constant.value == ArithValue::I64(value) => {
                Some(constant.result.into())
            }
            _ => None,
        })
    }

    const IF_BODY_DEMAND: &str = r#"
stage @source fn @if_body(i64) -> i64;

specialize @source fn @if_body(i64) -> i64 cfg {
  ^entry(%cond: i64) {
    %result = if %cond then block ^then() {
      %a = constant 1 -> i64;
      %junk = constant 9 -> i64;
      yield %a;
    } else block ^else() {
      %b = constant 2 -> i64;
      yield %b;
    } -> i64;
    ret %result;
  }
}
"#;

    /// Values used only inside scf bodies are demanded when the result is —
    /// the old structural liveness never looked inside bodies at all — while
    /// a body-interior dead statement stays dead.
    #[test]
    fn scf_if_body_demand_follows_result_demand() {
        let program = parse(IF_BODY_DEMAND);
        let (caller_stage, callee) = source_root(&program, "if_body");
        let result = DemandAnalysis::<_>::new(&program)
            .analyze(caller_stage, callee, [kirin_demand::Demand::Live])
            .expect("analysis succeeds");
        let root = result.callable_of(result.root()).expect("root is reached");
        let (_, cfg) = cfg_scope(&program, root);

        let cond = entry_params(&program, cfg)[0];
        let if_result = find_value(&program, cfg, |definition| match definition {
            HighLevel::Structured(_) => definition.results().next().map(|r| SSAValue::from(*r)),
            _ => None,
        });

        assert!(
            result.fact(result.root(), if_result) == Some(&Demand::Live),
            "ret demands the if result"
        );
        assert!(
            result.fact(result.root(), cond) == Some(&Demand::Live),
            "condition is a control root"
        );
        assert!(
            result.fact(result.root(), constant_result(&program, cfg, 1)) == Some(&Demand::Live),
            "then-arm yield operand feeds the demanded result"
        );
        assert!(
            result.fact(result.root(), constant_result(&program, cfg, 2)) == Some(&Demand::Live),
            "else-arm yield operand feeds the demanded result"
        );
        assert!(
            result.fact(result.root(), constant_result(&program, cfg, 9)) != Some(&Demand::Live),
            "a dead constant inside a body stays dead"
        );
    }

    pub(super) const IF_DEAD_RESULT: &str = r#"
stage @source fn @if_dead(i64) -> i64;

specialize @source fn @if_dead(i64) -> i64 cfg {
  ^entry(%cond: i64) {
    %result = if %cond then block ^then() {
      %a = constant 1 -> i64;
      yield %a;
    } else block ^else() {
      %b = constant 2 -> i64;
      yield %b;
    } -> i64;
    %zero = constant 0 -> i64;
    ret %zero;
  }
}
"#;

    /// A dead-result `scf.if` keeps only its condition live (the condition is
    /// an unconditional control root, consistent with `cf.cond_br`); the
    /// yield operands and body interiors stay dead.
    #[test]
    fn scf_if_dead_result_keeps_only_condition() {
        let program = parse(IF_DEAD_RESULT);
        let (caller_stage, callee) = source_root(&program, "if_dead");
        let result = DemandAnalysis::<_>::new(&program)
            .analyze(caller_stage, callee, [kirin_demand::Demand::Live])
            .expect("analysis succeeds");
        let root = result.callable_of(result.root()).expect("root is reached");
        let (_, cfg) = cfg_scope(&program, root);

        let cond = entry_params(&program, cfg)[0];
        let if_result = find_value(&program, cfg, |definition| match definition {
            HighLevel::Structured(_) => definition.results().next().map(|r| SSAValue::from(*r)),
            _ => None,
        });

        assert!(
            result.fact(result.root(), cond) == Some(&Demand::Live),
            "condition is a control root"
        );
        assert!(
            result.fact(result.root(), constant_result(&program, cfg, 0)) == Some(&Demand::Live)
        );
        assert!(result.fact(result.root(), if_result) != Some(&Demand::Live));
        assert!(
            result.fact(result.root(), constant_result(&program, cfg, 1)) != Some(&Demand::Live)
        );
        assert!(
            result.fact(result.root(), constant_result(&program, cfg, 2)) != Some(&Demand::Live)
        );
    }

    pub(super) const FOR_CARRIED_DEMAND: &str = r#"
stage @source fn @loop_sum(i64, i64, i64) -> i64;

specialize @source fn @loop_sum(i64, i64, i64) -> i64 cfg {
  ^entry(%lo: i64, %hi: i64, %s: i64) {
    %init = constant 0 -> i64;
    %sum = for %lo..%hi step %s iter_args(%init) do block ^body(%i: i64, %acc: i64) {
      %one = constant 1 -> i64;
      %next = add %acc, %one -> i64;
      yield %next;
    } -> i64;
    ret %sum;
  }
}
"#;

    /// Loop-carried demand converges through the value worklist: the demanded
    /// result demands the yield slot, whose `add` demands the carried
    /// parameter, which re-runs the `for` rule and demands the initial value
    /// and the yield slot again (idempotent). The unused induction variable
    /// stays dead even though the loop runs.
    #[test]
    fn scf_for_loop_carried_demand_converges() {
        let program = parse(FOR_CARRIED_DEMAND);
        let (caller_stage, callee) = source_root(&program, "loop_sum");
        let result = DemandAnalysis::<_>::new(&program)
            .analyze(caller_stage, callee, [kirin_demand::Demand::Live])
            .expect("analysis succeeds");
        let root = result.callable_of(result.root()).expect("root is reached");
        let (_, cfg) = cfg_scope(&program, root);

        let params = entry_params(&program, cfg);
        let (lo, hi, step) = (params[0], params[1], params[2]);
        let next = find_value(&program, cfg, |definition| match definition {
            HighLevel::Arith(Arith::Add { result, .. }) => Some(SSAValue::from(*result)),
            _ => None,
        });
        // Body params: [induction var, carried].
        let (induction, carried) = {
            let stage_id = program.stage_by_name("source").expect("source stage");
            let Stage::Source(info) = program.stage(stage_id).expect("stage info") else {
                panic!("source stage holds HighLevel");
            };
            let body = find_value(&program, cfg, |definition| match definition {
                HighLevel::Structured(kirin_scf::StructuredControlFlow::For(op)) => Some(op.body()),
                _ => None,
            });
            let params: Vec<SSAValue> = body
                .expect_info(info)
                .arguments()
                .iter()
                .copied()
                .map(SSAValue::from)
                .collect();
            (params[0], params[1])
        };

        assert!(
            result.fact(result.root(), constant_result(&program, cfg, 0)) == Some(&Demand::Live),
            "init"
        );
        assert!(
            result.fact(result.root(), constant_result(&program, cfg, 1)) == Some(&Demand::Live),
            "one"
        );
        assert!(
            result.fact(result.root(), next) == Some(&Demand::Live),
            "yield slot"
        );
        assert!(
            result.fact(result.root(), carried) == Some(&Demand::Live),
            "carried param feeds the add"
        );
        assert!(
            result.fact(result.root(), induction) != Some(&Demand::Live),
            "the unused induction variable stays dead"
        );
        assert!(
            result.fact(result.root(), lo) == Some(&Demand::Live)
                && result.fact(result.root(), hi) == Some(&Demand::Live)
                && result.fact(result.root(), step) == Some(&Demand::Live)
        );
    }

    const FOR_DEAD_RESULT: &str = r#"
stage @source fn @loop_dead(i64, i64, i64) -> i64;

specialize @source fn @loop_dead(i64, i64, i64) -> i64 cfg {
  ^entry(%lo: i64, %hi: i64, %s: i64) {
    %init = constant 0 -> i64;
    %sum = for %lo..%hi step %s iter_args(%init) do block ^body(%i: i64, %acc: i64) {
      %one = constant 1 -> i64;
      %next = add %acc, %one -> i64;
      yield %next;
    } -> i64;
    %seven = constant 7 -> i64;
    ret %seven;
  }
}
"#;

    /// A dead-result loop keeps only its bounds live: the carried chain
    /// (init, yield slot, body interior) stays dead.
    #[test]
    fn scf_for_dead_result_keeps_only_bounds() {
        let program = parse(FOR_DEAD_RESULT);
        let (caller_stage, callee) = source_root(&program, "loop_dead");
        let result = DemandAnalysis::<_>::new(&program)
            .analyze(caller_stage, callee, [kirin_demand::Demand::Live])
            .expect("analysis succeeds");
        let root = result.callable_of(result.root()).expect("root is reached");
        let (_, cfg) = cfg_scope(&program, root);

        let params = entry_params(&program, cfg);
        let next = find_value(&program, cfg, |definition| match definition {
            HighLevel::Arith(Arith::Add { result, .. }) => Some(SSAValue::from(*result)),
            _ => None,
        });

        assert!(
            result.fact(result.root(), params[0]) == Some(&Demand::Live),
            "bounds are control roots"
        );
        assert!(result.fact(result.root(), params[1]) == Some(&Demand::Live));
        assert!(result.fact(result.root(), params[2]) == Some(&Demand::Live));
        assert!(
            result.fact(result.root(), constant_result(&program, cfg, 7)) == Some(&Demand::Live)
        );
        assert!(
            result.fact(result.root(), constant_result(&program, cfg, 0)) != Some(&Demand::Live),
            "init dead"
        );
        assert!(
            result.fact(result.root(), constant_result(&program, cfg, 1)) != Some(&Demand::Live),
            "body interior dead"
        );
        assert!(
            result.fact(result.root(), next) != Some(&Demand::Live),
            "yield slot dead"
        );
    }

    const CALL_PURITY: &str = r#"
stage @source fn @callee(i64) -> i64;
stage @source fn @main(i64, i64) -> i64;

specialize @source fn @callee(i64) -> i64 cfg {
  ^entry(%v: i64) {
    ret %v;
  }
}

specialize @source fn @main(i64, i64) -> i64 cfg {
  ^entry(%x: i64, %y: i64) {
    %unused = call.named @callee(%x) -> i64;
    %deadsum = add %y, %y -> i64;
    %zero = constant 0 -> i64;
    ret %zero;
  }
}
"#;

    /// A call activates only through a demanded result: this one's result is
    /// unused, so its callee is never discovered and its argument stays dead
    /// even though calls are unmarked (impure) — demand tracks neededness,
    /// not effects. A pure `add` beside it with a dead result demands nothing.
    #[test]
    fn ignored_call_does_not_demand_arguments() {
        let program = parse(CALL_PURITY);
        let (caller_stage, callee) = source_root(&program, "main");
        let result = DemandAnalysis::<_>::new(&program)
            .analyze(caller_stage, callee, [kirin_demand::Demand::Live])
            .expect("analysis succeeds");
        let root = result.callable_of(result.root()).expect("root is reached");
        let (_, cfg) = cfg_scope(&program, root);

        let params = entry_params(&program, cfg);
        let (x, y) = (params[0], params[1]);
        let unused = find_value(&program, cfg, |definition| match definition {
            HighLevel::Lexical(Lexical::Call(_)) => {
                definition.results().next().map(|r| SSAValue::from(*r))
            }
            _ => None,
        });
        let deadsum = find_value(&program, cfg, |definition| match definition {
            HighLevel::Arith(Arith::Add { result, .. }) => Some(SSAValue::from(*result)),
            _ => None,
        });

        assert!(
            result.fact(result.root(), x) != Some(&Demand::Live),
            "an ignored call demands nothing"
        );
        assert!(
            result.fact(result.root(), constant_result(&program, cfg, 0)) == Some(&Demand::Live)
        );
        assert!(
            result.fact(result.root(), unused) != Some(&Demand::Live),
            "the call result is unused"
        );
        assert!(
            result.fact(result.root(), y) != Some(&Demand::Live),
            "pure add with dead result"
        );
        assert!(result.fact(result.root(), deadsum) != Some(&Demand::Live));
    }
}

// ===========================================================================
// Classic (dense, per-point) liveness through the toy language's total dense
// frame: arm-join for `scf.if`, the loop-carried fixpoint for `scf.for`, and
// per-point reconstruction inside structured bodies. Runs on the finalized IR
// alone — no demand pre-pass.
// ===========================================================================

mod dense {
    use kirin::prelude::{CFG, CompileStage, Program, SSAValue};
    use kirin_arith::{Arith, ArithValue};
    use kirin_interpreter::{Body, Callee, ProgramPoint};
    use kirin_liveness::LiveSet;
    use kirin_scf::StructuredControlFlow;

    use super::demand::{FOR_CARRIED_DEMAND, IF_DEAD_RESULT};
    use super::demand::{
        constant_result, entry_params, find_statement, find_value, parse, source_root,
    };
    use crate::interpreter::{ToyDenseLiveness, ToyLiveness};
    use crate::language::HighLevel;
    use crate::stage::Stage;

    /// Run classic dense liveness with the toy total frame, returning the
    /// analyzed root's CFG alongside the result.
    fn analyze_dense_toy(
        program: &Program<Stage>,
        caller_stage: CompileStage,
        callee: Callee,
    ) -> (ToyLiveness, CFG) {
        let engine: ToyDenseLiveness<'_> = ToyDenseLiveness::<_>::new(program);
        let analyzed = engine
            .analyze(caller_stage, callee)
            .expect("analysis succeeds");
        let root = *analyzed.root();
        let Body::CFG(cfg) = root.body(program).expect("analyzed root has a body") else {
            panic!("expected analysis root to resolve to a CFG, got {root:?}");
        };
        (analyzed, cfg)
    }

    fn live_set(values: &[SSAValue]) -> LiveSet {
        values.iter().copied().collect()
    }

    /// Per-point sets inside an `scf.if` arm follow classic semantics: the
    /// yield's operand is live after its def even though the result is dead.
    /// (The strong view is the `dense ∩ demanded` composition, covered in
    /// kirin-liveness — no demand pass runs here.)
    #[test]
    fn dense_per_point_inside_scf_if_arm() {
        let program = parse(IF_DEAD_RESULT);
        let (caller_stage, callee) = source_root(&program, "if_dead");
        let (dense, cfg) = analyze_dense_toy(&program, caller_stage, callee);

        let cond = entry_params(&program, cfg)[0];
        let a = constant_result(&program, cfg, 1);
        let a_const = find_statement(&program, cfg, |definition| match definition {
            HighLevel::Constant(constant) => constant.value == ArithValue::I64(1),
            _ => None::<()>.is_some(),
        });

        // Classic: after `%a = constant 1`, %a is live (the yield uses it)
        // and %cond flows through the arm; before it, %a is killed.
        assert_eq!(
            dense.fact(dense.root(), ProgramPoint::After(a_const)),
            Some(&live_set(&[cond, a]))
        );
        assert_eq!(
            dense.fact(dense.root(), ProgramPoint::Before(a_const)),
            Some(&live_set(&[cond]))
        );

        // The if's dead result is not live after it because nothing uses it;
        // before it, only the condition survives the arm join.
        let if_stmt = find_statement(&program, cfg, |definition| {
            matches!(definition, HighLevel::Structured(_))
        });
        assert_eq!(
            dense.fact(dense.root(), ProgramPoint::Before(if_stmt)),
            Some(&live_set(&[cond]))
        );

        let then_block = find_value(&program, cfg, |definition| match definition {
            HighLevel::Structured(StructuredControlFlow::If(if_op)) => Some(if_op.then_block()),
            _ => None,
        });
        assert_eq!(
            dense.fact(dense.root(), ProgramPoint::BlockEntry(then_block)),
            Some(&live_set(&[cond]))
        );
        assert_eq!(
            dense.fact(dense.root(), ProgramPoint::BlockExit(then_block)),
            Some(&live_set(&[cond]))
        );
    }

    const IF_ARMS_DIFFERENT_USES: &str = r#"
stage @source fn @if_arms(i64, i64, i64) -> i64;

specialize @source fn @if_arms(i64, i64, i64) -> i64 cfg {
  ^entry(%cond: i64, %x: i64, %y: i64) {
    %r = if %cond then block ^then() {
      yield %x;
    } else block ^else() {
      yield %y;
    } -> i64;
    ret %r;
  }
}
"#;

    /// The scf.if liveness frame walks BOTH arms backward and joins their
    /// live-entry states: the arms use different SSA values (%x vs %y), so
    /// the state before the `if` must contain the condition and both.
    #[test]
    fn dense_scf_if_joins_both_arm_entries() {
        let program = parse(IF_ARMS_DIFFERENT_USES);
        let (caller_stage, callee) = source_root(&program, "if_arms");
        let (dense, cfg) = analyze_dense_toy(&program, caller_stage, callee);

        let params = entry_params(&program, cfg);
        let (cond, x, y) = (params[0], params[1], params[2]);
        let if_stmt = find_statement(&program, cfg, |definition| {
            matches!(definition, HighLevel::Structured(_))
        });
        let r = find_value(&program, cfg, |definition| match definition {
            HighLevel::Structured(_) => {
                use kirin::prelude::HasResults;
                definition.results().next().map(|v| SSAValue::from(*v))
            }
            _ => None,
        });

        // After the if only its result matters; before it, the then-arm
        // contributed %x, the else-arm %y, and the rule genned %cond.
        assert_eq!(
            dense.fact(dense.root(), ProgramPoint::After(if_stmt)),
            Some(&live_set(&[r]))
        );
        assert_eq!(
            dense.fact(dense.root(), ProgramPoint::Before(if_stmt)),
            Some(&live_set(&[cond, x, y]))
        );
    }

    /// The scf.for dense frame iterates the body walk to the loop-carried
    /// fixpoint: the yield slot is live after the add (carried into the next
    /// iteration), the carried parameter is live before it, and the state
    /// before the loop is exactly bounds + initial values.
    #[test]
    fn dense_loop_carried_fixpoint() {
        let program = parse(FOR_CARRIED_DEMAND);
        let (caller_stage, callee) = source_root(&program, "loop_sum");
        let (dense, cfg) = analyze_dense_toy(&program, caller_stage, callee);

        let params = entry_params(&program, cfg);
        let (lo, hi, step) = (params[0], params[1], params[2]);
        let init = constant_result(&program, cfg, 0);
        let one = constant_result(&program, cfg, 1);
        let (next, acc) = find_value(&program, cfg, |definition| match definition {
            HighLevel::Arith(Arith::Add { lhs, result, .. }) => {
                Some((SSAValue::from(*result), *lhs))
            }
            _ => None,
        });
        let for_stmt = find_statement(&program, cfg, |definition| {
            matches!(definition, HighLevel::Structured(_))
        });
        let add_stmt = find_statement(&program, cfg, |definition| {
            matches!(definition, HighLevel::Arith(Arith::Add { .. }))
        });
        let sum = find_value(&program, cfg, |definition| match definition {
            HighLevel::Structured(_) => {
                use kirin::prelude::HasResults;
                definition.results().next().map(|r| SSAValue::from(*r))
            }
            _ => None,
        });

        // Around the loop.
        assert_eq!(
            dense.fact(dense.root(), ProgramPoint::After(for_stmt)),
            Some(&live_set(&[sum]))
        );
        assert_eq!(
            dense.fact(dense.root(), ProgramPoint::Before(for_stmt)),
            Some(&live_set(&[lo, hi, step, init]))
        );

        // Inside the body, at the stable iteration: the carried param and the
        // constant are live before the add; the yield slot is live after it
        // (it feeds the next iteration through the carry).
        assert_eq!(
            dense.fact(dense.root(), ProgramPoint::Before(add_stmt)),
            Some(&live_set(&[lo, hi, step, init, acc, one]))
        );
        assert_eq!(
            dense.fact(dense.root(), ProgramPoint::After(add_stmt)),
            Some(&live_set(&[lo, hi, step, init, next]))
        );
    }
}
