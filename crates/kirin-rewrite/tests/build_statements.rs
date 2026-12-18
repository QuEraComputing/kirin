//! Statements a rewrite body builds with `create![..]`: which rules [`RuleSet`]
//! accepts, and what the driver builds.

use kirin::prelude::*;
use kirin_arith::{Arith, ArithType};
use kirin_function::{Call, Return};
use kirin_ir::{BuilderSSAKind, Placeholder};
use kirin_rewrite::{DriverError, PatternRule, RewriteDriver, RuleErrorKind, RuleSet};
use kirin_test_languages::{ArithFunctionLanguage as L, GraphFunctionLanguage as G};
use kirin_wildcard::{Hole, Pattern, PatternLanguage, Replace, Rewrite, rewrite_rule};

type Stage = BuilderStageInfo<PatternLanguage<L>>;

/// `x - (-y)` is `x + y`.
#[rewrite_rule(language = L)]
fn sub_of_neg() {
    let n = match_stmt![Arith::neg(y)];
    let r = match_stmt![Arith::sub(x, n)];
    rewrite!(r, {
        let s = create![Arith::add(x, y)];
        replace!(r, s);
    })
}

/// Returns `y`, standing in for a native function computing a value.
fn same(_rewriter: &mut Rewriter<'_, L>, y: SSAValue) -> SSAValue {
    y
}

/// `x - (-y)` is `x + y`, with `y` passed through the native `same`.
#[rewrite_rule(language = L)]
fn sub_of_neg_through_a_native() {
    let n = match_stmt![Arith::neg(y)];
    let r = match_stmt![Arith::sub(x, n)];
    rewrite!(r, {
        let z = same(y);
        let s = create![Arith::add(x, z)];
        replace!(r, s);
    })
}

/// A new result of `stmt`, which is about to be built.
fn result(stage: &mut Stage, stmt: Statement) -> ResultValue {
    let value: SSAValue = stage
        .ssa()
        .ty(ArithType::placeholder())
        .kind(BuilderSSAKind::Result(stmt, 0))
        .new();
    value.into()
}

/// A pattern `%r = neg %x` whose rewrite body is the statements `body`
/// builds from `%x` and `%r`, as a rule built without `#[rewrite_rule]`
/// could be.
fn neg_rewritten_by(
    stage: &mut Stage,
    body: impl FnOnce(&mut Stage, SSAValue, ResultValue) -> Vec<Statement>,
) -> Statement {
    let hole = Hole::<ArithType>::new(stage);
    let x = SSAValue::from(hole.result);
    let r = result(stage, stage.statement_arena().next_id());
    let neg = stage
        .statement()
        .definition(PatternLanguage::<L>::Statement(L::from(Arith::new_neg(
            x, r,
        ))))
        .new();
    let stmts = body(stage, x, r);
    let rw = stmts
        .into_iter()
        .fold(stage.block(), |block, stmt| block.stmt(stmt))
        .new();
    let rewrite = Rewrite::<ArithType>::new(stage, neg, rw).id;
    let bb = stage
        .block()
        .stmt(hole.id)
        .stmt(neg)
        .terminator(rewrite)
        .new();
    let name = stage.symbol_table_mut().intern("neg".to_string());
    Pattern::<ArithType>::new(stage, name, bb).id
}

/// `%s = neg %operand`, built in a rewrite body, and `%s`.
fn built_neg(stage: &mut Stage, operand: SSAValue) -> (Statement, ResultValue) {
    let s = result(stage, stage.statement_arena().next_id());
    let stmt = stage
        .statement()
        .definition(PatternLanguage::<L>::Statement(L::from(Arith::new_neg(
            operand, s,
        ))))
        .new();
    (stmt, s)
}

/// The kind of the error adding `pattern` to a rule set fails with.
fn rejection(build: impl FnOnce(&mut Stage) -> Statement) -> RuleErrorKind {
    RuleSet::build(|stage| vec![PatternRule::new(build(stage))])
        .err()
        .expect("the rule is rejected")
        .kind
}

