//! Statements with a list field, matched with a list `[..]` of values: a
//! `func.return`.

use kirin::prelude::*;
use kirin_arith::Arith;
use kirin_function::Return;
use kirin_rewrite::{DriverError, RewriteDriver, RuleSet};
use kirin_test_languages::ArithFunctionLanguage as L;
use kirin_wildcard::rewrite_rule;

/// `ret -(-x)` is `ret x`.
#[rewrite_rule(language = L)]
fn return_of_double_neg() {
    let a = match_stmt![Arith::neg(x)];
    let r = match_stmt![Arith::neg(a)];
    let k @ () = match_stmt![Return::r#return([r])];
    rewrite!(k, {
        replace!(r, x);
    })
}

/// [`return_of_double_neg`] for a `ret` of two values, which a `ret` of one
/// value does not match.
#[rewrite_rule(language = L)]
fn return_of_double_neg_and_another() {
    let a = match_stmt![Arith::neg(x)];
    let r = match_stmt![Arith::neg(a)];
    let k @ () = match_stmt![Return::r#return([r, _])];
    rewrite!(k, {
        replace!(r, x);
    })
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

/// `ret -(-%x)`.
const RETURN_OF_DOUBLE_NEG: &str = "stage @s fn @f(i64) -> i64;
specialize @s fn @f(i64) -> i64 cfg {
  ^entry(%x: i64) {
    %a = neg %x -> i64;
    %r = neg %a -> i64;
    ret %r;
  }
}
";

#[test]
fn a_list_matches_the_values_of_a_return() {
    let rules = RuleSet::build(|stage| vec![return_of_double_neg(stage)]).unwrap();
    assert_eq!(
        run(&rules, RETURN_OF_DOUBLE_NEG).unwrap(),
        "stage @s fn @f(i64) -> i64;
specialize @s fn @f (i64) -> i64 {
  ^entry(%x: i64) {
    ret %x;
  }
}"
    );
}

#[test]
fn a_list_matches_only_as_many_values() {
    let rules = RuleSet::build(|stage| vec![return_of_double_neg_and_another(stage)]).unwrap();
    let printed = run(&rules, RETURN_OF_DOUBLE_NEG).unwrap();
    assert!(printed.contains("ret %r;"), "{printed}");
}
