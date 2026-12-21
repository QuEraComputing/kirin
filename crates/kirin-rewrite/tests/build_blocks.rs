//! Statements a rewrite body builds with blocks, written in `create![..]`:
//! which rules [`RuleSet`] accepts, and what the driver builds.

use kirin::prelude::*;
use kirin_arith::{Arith, ArithType};
use kirin_ir::{BuilderSSAKind, Placeholder};
use kirin_rewrite::{
    DriverError, PatternRule, RewriteDriver, RewriteSummary, RuleErrorKind, RuleSet,
};
use kirin_scf::{For, If, Yield};
use kirin_test_languages::ScfFunctionLanguage as L;
use kirin_wildcard::{Hole, Pattern, PatternLanguage, Replace, Rewrite, Skip, rewrite_rule};

/// Replaces a `neg` with a loop whose body holds an `scf.if`: the `if` reads
/// the loop variable, and its arms read a value the body computed before it.
#[rewrite_rule(language = L)]
fn neg_to_loop() {
    let r = match_stmt![Arith::neg(x)];
    rewrite!(r, {
        let [s] = create![For::r#for(x, x, x, [x], |i, acc| {
            let n = create![Arith::add(acc, i)];
            let [t] = create![If::r#if(i, { create![Yield::r#yield([n])] }, {
                create![Yield::r#yield([acc])]
            },)];
            create![Yield::r#yield([t])]
        })];
        replace!(r, s);
    })
}

/// Replaces a `neg` with an `scf.if` whose then arm yields the `neg`'s own
/// result: a statement in a built block reads the root.
#[rewrite_rule(language = L)]
fn neg_to_if_yielding_the_root() {
    let r = match_stmt![Arith::neg(x)];
    rewrite!(r, {
        let [s] = create![If::r#if(x, { create![Yield::r#yield([r])] }, {
            create![Yield::r#yield([x])]
        },)];
        replace!(r, s);
    })
}

/// Replaces an `add` with a loop whose body holds an `scf.if`, like
/// [`neg_to_loop`], where the then arm yields `-(-i)`, as a lowering leaves
/// for [`double_neg`] to clean up. Neither rule builds an `add`.
#[rewrite_rule(language = L)]
fn add_to_loop() {
    let r = match_stmt![Arith::add(x, y)];
    rewrite!(r, {
        let [s] = create![For::r#for(x, x, x, [y], |i, acc| {
            let m = create![Arith::neg(i)];
            let n = create![Arith::neg(m)];
            let [t] = create![If::r#if(i, { create![Yield::r#yield([n])] }, {
                create![Yield::r#yield([acc])]
            },)];
            create![Yield::r#yield([t])]
        })];
        replace!(r, s);
    })
}

/// `-(-x)` is `x`.
#[rewrite_rule(language = L)]
fn double_neg() {
    let n = match_stmt![Arith::neg(x)];
    let r = match_stmt![Arith::neg(n)];
    rewrite!(r, {
        replace!(r, x);
    })
}

