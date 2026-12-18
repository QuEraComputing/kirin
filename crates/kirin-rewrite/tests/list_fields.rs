//! Statements with a list field, matched and built with a list `[..]` of
//! values: the arguments of `func.return` and `tuple.new_tuple`, and the
//! results of `tuple.unpack`.

use kirin::ir::Embed;
use kirin::prelude::*;
use kirin_arith::{Arith, ArithType};
use kirin_function::Return;
use kirin_rewrite::{DriverError, RewriteDriver, RuleSet};
use kirin_test_languages::ScfFunctionLanguage as L;
use kirin_tuple::{NewTuple, Tuple, Unpack};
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

/// `unpack (new_tuple x, y)` is `x, y`: a list of arguments and a list of
/// results.
#[rewrite_rule(language = L)]
fn unpack_of_new_tuple() {
    let t = match_stmt![NewTuple::new_tuple([x, y])];
    let u @ [a, b] = match_stmt![Unpack::unpack(t)];
    rewrite!(u, {
        replace!(a, x);
        replace!(b, y);
    })
}

/// [`unpack_of_new_tuple`] for any language holding both statements. They
/// sit in the dialect `Tuple`, so the rule bounds them with `Embed` rather
/// than bounding its language with `From`, which reaches only `Tuple` itself.
#[rewrite_rule(language = Lang)]
fn unpack_of_new_tuple_in_any_language<Lang, R1, R2>()
where
    NewTuple<Lang::Type>: Embed<Lang, R1>,
    Unpack<Lang::Type>: Embed<Lang, R2>,
{
    let t = match_stmt![NewTuple::new_tuple([x, y])];
    let u @ [a, b] = match_stmt![Unpack::unpack(t)];
    rewrite!(u, {
        replace!(a, x);
        replace!(b, y);
    })
}

/// A `ret` of an `unpack`'s two results in order returns them swapped,
/// through a second `unpack` built with a list of results. The new `ret`
/// returns them out of order, so the rule does not match it again.
#[rewrite_rule(language = L)]
fn swap_returned_unpack() {
    let [a, b] = match_stmt![Unpack::unpack(t)];
    let k @ () = match_stmt![Return::r#return([a, b])];
    rewrite!(k, {
        let [c, d] = create![Unpack::unpack(t)];
        replace!(a, d);
        replace!(b, c);
    })
}

/// An `unpack` with no results is erased: `let s @ []` binds a statement
/// whose list of results is empty.
#[rewrite_rule(language = L)]
fn erase_empty_unpack() {
    let s @ [] = match_stmt![Unpack::unpack(t)];
    erase!(s)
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

/// `new_tuple(%x, %y)` unpacked and returned.
const UNPACK_OF_NEW_TUPLE: &str = "stage @s fn @f(i64, i64) -> i64, i64;
specialize @s fn @f(i64, i64) -> i64, i64 cfg {
  ^entry(%x: i64, %y: i64) {
    %t = new_tuple(%x, %y) -> i64;
    %a, %b = unpack %t -> i64, i64;
    ret %a, %b;
  }
}
";

#[test]
fn lists_match_the_arguments_and_results_of_tuple_statements() {
    let rules = RuleSet::build(|stage| vec![unpack_of_new_tuple(stage)]).unwrap();
    let printed = run(&rules, UNPACK_OF_NEW_TUPLE).unwrap();
    assert!(printed.contains("ret %x, %y;"), "{printed}");
}

/// The generic rule, given the language, rewrites as the concrete one does.
#[test]
fn a_generic_rule_names_statements_inside_a_dialect() {
    let rules = RuleSet::build(|stage| vec![unpack_of_new_tuple_in_any_language::<L, _, _>(stage)])
        .unwrap();
    let printed = run(&rules, UNPACK_OF_NEW_TUPLE).unwrap();
    assert!(printed.contains("ret %x, %y;"), "{printed}");
}

#[test]
fn create_builds_a_statement_with_a_list_of_results() {
    let rules = RuleSet::build(|stage| vec![swap_returned_unpack(stage)]).unwrap();
    assert_eq!(
        run(&rules, UNPACK_OF_NEW_TUPLE).unwrap(),
        "stage @s fn @f(i64, i64) -> i64, i64;
specialize @s fn @f (i64, i64) -> i64, i64 {
  ^entry(%x: i64, %y: i64) {
    %t = new_tuple(%x, %y) -> i64;
    %5, %6 = unpack %t -> i64, i64;
    ret %6, %5;
  }
}"
    );
}

#[test]
fn an_empty_list_matches_no_results() {
    let rules = RuleSet::build(|stage| vec![erase_empty_unpack(stage)]).unwrap();
    let printed = run(
        &rules,
        "stage @s fn @f(i64) -> i64;
specialize @s fn @f(i64) -> i64 cfg {
  ^entry(%x: i64) {
    unpack %x ->;
    ret %x;
  }
}
",
    )
    .unwrap();
    assert!(!printed.contains("unpack"), "{printed}");
}

/// `Tuple` wrapped in a `#[wraps]` struct.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect)]
#[kirin(builders, type = ArithType, crate = kirin::ir)]
#[wraps]
struct DecoratedTuple(Tuple<ArithType>);

/// A language holding `Tuple`'s statements through [`DecoratedTuple`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect)]
#[kirin(builders, type = ArithType, crate = kirin::ir)]
enum DecoratedLanguage {
    #[wraps]
    Tuple(DecoratedTuple),
}

/// [`unpack_of_new_tuple`] in [`DecoratedLanguage`].
#[rewrite_rule(language = DecoratedLanguage)]
fn unpack_of_new_tuple_through_a_struct() {
    let t = match_stmt![NewTuple::new_tuple([x, y])];
    let u @ [a, b] = match_stmt![Unpack::unpack(t)];
    rewrite!(u, {
        replace!(a, x);
        replace!(b, y);
    })
}

#[test]
fn a_rule_names_statements_through_a_wraps_struct() {
    RuleSet::<DecoratedLanguage>::build(|stage| vec![unpack_of_new_tuple_through_a_struct(stage)])
        .unwrap();
}

/// A language holding `Tuple` without `#[kirin(builders)]`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect)]
#[kirin(type = ArithType, crate = kirin::ir)]
enum NoBuildersLanguage {
    #[wraps]
    Tuple(Tuple<ArithType>),
}

/// [`unpack_of_new_tuple`] in [`NoBuildersLanguage`].
#[rewrite_rule(language = NoBuildersLanguage)]
fn unpack_of_new_tuple_without_builders() {
    let t = match_stmt![NewTuple::new_tuple([x, y])];
    let u @ [a, b] = match_stmt![Unpack::unpack(t)];
    rewrite!(u, {
        replace!(a, x);
        replace!(b, y);
    })
}

#[test]
fn a_rule_names_statements_in_a_language_without_builders() {
    RuleSet::<NoBuildersLanguage>::build(|stage| vec![unpack_of_new_tuple_without_builders(stage)])
        .unwrap();
}
