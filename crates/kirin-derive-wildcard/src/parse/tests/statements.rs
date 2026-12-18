use syn::parse_quote;

use crate::model::{StmtKind, Unpack};
use crate::parse::RuleParser;
use crate::parse::statements::StmtMacro;

use super::helpers::{
    error, ids, kind_name, local, matched_parser, name, names, parser, pat_ident, shapes, tail,
};

// --- parse_statement ---

#[test]
fn parse_statement_splits_an_unbound_call_into_a_call_and_a_constraint() {
    let mut parser = parser();
    let stmts = parser
        .parse_statement(&parse_quote!(is_power_of_two(val);))
        .unwrap();
    let model = parser.model;
    let [compute, constraint] = stmts[..] else {
        panic!("expected two statements, got {stmts:?}");
    };

    // The call computes one anonymous value: whether the constraint holds.
    let StmtKind::NativeCompute {
        func,
        args,
        fallible,
        ..
    } = &model.statement(compute).kind
    else {
        panic!("expected a native computation");
    };
    assert!(func.is_ident("is_power_of_two"));
    assert!(!fallible);
    assert_eq!(names(&model, &ids(args)), ["val"]);
    let [success] = model.statement(compute).results[..] else {
        panic!("expected one result");
    };
    assert_eq!(name(&model, success), "_");

    // The constraint requires that value to hold, and binds nothing.
    let StmtKind::Constraint { success: required } = model.statement(constraint).kind else {
        panic!("expected a constraint");
    };
    assert_eq!(required, success);
    assert!(model.statement(constraint).results.is_empty());
}

#[test]
fn parse_statement_rejects_other_statements() {
    let cases: [(syn::Stmt, &str); 8] = [
        (
            tail(parse_quote!({ f(x) })),
            "only constraint function calls are allowed as expressions in `#[rewrite_rule]` functions",
        ),
        (
            parse_quote!(x + y;),
            "only constraint function calls are allowed as expressions in `#[rewrite_rule]` functions",
        ),
        (
            parse_quote!(rewrite!(r, {});),
            "only `let` bindings and constraint calls can come before the rewrite in `#[rewrite_rule]` functions",
        ),
        (
            tail(parse_quote!({ rewrite!(r, {}) })),
            "only `let` bindings and constraint calls can come before the rewrite in `#[rewrite_rule]` functions",
        ),
        (
            parse_quote!(erase!(r);),
            "only `let` bindings and constraint calls can come before the rewrite in `#[rewrite_rule]` functions",
        ),
        (
            parse_quote!(replace!(r, x);),
            "only `let` bindings and constraint calls can come before the rewrite in `#[rewrite_rule]` functions",
        ),
        (
            parse_quote!(other!(r);),
            "only `let` bindings and constraint calls can come before the rewrite in `#[rewrite_rule]` functions",
        ),
        (
            parse_quote!(
                fn helper() {}
            ),
            "items are not allowed in `#[rewrite_rule]` functions",
        ),
    ];
    for (stmt, message) in cases {
        assert_eq!(error(parser().parse_statement(&stmt)), message);
    }
}

// --- parse_local ---

#[test]
fn parse_local_binds_a_native_computation() {
    let mut parser = parser();
    let stmt = parser
        .parse_local(
            &local(parse_quote!(let (q, r) = divmod(x, y);)),
            StmtMacro::Match,
        )
        .unwrap();
    let model = parser.model;
    let StmtKind::NativeCompute {
        func,
        args,
        fallible,
        ..
    } = &model.statement(stmt).kind
    else {
        panic!("expected a native computation");
    };
    assert!(func.is_ident("divmod"));
    assert!(!fallible);
    assert_eq!(names(&model, &ids(args)), ["x", "y"]);
    assert_eq!(names(&model, &model.statement(stmt).results), ["q", "r"]);
}

/// `?` after the call marks it fallible: its function returns an `Option`
/// or a `Result`.
#[test]
fn parse_local_marks_a_call_with_try_as_fallible() {
    let mut parser = parser();
    let stmt = parser
        .parse_local(
            &local(parse_quote!(let v = constant_value(x)?;)),
            StmtMacro::Match,
        )
        .unwrap();
    let model = parser.model;
    let StmtKind::NativeCompute { func, fallible, .. } = &model.statement(stmt).kind else {
        panic!("expected a native computation");
    };
    assert!(func.is_ident("constant_value"));
    assert!(fallible);
}

