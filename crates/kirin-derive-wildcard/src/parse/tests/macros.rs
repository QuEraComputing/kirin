use syn::parse_quote;

use crate::model::StmtKind;
use crate::parse::statements::StmtMacro;

use super::helpers::{
    arg_ids, arg_shapes, error, ids, kind_name, matched_parser, name, names, parser, tail,
};

// --- parse_statement_macro ---

#[test]
fn parse_statement_macro_reads_the_statement_name_and_arguments() {
    let mut parser = parser();
    let (path, args) = parser
        .parse_statement_macro(
            &parse_quote!(match_stmt![Arith::add(x, y)]),
            StmtMacro::Match,
        )
        .unwrap();
    let expected: syn::Path = parse_quote!(Arith::add);
    assert_eq!(path, expected);
    assert_eq!(names(&parser.model, &arg_ids(&args)), ["x", "y"]);
}

#[test]
fn parse_statement_macro_accepts_a_longer_dialect_path_and_a_raw_name() {
    for mac in [
        parse_quote!(match_stmt![kirin_arith::Arith::add(x, y)]),
        parse_quote!(match_stmt![Scf::r#if(c)]),
    ] {
        assert!(
            parser()
                .parse_statement_macro(&mac, StmtMacro::Match)
                .is_ok(),
            "{}",
            quote::quote!(#mac)
        );
    }
}

/// A list `[..]` of arguments fills one field; its elements are arguments
/// like any other, `_` included.
#[test]
fn parse_statement_macro_reads_list_arguments_as_one_field() {
    let mut parser = parser();
    let (_, args) = parser
        .parse_statement_macro(
            &parse_quote!(match_stmt![Func::call(f, [a, _, b], [])]),
            StmtMacro::Match,
        )
        .unwrap();
    assert_eq!(arg_shapes(&args), [None, Some(3), Some(0)]);
    let values = arg_ids(&args);
    assert_eq!(values.len(), 4);
    let model = parser.model;
    assert!(model.is_hole(values[2]));
    assert!(model.value(values[2]).name.is_none());
}

#[test]
fn parse_statement_macro_rejects_nested_lists() {
    assert_eq!(
        error(parser().parse_statement_macro(
            &parse_quote!(match_stmt![Func::call([[a]])]),
            StmtMacro::Match
        )),
        "lists `[..]` of arguments cannot be nested"
    );
}

/// `..` in a list is one element of it: a rest statement's value.
#[test]
fn parse_statement_macro_reads_a_rest_in_a_list() {
    let mut parser = parser();
    let (_, args) = parser
        .parse_statement_macro(
            &parse_quote!(match_stmt![Func::r#return([r, ..])]),
            StmtMacro::Match,
        )
        .unwrap();
    assert_eq!(arg_shapes(&args), [Some(2)]);
    let values = arg_ids(&args);
    let model = parser.model;
    let rest = model.statement(model.value(values[1]).stmt);
    assert!(matches!(rest.kind, StmtKind::Rest));
}

#[test]
fn parse_statement_macro_rejects_two_rests_in_a_list() {
    assert_eq!(
        error(parser().parse_statement_macro(
            &parse_quote!(match_stmt![Func::r#return([.., r, ..])]),
            StmtMacro::Match
        )),
        "a list `[..]` holds at most one `..`"
    );
}

#[test]
fn parse_statement_macro_rejects_a_rest_in_create() {
    assert_eq!(
        error(parser().parse_statement_macro(
            &parse_quote!(create![Func::r#return([r, ..])]),
            StmtMacro::Create
        )),
        "`..` can only be in a list of `match_stmt![..]`: `create![..]` builds every value"
    );
}

#[test]
fn parse_statement_macro_rejects_a_rest_outside_a_list() {
    assert_eq!(
        error(
            parser().parse_statement_macro(
                &parse_quote!(match_stmt![Arith::neg(..)]),
                StmtMacro::Match
            )
        ),
        "`..` can only be an element of a list `[..]`"
    );
}

#[test]
fn parse_statement_macro_makes_each_underscore_its_own_anonymous_hole() {
    let mut parser = parser();
    let (_, args) = parser
        .parse_statement_macro(
            &parse_quote!(match_stmt![Arith::add(_, _)]),
            StmtMacro::Match,
        )
        .unwrap();
    let model = parser.model;
    let [a, b] = arg_ids(&args)[..] else {
        panic!("expected two arguments");
    };
    assert_ne!(a, b);
    for id in [a, b] {
        assert!(model.is_hole(id));
        assert!(model.value(id).name.is_none());
    }
}

/// The checks on a statement's path name the macro the statement is named with.
#[test]
fn parse_statement_macro_names_create_in_its_path_errors() {
    let cases: [(syn::Macro, &str); 3] = [
        (
            parse_quote!(create![add(x)]),
            "statements in `create![..]` must name their dialect, e.g. `create![Arith::add(x, y)]`",
        ),
        (
            parse_quote!(create![Arith::CondBr(x)]),
            "statements in `create![..]` are written in snake case: use `cond_br` instead of `CondBr`",
        ),
        (
            parse_quote!(create![Arith::add::<T>(x)]),
            "the statement in `create![..]` cannot have generic arguments",
        ),
    ];
    for (mac, message) in cases {
        assert_eq!(
            error(parser().parse_statement_macro(&mac, StmtMacro::Create)),
            message
        );
    }
}

/// `match_stmt![..]` and `create![..]` take only `Dialect::stmt(args..)`:
/// result types are not compared when matching, and a built statement's results
/// get the placeholder type, so writing one is a syntax error.
#[test]
fn parse_statement_macro_rejects_result_types() {
    for (mac, allowed) in [
        (
            parse_quote!(match_stmt![Arith::add(x, y) -> ArithType::I64]),
            StmtMacro::Match,
        ),
        (
            parse_quote!(create![Arith::add(x, y) -> ArithType::I64]),
            StmtMacro::Create,
        ),
    ] {
        assert!(parser().parse_statement_macro(&mac, allowed).is_err());
    }
}

/// Only `match_stmt![..]` initializes a `let` before `rewrite!`, and only
/// `create![..]` one in its body.
#[test]
fn parse_statement_macro_accepts_only_the_allowed_macro() {
    assert_eq!(
        error(
            parser().parse_statement_macro(&parse_quote!(create![Arith::neg(x)]), StmtMacro::Match)
        ),
        "only `match_stmt!` macro invocations are allowed as initializers before `rewrite!`, e.g. `let r = match_stmt![Arith::add(x, y)];`"
    );
    assert_eq!(
        error(
            parser().parse_statement_macro(
                &parse_quote!(match_stmt![Arith::neg(x)]),
                StmtMacro::Create
            )
        ),
        "only `create!` macro invocations are allowed as initializers in the body of `rewrite!`, e.g. `let r = create![Arith::add(x, y)];`"
    );
}

#[test]
fn parse_statement_macro_rejects_malformed_invocations() {
    let cases: [(syn::Macro, &str); 7] = [
        (
            parse_quote!(other![add(x)]),
            "only `match_stmt!` macro invocations are allowed as initializers before `rewrite!`, e.g. `let r = match_stmt![Arith::add(x, y)];`",
        ),
        (
            parse_quote!(match_stmt!(add(x))),
            "expected square brackets in `match_stmt![..]`",
        ),
        (
            parse_quote!(match_stmt![add(x)]),
            "statements in `match_stmt![..]` must name their dialect, e.g. `match_stmt![Arith::add(x, y)]`",
        ),
        (
            parse_quote!(match_stmt![<Arith as Dialect>::add(x)]),
            "statements in `match_stmt![..]` must name their dialect, e.g. `match_stmt![Arith::add(x, y)]`",
        ),
        (
            parse_quote!(match_stmt![Arith::CondBr(x)]),
            "statements in `match_stmt![..]` are written in snake case: use `cond_br` instead of `CondBr`",
        ),
        (
            parse_quote!(match_stmt![Arith::add::<T>(x)]),
            "the statement in `match_stmt![..]` cannot have generic arguments",
        ),
        (
            parse_quote!(match_stmt![(f)(x)]),
            "function call must be a path",
        ),
    ];
    for (mac, message) in cases {
        assert_eq!(
            error(parser().parse_statement_macro(&mac, StmtMacro::Match)),
            message
        );
    }
}

#[test]
fn parse_statement_macro_requires_a_call() {
    assert!(
        parser()
            .parse_statement_macro(&parse_quote!(match_stmt![add]), StmtMacro::Match)
            .is_err()
    );
}

// --- parse_rewrite / parse_rewrite_statement ---

#[test]
fn parse_rewrite_reads_the_root_and_body() {
    let mut parser = matched_parser();
    let rewrite = parser
        .parse_rewrite(&parse_quote!(rewrite!(r, {
            replace!(r, x);
            erase!(r);
        })))
        .unwrap();

    let model = parser.model;
    let StmtKind::Rewrite { root, body, .. } = &model.statement(rewrite).kind else {
        panic!("expected a rewrite");
    };
    // The root is the statement defining `r`.
    assert_eq!(names(&model, &model.statement(*root).results), ["r"]);
    let kinds: Vec<_> = body.iter().map(|&id| kind_name(&model, id)).collect();
    assert_eq!(kinds, ["replace", "erase"]);
}

#[test]
fn parse_rewrite_rejects_malformed_invocations() {
    let cases: [(syn::Macro, &str); 2] = [
        (
            parse_quote!(rewrite!(r)),
            "expected `rewrite!(root, { .. })`",
        ),
        (
            parse_quote!(rewrite!(r, x)),
            "the body of `rewrite!` must be a block",
        ),
    ];
    for (mac, message) in cases {
        assert_eq!(error(matched_parser().parse_rewrite(&mac)), message);
    }
}

#[test]
fn parse_rewrite_statement_accepts_a_final_action_without_a_semicolon() {
    for stmt in [
        tail(parse_quote!({
            rewrite!(r, {
                replace!(r, x);
                erase!(r);
            })
        })),
        tail(parse_quote!({ replace!(r, x) })),
        tail(parse_quote!({ erase!(r) })),
    ] {
        assert!(matched_parser().parse_rewrite_statement(&stmt).is_ok());
    }
}

/// A lone `erase!` of a statement without results: the statement is also the
/// root.
#[test]
fn parse_rewrite_statement_accepts_a_lone_erase_of_a_statement_without_results() {
    let mut parser = parser();
    for id in parser
        .parse_statement(&parse_quote!(let k @ () = match_stmt![Sink::sink(x)];))
        .unwrap()
    {
        parser.push_body(id);
    }
    let sink = *parser.model().body().last().unwrap();
    let rewrite = parser
        .parse_rewrite_statement(&tail(parse_quote!({ erase!(k) })))
        .unwrap();

    let model = parser.model;
    let StmtKind::Rewrite { root, body, .. } = &model.statement(rewrite).kind else {
        panic!("expected a rewrite");
    };
    assert_eq!(*root, sink);
    let [erase] = body.as_slice() else {
        panic!("expected one action");
    };
    let StmtKind::Erase { stmt: target } = model.statement(*erase).kind else {
        panic!("expected an erase");
    };
    assert_eq!(target, sink);
}

#[test]
fn parse_rewrite_statement_rejects_other_final_statements() {
    let cases: [(syn::Stmt, &str); 4] = [
        (
            parse_quote!(rewrite!(r, {});),
            "a `#[rewrite_rule]` function must end with `rewrite!(root, { .. })`, `replace!(matched, replacement)` or `erase!(matched)`",
        ),
        (
            parse_quote!(erase!(r);),
            "a `#[rewrite_rule]` function must end with `rewrite!(root, { .. })`, `replace!(matched, replacement)` or `erase!(matched)`",
        ),
        (
            tail(parse_quote!({ other!(r) })),
            "a `#[rewrite_rule]` function must end with `rewrite!(root, { .. })`, `replace!(matched, replacement)` or `erase!(matched)`",
        ),
        (
            parse_quote!(f(x);),
            "a `#[rewrite_rule]` function must end with `rewrite!(root, { .. })`, `replace!(matched, replacement)` or `erase!(matched)`",
        ),
    ];
    for (stmt, message) in cases {
        assert_eq!(error(parser().parse_rewrite_statement(&stmt)), message);
    }
}

#[test]
fn parse_rewrite_statement_expands_a_lone_action_into_a_rewrite() {
    let mut parser = matched_parser();
    let rewrite = parser
        .parse_rewrite_statement(&tail(parse_quote!({ replace!(r, x) })))
        .unwrap();

    let model = parser.model;
    let StmtKind::Rewrite { root, body, .. } = &model.statement(rewrite).kind else {
        panic!("expected a rewrite");
    };
    let [action] = body.as_slice() else {
        panic!("expected one action");
    };
    let StmtKind::Replace { matched, .. } = model.statement(*action).kind else {
        panic!("expected a replace");
    };
    assert_eq!(*root, model.value(matched.value).stmt);
    assert_eq!(name(&model, matched.value), "r");
}

// --- parse_replacement ---

#[test]
fn parse_replacement_accepts_lets_and_actions() {
    let mut parser = matched_parser();
    let compute = parser
        .parse_replacement(&parse_quote!(let k = log2(x);))
        .unwrap();
    let built = parser
        .parse_replacement(&parse_quote!(let s = create![Bitwise::shl(x, k)];))
        .unwrap();
    let replace = parser
        .parse_replacement(&parse_quote!(replace!(r, s);))
        .unwrap();
    let model = parser.model;
    assert_eq!(kind_name(&model, compute), "compute");
    assert_eq!(kind_name(&model, built), "dialect");
    assert_eq!(kind_name(&model, replace), "replace");
}

#[test]
fn parse_replacement_rejects_other_statements() {
    let message = "only `let` bindings, native calls, `erase!(..);` and `replace!(..);` are allowed in the body of `rewrite!`";
    let cases: [syn::Stmt; 3] = [
        // No semicolon: the block's tail expression.
        tail(parse_quote!({ erase!(r) })),
        // A brace macro is a statement without needing a semicolon.
        parse_quote!(erase! { r }),
        parse_quote!(x + y;),
    ];
    for stmt in cases {
        assert_eq!(error(parser().parse_replacement(&stmt)), message);
    }
}

/// A native call whose result is not bound only acts on the IR, so it binds
/// nothing, with or without `?`.
#[test]
fn parse_replacement_accepts_a_native_call_on_its_own() {
    let mut parser = matched_parser();
    let plain = parser.parse_replacement(&parse_quote!(record(r);)).unwrap();
    let fallible = parser
        .parse_replacement(&parse_quote!(erase_dead(r)?;))
        .unwrap();
    let model = parser.model;
    for (stmt, expected) in [(plain, false), (fallible, true)] {
        let StmtKind::NativeCompute { fallible, .. } = model.statement(stmt).kind else {
            panic!("expected a native computation");
        };
        assert_eq!(fallible, expected);
        assert!(model.statement(stmt).results.is_empty());
    }
}

/// A statement built in the body is never the root, replaced, or erased, so `@`
/// cannot name it, with or without results.
#[test]
fn parse_replacement_rejects_naming_a_built_statement() {
    let message = "`@` cannot name a statement built in the body of `rewrite!`";
    let cases: [syn::Stmt; 2] = [
        parse_quote!(let n @ y = create![Arith::neg(r)];),
        parse_quote!(let k @ () = create![Sink::sink(r)];),
    ];
    for stmt in cases {
        assert_eq!(error(matched_parser().parse_replacement(&stmt)), message);
    }
}

/// Without `@`, a statement without results is built by binding `()`.
#[test]
fn parse_replacement_builds_a_statement_without_results_unnamed() {
    let mut parser = matched_parser();
    let built = parser
        .parse_replacement(&parse_quote!(let () = create![Sink::sink(r)];))
        .unwrap();
    let model = parser.model;
    assert_eq!(kind_name(&model, built), "dialect");
    assert!(model.statement(built).results.is_empty());
}

// --- parse_action ---

/// Both actions report the statement they act on: the one defining the replaced
/// value, and the erased one.
#[test]
fn parse_action_reads_replace_and_erase() {
    let mut parser = matched_parser();
    let root = *parser.model().body().last().unwrap();
    let (replace, replaced) = parser
        .parse_rewrite_action(&parse_quote!(replace!(r, x)))
        .unwrap();
    let (erase, erased) = parser
        .parse_rewrite_action(&parse_quote!(erase!(r)))
        .unwrap();

    let model = parser.model;
    let StmtKind::Replace {
        matched,
        replacement,
    } = model.statement(replace).kind
    else {
        panic!("expected a replace");
    };
    assert_eq!(replaced, root);
    assert_eq!(names(&model, &ids(&[matched, replacement])), ["r", "x"]);
    let StmtKind::Erase { stmt: target } = model.statement(erase).kind else {
        panic!("expected an erase");
    };
    assert_eq!((target, erased), (root, root));
}

#[test]
fn parse_action_rejects_malformed_actions() {
    let cases: [(syn::Macro, &str); 6] = [
        (parse_quote!(erase!(a, b)), "expected `erase!(matched)`"),
        (
            parse_quote!(replace!(r)),
            "expected `replace!(matched, replacement)`",
        ),
        (
            parse_quote!(rewrite!(r, {})),
            "`rewrite!` macros cannot be nested",
        ),
        (
            parse_quote!(other!(r)),
            "expected `erase!` or `replace!` in the body of `rewrite!`",
        ),
        (
            parse_quote!(create![Sink::sink(r)]),
            "a `create![..]` must be bound with `let`: write `let () = create![..];` for a statement without results",
        ),
        (
            parse_quote!(erase!(1)),
            "`erase!` can only act on a `match_stmt![..]` before the rewrite, or one of its results",
        ),
    ];
    for (mac, message) in cases {
        assert_eq!(error(parser().parse_rewrite_action(&mac)), message);
    }
}
