//! Statements with list fields, matched and built with lists `[..]` of values:
//! `func.return`, `tuple.new_tuple` and `tuple.unpack`.
//!
//! The test programs give tuple values a scalar type, as
//! `tests/roundtrip/tuple.rs` does: the test language's type has no tuple
//! type, and rewriting does not check types.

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

/// Unpacking a tuple that was just built gives back its elements, in order.
#[rewrite_rule(language = L)]
fn unpack_of_new_tuple() {
    let t = match_stmt![NewTuple::new_tuple([a, b])];
    let u @ [x, y] = match_stmt![Unpack::unpack(t)];
    rewrite!(u, {
        replace!(x, a);
        replace!(y, b);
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
    let t = match_stmt![NewTuple::new_tuple([a, b])];
    let u @ [x, y] = match_stmt![Unpack::unpack(t)];
    rewrite!(u, {
        replace!(x, a);
        replace!(y, b);
    })
}

/// The negation of a pair is the pair swapped (for the test's sake). The
/// body builds an `unpack` with a list of results and a `new_tuple` with a
/// list of arguments.
#[rewrite_rule(language = L)]
fn neg_of_pair_swaps_it() {
    let t = match_stmt![NewTuple::new_tuple([_, _])];
    let n = match_stmt![Arith::neg(t)];
    rewrite!(n, {
        let [p, q] = create![Unpack::unpack(t)];
        let s = create![NewTuple::new_tuple([q, p])];
        replace!(n, s);
    })
}

/// The negation of the empty tuple is a new empty tuple: `[]` matches an
/// empty list and builds one.
#[rewrite_rule(language = L)]
fn neg_of_empty_tuple() {
    let t = match_stmt![NewTuple::new_tuple([])];
    let n = match_stmt![Arith::neg(t)];
    rewrite!(n, {
        let e = create![NewTuple::new_tuple([])];
        replace!(n, e);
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

/// `ret` of the unpacked elements of the tuple `(%a, %b)`.
const UNPACK_OF_NEW_TUPLE: &str = "stage @s fn @f(i64, i64) -> i64;
specialize @s fn @f(i64, i64) -> i64 cfg {
  ^entry(%a: i64, %b: i64) {
    %t = new_tuple(%a, %b) -> i64;
    %x, %y = unpack %t -> i64, i64;
    ret %x, %y;
  }
}
";

/// The list of results binds `x` and `y` to `unpack`'s first and second
/// results, so each is replaced by its own element.
#[test]
fn a_list_of_results_binds_each_result_in_order() {
    let rules = RuleSet::build(|stage| vec![unpack_of_new_tuple(stage)]).unwrap();
    assert_eq!(
        run(&rules, UNPACK_OF_NEW_TUPLE).unwrap(),
        "stage @s fn @f(i64, i64) -> i64;
specialize @s fn @f (i64, i64) -> i64 {
  ^entry(%a: i64, %b: i64) {
    ret %a, %b;
  }
}"
    );
}

/// The generic rule, given the language, rewrites as the concrete one does.
#[test]
fn a_generic_rule_names_statements_inside_a_dialect() {
    let rules = RuleSet::build(|stage| vec![unpack_of_new_tuple_in_any_language::<L, _, _>(stage)])
        .unwrap();
    assert_eq!(
        run(&rules, UNPACK_OF_NEW_TUPLE).unwrap(),
        "stage @s fn @f(i64, i64) -> i64;
specialize @s fn @f (i64, i64) -> i64 {
  ^entry(%a: i64, %b: i64) {
    ret %a, %b;
  }
}"
    );
}

/// `ret -(%a, %b)`.
const NEG_OF_PAIR: &str = "stage @s fn @f(i64, i64) -> i64;
specialize @s fn @f(i64, i64) -> i64 cfg {
  ^entry(%a: i64, %b: i64) {
    %t = new_tuple(%a, %b) -> i64;
    %n = neg %t -> i64;
    ret %n;
  }
}
";

/// The built `unpack` gets two results, and the built `new_tuple` reads
/// them in the order the rule lists them, `[q, p]`.
#[test]
fn a_built_statement_takes_and_gives_lists() {
    let rules = RuleSet::build(|stage| vec![neg_of_pair_swaps_it(stage)]).unwrap();
    assert_eq!(
        run(&rules, NEG_OF_PAIR).unwrap(),
        "stage @s fn @f(i64, i64) -> i64;
specialize @s fn @f (i64, i64) -> i64 {
  ^entry(%a: i64, %b: i64) {
    %t = new_tuple (%a, %b) -> i64;
    %4, %5 = unpack %t -> i64, i64;
    %6 = new_tuple (%5, %4) -> i64;
    ret %6;
  }
}"
    );
}

/// `ret -()`, and `ret -(%a)`, which `[]` does not match.
const NEG_OF_EMPTY_TUPLE: &str = "stage @s fn @f(i64) -> i64;
specialize @s fn @f(i64) -> i64 cfg {
  ^entry(%a: i64) {
    %t = new_tuple() -> i64;
    %n = neg %t -> i64;
    %u = new_tuple(%a) -> i64;
    %m = neg %u -> i64;
    ret %n, %m;
  }
}
";

#[test]
fn an_empty_list_matches_and_builds_an_empty_field() {
    let rules = RuleSet::build(|stage| vec![neg_of_empty_tuple(stage)]).unwrap();
    assert_eq!(
        run(&rules, NEG_OF_EMPTY_TUPLE).unwrap(),
        "stage @s fn @f(i64) -> i64;
specialize @s fn @f (i64) -> i64 {
  ^entry(%a: i64) {
    %5 = new_tuple () -> i64;
    %u = new_tuple (%a) -> i64;
    %m = neg %u -> i64;
    ret %5, %m;
  }
}"
    );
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
    let t = match_stmt![NewTuple::new_tuple([a, b])];
    let u @ [x, y] = match_stmt![Unpack::unpack(t)];
    rewrite!(u, {
        replace!(x, a);
        replace!(y, b);
    })
}

#[test]
fn a_rule_names_statements_through_a_wraps_struct() {
    RuleSet::<DecoratedLanguage>::build(|stage| vec![unpack_of_new_tuple_through_a_struct(stage)])
        .unwrap();
}