/// A block with a terminator before its last statement.
#[rewrite_rule(language = L)]
fn terminator_in_block() {
    let r = match_stmt![Arith::neg(x)];
    rewrite!(r, {
        let [s] = create![If::r#if(
            x,
            {
                let () = create![Yield::r#yield([x])];
                create![Yield::r#yield([x])]
            },
            { create![Yield::r#yield([x])] },
        )];
        replace!(r, s);
    })
}

/// The kind of the error building a rule set of `rule` fails with.
fn rejection(
    rule: impl FnOnce(&mut BuilderStageInfo<PatternLanguage<L>>) -> PatternRule<L>,
) -> RuleErrorKind {
    RuleSet::build(|stage| vec![rule(stage)])
        .err()
        .expect("the rule is rejected")
        .kind
}

#[test]
fn rules_building_blocks_are_accepted() {
    let rules = RuleSet::build(|stage| vec![neg_to_loop(stage)]);
    assert!(rules.is_ok(), "{:?}", rules.err());
}

#[test]
fn a_terminator_before_the_end_of_a_block_rejects_the_rule() {
    assert_eq!(
        rejection(terminator_in_block),
        RuleErrorKind::TerminatorInBlock { position: 0 }
    );
}

/// A block whose last statement is not a terminator. `#[rewrite_rule]`
/// cannot write this, as the last `create![..]` of a block binds no results;
/// a rule built by hand can.
#[test]
fn a_block_not_ending_in_a_terminator_rejects_the_rule() {
    let kind = rejection(|stage| {
        neg_rewritten_to_if(stage, |stage, x| {
            let block = stage.block().new();
            let t = result(stage, stage.statement_arena().next_id());
            let neg = stage
                .statement()
                .definition(PatternLanguage::<L>::stmt(Arith::new_neg(x, t)))
                .new();
            stage.attach_statements_to_block(block, &[neg], None);
            (block, arm(stage, x))
        })
    });
    assert_eq!(kind, RuleErrorKind::BlockWithoutTerminator { position: 0 });
}

/// A block ending in a `skip`, a wildcard terminator, which fills the
/// block's terminator slot. `#[rewrite_rule]` cannot write this; a rule built
/// by hand can.
#[test]
fn a_block_ending_in_a_wildcard_terminator_rejects_the_rule() {
    let kind = rejection(|stage| {
        neg_rewritten_to_if(stage, |stage, x| {
            let skip = Skip::<ArithType>::new(stage).id;
            let block = stage.block().terminator(skip).new();
            (block, arm(stage, x))
        })
    });
    assert_eq!(kind, RuleErrorKind::WildcardInBlock { position: 0 });
}

/// A block holding a hole before its `yield`. `#[rewrite_rule]` cannot
/// write this, as a block holds only `create![..]`; a rule built by hand
/// can.
#[test]
fn a_block_holding_a_wildcard_statement_rejects_the_rule() {
    let kind = rejection(|stage| {
        neg_rewritten_to_if(stage, |stage, x| {
            let block = stage.block().new();
            let hole = Hole::<ArithType>::new(stage);
            let r#yield = stage
                .statement()
                .definition(PatternLanguage::<L>::stmt(Yield::new_yield(vec![
                    hole.result.into(),
                ])))
                .new();
            stage.attach_statements_to_block(block, &[hole.id, r#yield], None);
            (block, arm(stage, x))
        })
    });
    assert_eq!(kind, RuleErrorKind::WildcardInBlock { position: 0 });
}

/// A statement in a block reading an argument of a block that does not
/// enclose it. `#[rewrite_rule]` cannot write this, since a block's names
/// are visible only inside it; a rule built by hand can.
#[test]
fn a_block_reading_an_argument_of_another_block_rejects_the_rule() {
    let kind = rejection(|stage| {
        neg_rewritten_to_if(stage, |stage, x| {
            let other = stage.block().argument(ArithType::placeholder()).new();
            let foreign: SSAValue = stage
                .block_arena()
                .get(other)
                .expect("the block was just built")
                .arguments()[0]
                .into();
            (arm(stage, foreign), arm(stage, x))
        })
    });
    assert_eq!(kind, RuleErrorKind::UnboundOperand { position: 0 });
}

/// A statement in a block reading a result built in a sibling block: the
/// else arm yields a value the then arm computes. `#[rewrite_rule]` cannot
/// write this, since a block's names are visible only inside it; a rule built
/// by hand can.
#[test]
fn a_block_reading_a_result_of_a_sibling_block_rejects_the_rule() {
    let kind = rejection(|stage| {
        neg_rewritten_to_if(stage, |stage, x| {
            let then_body = stage.block().new();
            let n = result(stage, stage.statement_arena().next_id());
            let neg = stage
                .statement()
                .definition(PatternLanguage::<L>::stmt(Arith::new_neg(x, n)))
                .new();
            let r#yield = stage
                .statement()
                .definition(PatternLanguage::<L>::stmt(Yield::new_yield(vec![n.into()])))
                .new();
            stage.attach_statements_to_block(then_body, &[neg, r#yield], None);
            (then_body, arm(stage, n.into()))
        })
    });
    assert_eq!(kind, RuleErrorKind::UnboundOperand { position: 0 });
}

/// Run `rules` over `source`, a program of stage `@s`: the printed result and
/// the summary of the run, or the error.
fn run(rules: &RuleSet<L>, source: &str) -> Result<(String, RewriteSummary), DriverError> {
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
    let summary = outcome.expect("the pass ran")?;
    Ok((program.sprint(), summary))
}

#[test]
fn the_driver_builds_the_blocks_of_a_built_statement() {
    let rules = RuleSet::build(|stage| vec![neg_to_loop(stage)]).unwrap();
    let source = "stage @s fn @f(i64) -> i64;
specialize @s fn @f(i64) -> i64 cfg {
  ^entry(%x: i64) {
    %r = neg %x -> i64;
    ret %r;
  }
}
";
    assert_eq!(
        run(&rules, source).unwrap().0,
        "stage @s fn @f(i64) -> i64;
specialize @s fn @f (i64) -> i64 {
  ^entry(%x: i64) {
    %6 = for %x .. %x step %x iter_args(%x) do block ^2(%2: i64, %3: i64) {
      %4 = add %3, %2 -> i64;
      %5 = if %2 then block ^3 {
        yield %4;
      } else block ^4 {
        yield %3;
      } -> i64;
      yield %5;
    } -> i64;
    ret %6;
  }
}"
    );
}

/// The built `if` would go before the root, so its arm would read `%r` ahead
/// of its definition. The read is inside a block, so this fails only if the
/// rule check carries it up from the block to the built statement.
#[test]
fn a_block_reading_the_root_in_a_block_fails_the_run() {
    let rules = RuleSet::build(|stage| vec![neg_to_if_yielding_the_root(stage)]).unwrap();
    let source = "stage @s fn @f(i64) -> i64;
specialize @s fn @f(i64) -> i64 cfg {
  ^entry(%x: i64) {
    %r = neg %x -> i64;
    ret %r;
  }
}
";
    let error = run(&rules, source).unwrap_err();
    assert!(
        matches!(&error, DriverError::BuiltReadsRoot { rule, .. } if rule == "neg_to_if_yielding_the_root"),
        "{error:?}"
    );
}

/// A rule matching statements in a block another rule builds applies in the
/// sweep that builds it: the first sweep builds the loop and turns its
/// `-(-i)` into `i`, and the second changes nothing.
#[test]
fn statements_in_built_blocks_are_visited_in_the_sweep_that_builds_them() {
    let rules = RuleSet::build(|stage| vec![add_to_loop(stage), double_neg(stage)]).unwrap();
    let source = "stage @s fn @f(i64, i64) -> i64;
specialize @s fn @f(i64, i64) -> i64 cfg {
  ^entry(%x: i64, %y: i64) {
    %r = add %x, %y -> i64;
    ret %r;
  }
}
";
    let (printed, summary) = run(&rules, source).unwrap();
    assert_eq!(
        printed,
        "stage @s fn @f(i64, i64) -> i64;
specialize @s fn @f (i64, i64) -> i64 {
  ^entry(%x: i64, %y: i64) {
    %8 = for %x .. %x step %x iter_args(%y) do block ^2(%3: i64, %4: i64) {
      %7 = if %3 then block ^3 {
        yield %3;
      } else block ^4 {
        yield %4;
      } -> i64;
      yield %7;
    } -> i64;
    ret %8;
  }
}"
    );
    assert_eq!(summary.sweeps, 2);
}

/// A rule built by hand: `%r = neg %x` rewritten to `%s = if %x`, whose then
/// and else arms `arms` builds from `%x`.
fn neg_rewritten_to_if(
    stage: &mut BuilderStageInfo<PatternLanguage<L>>,
    arms: impl FnOnce(&mut BuilderStageInfo<PatternLanguage<L>>, SSAValue) -> (Block, Block),
) -> PatternRule<L> {
    let hole = Hole::<ArithType>::new(stage);
    let x = SSAValue::from(hole.result);
    let r = result(stage, stage.statement_arena().next_id());
    let neg = stage
        .statement()
        .definition(PatternLanguage::<L>::stmt(Arith::new_neg(x, r)))
        .new();
    let (then_body, else_body) = arms(stage, x);
    let s = result(stage, stage.statement_arena().next_id());
    let r#if = stage
        .statement()
        .definition(PatternLanguage::<L>::stmt(If::new_if(
            x,
            then_body,
            else_body,
            vec![s],
        )))
        .new();
    let replace = Replace::<ArithType>::new(stage, r, s).id;
    let rw = stage.block().stmt(r#if).stmt(replace).new();
    let rewrite = Rewrite::<ArithType>::new(stage, neg, rw).id;
    let body = stage
        .block()
        .stmt(hole.id)
        .stmt(neg)
        .terminator(rewrite)
        .new();
    let name = stage.symbol_table_mut().intern("neg".to_string());
    PatternRule::new(Pattern::<ArithType>::new(stage, name, body).id)
}

/// A new result of `stmt`, which is about to be built.
fn result(stage: &mut BuilderStageInfo<PatternLanguage<L>>, stmt: Statement) -> ResultValue {
    let value: SSAValue = stage
        .ssa()
        .ty(ArithType::placeholder())
        .kind(BuilderSSAKind::Result(stmt, 0))
        .new();
    value.into()
}

/// A block holding only `yield value`, as the pattern holds a block written
/// in `create![..]`: the `yield` is the last statement of its chain.
fn arm(stage: &mut BuilderStageInfo<PatternLanguage<L>>, value: SSAValue) -> Block {
    let block = stage.block().new();
    let r#yield = stage
        .statement()
        .definition(PatternLanguage::<L>::stmt(Yield::new_yield(vec![value])))
        .new();
    stage.attach_statements_to_block(block, &[r#yield], None);
    block
}