#[test]
fn rules_building_statements_are_accepted() {
    let rules = RuleSet::build(|stage| vec![sub_of_neg(stage), sub_of_neg_through_a_native(stage)]);
    assert!(rules.is_ok(), "{:?}", rules.err());
}

#[test]
fn a_built_operand_read_before_its_statement_is_built_rejects_the_rule() {
    // A result of a statement the body builds after it.
    let kind = rejection(|stage| {
        neg_rewritten_by(stage, |stage, x, r| {
            // `second` is built first in the arena, but listed after
            // `first`, which reads its result.
            let (second, t) = built_neg(stage, x);
            let (first, s) = built_neg(stage, t.into());
            vec![first, second, Replace::<ArithType>::new(stage, r, s).id]
        })
    });
    assert_eq!(kind, RuleErrorKind::UnboundOperand { position: 0 });
}

#[test]
fn a_built_operand_no_matched_statement_reads_rejects_the_rule() {
    // A built statement reading a hole no matched statement reads, which the match never
    // binds. `#[rewrite_rule]` rejects this; a rule built by hand can have it.
    let kind = rejection(|stage| {
        neg_rewritten_by(stage, |stage, _, r| {
            let unmatched = Hole::<ArithType>::new(stage).result;
            let (neg, s) = built_neg(stage, unmatched.into());
            vec![neg, Replace::<ArithType>::new(stage, r, s).id]
        })
    });
    assert_eq!(kind, RuleErrorKind::UnboundOperand { position: 0 });
}

#[test]
fn a_built_terminator_rejects_the_rule() {
    let kind = rejection(|stage| {
        neg_rewritten_by(stage, |stage, x, r| {
            let ret = stage
                .statement()
                .definition(PatternLanguage::<L>::Statement(L::from(
                    Return::<ArithType>::new_return(vec![x]),
                )))
                .new();
            vec![ret, Replace::<ArithType>::new(stage, r, x).id]
        })
    });
    assert_eq!(kind, RuleErrorKind::BuiltTerminator { position: 0 });
}

#[test]
fn a_built_statement_with_a_cfg_rejects_the_rule() {
    let kind = rejection(|stage| {
        neg_rewritten_by(stage, |stage, x, r| {
            let entry = stage.block().new();
            let body = stage.cfg().add_block(entry).new();
            let function = stage
                .statement()
                .definition(PatternLanguage::<L>::Statement(L::Function {
                    body,
                    sig: Signature::new().returns(ArithType::placeholder()),
                }))
                .new();
            vec![function, Replace::<ArithType>::new(stage, r, x).id]
        })
    });
    assert_eq!(
        kind,
        RuleErrorKind::BuiltStatementWithBodies { position: 0 }
    );
}

/// Run `rules` over `source`, a program of stage `@s`: the printed result,
/// or the error.
fn run(rules: &RuleSet<L>, source: &str) -> Result<String, DriverError> {
    let mut program: Program<StageInfo<L>> = Program::new();
    program.parse(source).expect("the program parses");
    let stage = program.stage_by_name("s").expect("the stage exists");
    let driver = RewriteDriver::new(rules);
    let mut outcome = None;
    let _ = program.run_pass(stage, |rewriter| {
        let result = driver.run(rewriter);
        outcome = Some(result.clone());
        result
    });
    outcome.expect("the pass ran")?;
    Ok(program.sprint())
}

/// `%x - (-%y)`.
const SUB_OF_NEG: &str = "stage @s fn @f(i64, i64) -> i64;
specialize @s fn @f(i64, i64) -> i64 cfg {
  ^entry(%x: i64, %y: i64) {
    %n = neg %y -> i64;
    %r = sub %x, %n -> i64;
    ret %r;
  }
}
";

