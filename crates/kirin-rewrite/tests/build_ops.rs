//! Ops a rewrite body builds with `create![..]`: which rules [`RuleSet`]
//! accepts.

use kirin::prelude::*;
use kirin_arith::{Arith, ArithType};
use kirin_ir::{BuilderSSAKind, Placeholder};
use kirin_rewrite::{PatternRule, RuleErrorKind, RuleSet};
use kirin_test_languages::ArithFunctionLanguage as L;
use kirin_wildcard::{Hole, Pattern, PatternLanguage, Replace, Rewrite, rewrite_rule};

type Stage = BuilderStageInfo<PatternLanguage<L>>;

/// `x - (-y)` is `x + y`.
#[rewrite_rule(language = L)]
fn sub_of_neg() {
    let n = op![Arith::neg(y)];
    let r = op![Arith::sub(x, n)];
    rewrite!(r, {
        let s = create![Arith::add(x, y) -> ArithType::I64];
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
    let n = op![Arith::neg(y)];
    let r = op![Arith::sub(x, n)];
    rewrite!(r, {
        let z = same(y);
        let s = create![Arith::add(x, z) -> ArithType::I64];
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
        .definition(PatternLanguage::<L>::Op(L::from(Arith::new_neg(x, r))))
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
        .definition(PatternLanguage::<L>::Op(L::from(Arith::new_neg(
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
fn rules_building_ops_are_accepted() {
    let rules = RuleSet::build(|stage| vec![sub_of_neg(stage), sub_of_neg_through_a_native(stage)]);
    assert!(rules.is_ok(), "{:?}", rules.err());
}

#[test]
fn a_built_operand_read_before_its_op_is_built_rejects_the_rule() {
    // A result of an op the body builds after it.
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
fn a_built_op_with_a_body_rejects_the_rule() {
    let kind = rejection(|stage| {
        neg_rewritten_by(stage, |stage, x, r| {
            let entry = stage.block().new();
            let body = stage.cfg().add_block(entry).new();
            let function = stage
                .statement()
                .definition(PatternLanguage::<L>::Op(L::Function {
                    body,
                    sig: Signature::new(vec![], ArithType::placeholder(), ()),
                }))
                .new();
            vec![function, Replace::<ArithType>::new(stage, r, x).id]
        })
    });
    assert_eq!(kind, RuleErrorKind::BuiltOpWithBodies { position: 0 });
}