/// A native call's pattern keeps its tuple structure, so `(a,)` and nested
/// tuples take the value apart as in Rust.
#[test]
fn parse_local_records_how_a_native_call_pattern_unpacks_its_value() {
    let cases: [(syn::Local, Unpack); 4] = [
        (local(parse_quote!(let v = f(x);)), Unpack::Whole),
        (
            local(parse_quote!(let (a,) = f(x);)),
            Unpack::Tuple(vec![Unpack::Whole]),
        ),
        (
            local(parse_quote!(let (a, b) = f(x);)),
            Unpack::Tuple(vec![Unpack::Whole, Unpack::Whole]),
        ),
        (
            local(parse_quote!(let ((a, _), c) = f(x);)),
            Unpack::Tuple(vec![
                Unpack::Tuple(vec![Unpack::Whole, Unpack::Whole]),
                Unpack::Whole,
            ]),
        ),
    ];
    for (local, expected) in cases {
        let mut parser = parser();
        let stmt = parser.parse_local(&local, StmtMacro::Match).unwrap();
        let StmtKind::NativeCompute { unpack, .. } = &parser.model.statement(stmt).kind else {
            panic!("expected a native computation");
        };
        assert_eq!(*unpack, expected);
    }
}

#[test]
fn parse_local_rejects_try_after_anything_but_a_call() {
    assert_eq!(
        error(parser().parse_local(&local(parse_quote!(let v = x?;)), StmtMacro::Match)),
        "`?` can only follow a native function call in `#[rewrite_rule]` functions"
    );
}

/// `?` on a constraint unwraps the function's `Option<bool>` or
/// `Result<bool, _>` before the `bool` is tested.
#[test]
fn parse_statement_marks_a_constraint_with_try_as_fallible() {
    let mut parser = parser();
    let stmts = parser
        .parse_statement(&parse_quote!(is_power_of_two(val)?;))
        .unwrap();
    let model = parser.model;
    let [compute, constraint] = stmts[..] else {
        panic!("expected two statements, got {stmts:?}");
    };
    let StmtKind::NativeCompute { func, fallible, .. } = &model.statement(compute).kind else {
        panic!("expected a native computation");
    };
    assert!(func.is_ident("is_power_of_two"));
    assert!(fallible);
    assert_eq!(kind_name(&model, constraint), "constraint");
}

#[test]
fn parse_local_binds_a_statement() {
    let mut parser = parser();
    let stmt = parser
        .parse_local(
            &local(parse_quote!(let r = match_stmt![Arith::mul(x, c)];)),
            StmtMacro::Match,
        )
        .unwrap();
    let model = parser.model;
    assert_eq!(kind_name(&model, stmt), "dialect");
    assert_eq!(names(&model, &model.statement(stmt).results), ["r"]);
}

#[test]
fn parse_local_names_a_statement_with_at() {
    for (stmt, results) in [
        (
            parse_quote!(let dm @ (q, rem) = match_stmt![Arith::divmod(x, y)];),
            &["q", "rem"][..],
        ),
        (
            parse_quote!(let s @ r = match_stmt![Arith::neg(x)];),
            &["r"][..],
        ),
        (
            parse_quote!(let k @ () = match_stmt![Sink::sink(x)];),
            &[][..],
        ),
    ] {
        let mut parser = parser();
        let id = parser.parse_local(&local(stmt), StmtMacro::Match).unwrap();
        parser.push_body(id);
        let model = parser.model();
        assert_eq!(kind_name(model, id), "dialect");
        assert_eq!(names(model, &model.statement(id).results), results);
    }
}

#[test]
fn parse_local_resolves_the_initializer_before_binding() {
    assert_eq!(
        error(parser().parse_local(
            &local(parse_quote!(let x = match_stmt![Arith::neg(x)];)),
            StmtMacro::Match
        )),
        "`x` is used before the `let` that binds it"
    );
    // The same holds for the statement's own name.
    assert_eq!(
        error(parser().parse_local(
            &local(parse_quote!(let k @ () = match_stmt![Sink::sink(k)];)),
            StmtMacro::Match
        )),
        "`k` is used before the `let` that binds it"
    );
}