#[test]
fn a_built_statement_replaces_the_root() {
    let rules = RuleSet::build(|stage| vec![sub_of_neg(stage)]).unwrap();
    assert_eq!(
        run(&rules, SUB_OF_NEG).unwrap(),
        "stage @s fn @f(i64, i64) -> i64;
specialize @s fn @f (i64, i64) -> i64 {
  ^entry(%x: i64, %y: i64) {
    %4 = add %x, %y -> i64;
    ret %4;
  }
}"
    );
}

/// `x - (-y)` is `x + (-(-y))`: each built statement reads the one built before it.
#[rewrite_rule(language = L)]
fn sub_of_neg_through_two_negs() {
    let n = match_stmt![Arith::neg(y)];
    let r = match_stmt![Arith::sub(x, n)];
    rewrite!(r, {
        let m = create![Arith::neg(y)];
        let p = create![Arith::neg(m)];
        let s = create![Arith::add(x, p)];
        replace!(r, s);
    })
}

#[test]
fn a_built_statement_reads_a_statement_built_before_it() {
    let rules = RuleSet::build(|stage| vec![sub_of_neg_through_two_negs(stage)]).unwrap();
    assert_eq!(
        run(&rules, SUB_OF_NEG).unwrap(),
        "stage @s fn @f(i64, i64) -> i64;
specialize @s fn @f (i64, i64) -> i64 {
  ^entry(%x: i64, %y: i64) {
    %4 = neg %y -> i64;
    %5 = neg %4 -> i64;
    %6 = add %x, %5 -> i64;
    ret %6;
  }
}"
    );
}

#[test]
fn a_built_statement_reads_a_native_result() {
    let rules = RuleSet::build(|stage| vec![sub_of_neg_through_a_native(stage)]).unwrap();
    assert_eq!(
        run(&rules, SUB_OF_NEG).unwrap(),
        "stage @s fn @f(i64, i64) -> i64;
specialize @s fn @f (i64, i64) -> i64 {
  ^entry(%x: i64, %y: i64) {
    %4 = add %x, %y -> i64;
    ret %4;
  }
}"
    );
}

/// `x - (-y)` is `x + y`, in a language with graph bodies.
#[rewrite_rule(language = G)]
fn graph_sub_of_neg() {
    let n = match_stmt![Arith::neg(y)];
    let r = match_stmt![Arith::sub(x, n)];
    rewrite!(r, {
        let s = create![Arith::add(x, y)];
        replace!(r, s);
    })
}

#[test]
fn a_built_statement_joins_the_graph_of_its_root() {
    let rules = RuleSet::build(|stage| vec![graph_sub_of_neg(stage)]).unwrap();
    let mut program: Program<StageInfo<G>> = Program::new();
    program
        .parse(
            "stage @s fn @f(i64, i64) -> i64;
specialize @s fn @f(i64, i64) -> i64 digraph ^graph(%x: i64, %y: i64) {
  %n = neg %y -> i64;
  %r = sub %x, %n -> i64;
  yield %r;
}
",
        )
        .expect("the program parses");
    let stage = program.stage_by_name("s").expect("the stage exists");
    let driver = RewriteDriver::new(&rules);
    program
        .run_pass(stage, |rewriter| driver.run(rewriter))
        .expect("the pass succeeds");
    assert_eq!(
        program.sprint(),
        "stage @s fn @f(i64, i64) -> i64;
specialize @s fn @f (i64, i64) -> i64 {
  digraph ^graph(%x: i64, %y: i64) {
    %4 = add %x, %y -> i64;
    yield %4;
  }
}"
    );
}

/// `x - (-y)` is `x + d` where `d = -(x + d)`: a built statement reads the root's
/// result, and replacing it closes a cycle.
#[rewrite_rule(language = L)]
fn sub_of_neg_reading_the_root() {
    let n = match_stmt![Arith::neg(y)];
    let r = match_stmt![Arith::sub(x, n)];
    rewrite!(r, {
        let d = create![Arith::neg(r)];
        let s = create![Arith::add(x, d)];
        replace!(r, s);
    })
}