#[test]
fn parse_local_rejects_malformed_bindings() {
    let cases = [
        (
            local(parse_quote!(let x;)),
            "all local bindings in `#[rewrite_rule]` functions must have an initializer",
        ),
        (
            local(parse_quote!(let x = f(a) else { return; };)),
            "diverging expressions are not allowed in `#[rewrite_rule]` functions",
        ),
        (
            local(parse_quote!(let x = 1;)),
            "only function and macro calls are allowed as initializers in `#[rewrite_rule]` functions",
        ),
    ];
    for (local, message) in cases {
        assert_eq!(
            error(parser().parse_local(&local, StmtMacro::Match)),
            message
        );
    }
}

// --- parse_pat ---

fn pat_names(pat: &syn::Pat) -> Vec<String> {
    RuleParser::parse_pat(pat)
        .unwrap()
        .into_iter()
        .map(|(name, ..)| name.map_or_else(|| "_".to_string(), |name| name.to_string()))
        .collect()
}

#[test]
fn parse_pat_flattens_tuples_and_keeps_wildcards() {
    assert_eq!(pat_names(&parse_quote!(x)), ["x"]);
    assert_eq!(pat_names(&parse_quote!((q, _, r))), ["q", "_", "r"]);
    assert_eq!(pat_names(&parse_quote!((a, (b, c)))), ["a", "b", "c"]);
}

#[test]
fn parse_pat_rejects_a_type_annotation() {
    let message = "type annotations are not supported in `#[rewrite_rule]` functions";
    for typed in [
        local(parse_quote!(let c: i64 = f();)),
        local(parse_quote!(let (q, r): (i64, i64) = f();)),
    ] {
        assert_eq!(error(RuleParser::parse_pat(&typed.pat)), message);
    }
}

#[test]
fn parse_pat_rejects_other_patterns() {
    assert_eq!(
        error(RuleParser::parse_pat(&parse_quote!(Some(x)))),
        "only identifier patterns are allowed in `#[rewrite_rule]` functions"
    );
}

/// Only the whole pattern of a `match_stmt![..]` can name something with `@`: a
/// native call's results, or a result inside a tuple, cannot.
#[test]
fn parse_pat_rejects_at_outside_a_statement() {
    let message = "`@` can only name the statement of a `match_stmt![..]`, e.g. `let s @ (q, r) = match_stmt![..]`";
    assert_eq!(error(RuleParser::parse_pat(&parse_quote!(x @ _))), message);
    assert_eq!(
        error(RuleParser::parse_statement_pat(
            &parse_quote!(s @ (q @ _, r))
        )),
        message
    );
    assert_eq!(
        error(parser().parse_local(&local(parse_quote!(let s @ q = f(x);)), StmtMacro::Match)),
        message
    );
}

#[test]
fn parse_statement_pat_splits_the_statement_name_from_its_results() {
    let (name, results, _) = RuleParser::parse_statement_pat(&parse_quote!(dm @ (q, _))).unwrap();
    assert_eq!(name.unwrap(), "dm");
    assert_eq!(results.len(), 2);
    let (name, results, _) = RuleParser::parse_statement_pat(&parse_quote!((q, r))).unwrap();
    assert!(name.is_none());
    assert_eq!(results.len(), 2);
}