#[test]
fn a_built_statement_reading_the_root_in_a_block_fails_the_run() {
    let rules = RuleSet::build(|stage| vec![sub_of_neg_reading_the_root(stage)]).unwrap();
    let error = run(&rules, SUB_OF_NEG).unwrap_err();
    assert!(
        matches!(&error, DriverError::BuiltReadsRoot { rule, .. } if rule == "sub_of_neg_reading_the_root"),
        "{error:?}"
    );
}

/// [`sub_of_neg_reading_the_root`], in a language with graph bodies.
#[rewrite_rule(language = G)]
fn graph_sub_of_neg_reading_the_root() {
    let n = match_stmt![Arith::neg(y)];
    let r = match_stmt![Arith::sub(x, n)];
    rewrite!(r, {
        let d = create![Arith::neg(r)];
        let s = create![Arith::add(x, d)];
        replace!(r, s);
    })
}

#[test]
fn a_built_statement_reading_the_root_in_a_graph_closes_a_cycle() {
    let rules = RuleSet::build(|stage| vec![graph_sub_of_neg_reading_the_root(stage)]).unwrap();
    let mut program: Program<StageInfo<G>> = Program::new();
    program
        .parse(
            "stage @s fn @f(i64, i64) -> i64;
specialize @s fn @f(i64, i64) -> i64 digraph ^graph(%x: i64, %y: i64) {
  %n = neg %y -> i64;
  %r = sub %x, %n -> i64;
  yield %r;
}
",
        )
        .expect("the program parses");
    let stage = program.stage_by_name("s").expect("the stage exists");
    let driver = RewriteDriver::new(&rules);
    program
        .run_pass(stage, |rewriter| driver.run(rewriter))
        .expect("the pass succeeds");
    assert_eq!(
        program.sprint(),
        "stage @s fn @f(i64, i64) -> i64;
specialize @s fn @f (i64, i64) -> i64 {
  digraph ^graph(%x: i64, %y: i64) {
    %4 = neg %5 -> i64;
    %5 = add %x, %4 -> i64;
    yield %5;
  }
}"
    );
}

/// The named call to `target`, with no arguments or results.
fn named_call(target: Symbol) -> G {
    let mut stage = BuilderStageInfo::<G>::default();
    let call = Call::<ArithType>::build(&mut stage).named(target).insert();
    stage.statement_arena()[call.id].definition().clone()
}

#[test]
fn a_built_statement_naming_a_symbol_the_stage_lacks_fails_the_run() {
    // `create!` takes no symbols, so the rule is built by hand: at a call
    // to `@foo`, build a call to `@bar`.
    let rules = RuleSet::build(|stage| {
        let foo = stage.symbol_table_mut().intern("foo".to_string());
        let bar = stage.symbol_table_mut().intern("bar".to_string());
        let root = stage
            .statement()
            .definition(PatternLanguage::Statement(named_call(foo)))
            .new();
        let built = stage
            .statement()
            .definition(PatternLanguage::Statement(named_call(bar)))
            .new();
        let rewrite_body = stage.block().stmt(built).new();
        let rewrite = Rewrite::<ArithType>::new(stage, root, rewrite_body);
        let body = stage.block().stmt(root).terminator(rewrite.id).new();
        let name = stage.symbol_table_mut().intern("call_bar".to_string());
        vec![PatternRule::new(
            Pattern::<ArithType>::new(stage, name, body).id,
        )]
    })
    .unwrap();

    // The stage has `@foo` but no `@bar`.
    let mut builder = BuilderStageInfo::<G>::default();
    let foo = builder.symbol_table_mut().intern("foo".to_string());
    let root = builder.statement().definition(named_call(foo)).new();
    let mut stage = builder.finalize().unwrap();
    let error = RewriteDriver::new(&rules)
        .run_at(&mut Rewriter::new(&mut stage), root)
        .unwrap_err();
    assert_eq!(
        error,
        DriverError::UnknownSymbol {
            rule: "call_bar".to_string(),
            name: "bar".to_string(),
        }
    );
}