/// Each element of a statement's pattern fills one result field: a name or
/// `_` a single one, `[..]` a list.
#[test]
fn parse_statement_pat_reads_the_result_fields() {
    let cases: [(syn::Pat, usize, Vec<Option<usize>>); 6] = [
        (parse_quote!(r), 1, vec![None]),
        (parse_quote!(()), 0, vec![]),
        (parse_quote!([a, _]), 2, vec![Some(2)]),
        (parse_quote!([]), 0, vec![Some(0)]),
        (parse_quote!((q, [a, b])), 3, vec![None, Some(2)]),
        (parse_quote!(s @ [r]), 1, vec![Some(1)]),
    ];
    for (pat, count, expected) in cases {
        let (_, results, fields) = RuleParser::parse_statement_pat(&pat).unwrap();
        assert_eq!(results.len(), count, "{}", quote::quote!(#pat));
        assert_eq!(shapes(&fields), expected, "{}", quote::quote!(#pat));
    }
}

#[test]
fn parse_statement_pat_rejects_lists_inside_lists() {
    let message = "a list `[..]` of results holds only names and `_`";
    for pat in [parse_quote!([[a]]), parse_quote!([(a, b)])] {
        assert_eq!(error(RuleParser::parse_statement_pat(&pat)), message);
    }
}

/// `[..]` groups a statement's results into a field; a native call has no
/// fields, so its pattern cannot use one.
#[test]
fn parse_local_rejects_a_list_for_a_native_call() {
    assert_eq!(
        error(parser().parse_local(&local(parse_quote!(let [a] = f(x);)), StmtMacro::Match)),
        "a list `[..]` only binds the results of a `match_stmt![..]` or `create![..]`; take a native function's values apart with a tuple"
    );
}

// --- parse_ident ---

#[test]
fn parse_ident_accepts_a_plain_name() {
    let ident = pat_ident(parse_quote!(x));
    assert_eq!(RuleParser::parse_ident(&ident).unwrap(), "x");
}

#[test]
fn parse_ident_rejects_modifiers() {
    let cases = [
        (
            pat_ident(parse_quote!(mut x)),
            "mutable identifiers are not allowed in `#[rewrite_rule]` functions",
        ),
        (
            pat_ident(parse_quote!(ref x)),
            "by-ref identifiers are not allowed in `#[rewrite_rule]` functions",
        ),
    ];
    for (ident, message) in cases {
        assert_eq!(error(RuleParser::parse_ident(&ident)), message);
    }
}

// --- parse_native_call ---

#[test]
fn parse_native_call_returns_the_function_and_its_arguments() {
    let mut parser = parser();
    let (func, args) = parser
        .parse_native_call(&parse_quote!(my_mod::log2(val)))
        .unwrap();
    assert_eq!(func, parse_quote!(my_mod::log2));
    assert_eq!(names(&parser.model, &ids(&args)), ["val"]);
}

#[test]
fn parse_use_rejects_an_underscore_outside_a_statement() {
    let message = "`_` can only be an argument of `match_stmt![..]` in `#[rewrite_rule]` functions";
    assert_eq!(
        error(parser().parse_native_call(&parse_quote!(is_power_of_two(_)))),
        message
    );
    assert_eq!(
        error(matched_parser().parse_rewrite_action(&parse_quote!(replace!(r, _)))),
        message
    );
}

#[test]
fn parse_native_call_rejects_a_callee_that_is_not_a_path() {
    let mut parser = parser();
    assert_eq!(
        error(parser.parse_native_call(&parse_quote!((f)(x)))),
        "function call must be a path"
    );
}

#[test]
fn parse_native_call_rejects_generic_arguments() {
    let message = "native functions in `#[rewrite_rule]` functions cannot have generic arguments";
    for call in [
        parse_quote!(convert::<i64>(x)),
        parse_quote!(math::<T>::log2(x)),
    ] {
        assert_eq!(error(parser().parse_native_call(&call)), message);
    }
}

// --- parse_use / parse_native_args ---

#[test]
fn parse_use_resolves_a_name() {
    let mut parser = parser();
    let x = parser.parse_use(&parse_quote!(x)).unwrap().value;
    let model = parser.model;
    assert!(model.is_hole(x));
    assert_eq!(name(&model, x), "x");
}

#[test]
fn parse_use_rejects_anything_but_a_name() {
    let mut parser = parser();
    assert_eq!(
        error(parser.parse_use(&parse_quote!(a::b))),
        "only single-segment paths are allowed as arguments in `#[rewrite_rule]` functions"
    );
    assert_eq!(
        error(parser.parse_use(&parse_quote!(1))),
        "only identifiers are allowed as arguments in `#[rewrite_rule]` functions"
    );
}

#[test]
fn parse_native_args_keeps_order_and_shares_repeated_names() {
    let mut parser = parser();
    let args: [syn::Expr; 3] = [parse_quote!(x), parse_quote!(y), parse_quote!(x)];
    let values = ids(&parser.parse_native_args(&args).unwrap());
    assert_eq!(values[0], values[2]);
    assert_eq!(names(&parser.model, &values), ["x", "y", "x"]);
}
