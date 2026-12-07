//! Blocks written in `create![..]`: `{ .. }` and `|i, acc| { .. }`.

use syn::parse_quote;

use crate::model::{Arg, RuleModel, StmtId, StmtKind};
use crate::parse::RuleParser;

use super::helpers::{error, kind_name, matched_parser, names};

/// The block statements among `stmt`'s arguments, in order.
fn blocks(model: &RuleModel, stmt: StmtId) -> Vec<StmtId> {
    let StmtKind::Dialect { args, .. } = &model.statement(stmt).kind else {
        panic!("expected a statement of the language");
    };
    args.iter()
        .filter_map(|arg| match *arg {
            Arg::Block(block) => Some(block),
            _ => None,
        })
        .collect()
}

/// The statements of the block statement `block`.
fn block_stmts(model: &RuleModel, block: StmtId) -> &[StmtId] {
    let StmtKind::Block { stmts } = &model.statement(block).kind else {
        panic!("expected a block");
    };
    stmts
}

/// A block fills one field; its block arguments are its results, and its
/// statements end in its terminator, built without results.
#[test]
fn parse_replacement_reads_a_block_argument() {
    let mut parser = matched_parser();
    let stmt = parser
        .parse_replacement(&parse_quote!(
            let [s] = create![For::r#for(x, [x], |i, acc| {
                let n = create![Arith::add(acc, i)];
                create![Yield::r#yield([n])]
            })];
        ))
        .unwrap();
    let model = parser.model;
    let [block] = blocks(&model, stmt)[..] else {
        panic!("expected one block");
    };
    assert_eq!(names(&model, &model.statement(block).results), ["i", "acc"]);
    let stmts = block_stmts(&model, block);
    assert_eq!(
        stmts
            .iter()
            .map(|&id| kind_name(&model, id))
            .collect::<Vec<_>>(),
        ["dialect", "dialect"]
    );
    assert!(model.statement(stmts[1]).results.is_empty());
}

/// `{ .. }` is a block without block arguments, and blocks nest.
#[test]
fn parse_replacement_reads_nested_blocks_without_arguments() {
    let mut parser = matched_parser();
    let stmt = parser
        .parse_replacement(&parse_quote!(
            let [s] = create![For::r#for(x, [x], |i, _| {
                let [t] = create![If::r#if(i, { create![Yield::r#yield([i])] }, {
                    create![Yield::r#yield([x])]
                })];
                create![Yield::r#yield([t])]
            })];
        ))
        .unwrap();
    let model = parser.model;
    let [outer] = blocks(&model, stmt)[..] else {
        panic!("expected one block");
    };
    assert_eq!(names(&model, &model.statement(outer).results), ["i", "_"]);
    let r#if = block_stmts(&model, outer)[0];
    let arms = blocks(&model, r#if);
    assert_eq!(arms.len(), 2);
    for arm in arms {
        assert!(model.statement(arm).results.is_empty());
        assert_eq!(block_stmts(&model, arm).len(), 1);
    }
}

/// A name bound in a block is not visible after it: a later use is a hole.
/// Sibling blocks may bind the same name.
#[test]
fn parse_replacement_scopes_names_to_their_block() {
    let mut parser = matched_parser();
    parser
        .parse_replacement(&parse_quote!(
            let [s] = create![If::r#if(x, {
                let n = create![Arith::neg(x)];
                create![Yield::r#yield([n])]
            }, {
                let n = create![Arith::neg(x)];
                create![Yield::r#yield([n])]
            })];
        ))
        .unwrap();
    let after = parser
        .parse_replacement(&parse_quote!(let m = create![Arith::neg(n)];))
        .unwrap();
    let model = parser.model;
    let StmtKind::Dialect { args, .. } = &model.statement(after).kind else {
        panic!("expected a statement of the language");
    };
    let Arg::One(arg) = &args[0] else {
        panic!("expected a single value");
    };
    assert!(model.is_hole(arg.value));
}

/// A block cannot bind a name visible where it is written, by an argument
/// or a `let`.
#[test]
fn parse_replacement_rejects_a_block_repeating_a_visible_name() {
    let cases: [syn::Stmt; 2] = [
        parse_quote!(let [s] = create![For::r#for(x, [x], |r| { create![Yield::r#yield([r])] })];),
        parse_quote!(let [s] = create![If::r#if(x, {
            let r = create![Arith::neg(x)];
            create![Yield::r#yield([r])]
        }, { create![Yield::r#yield([x])] })];),
    ];
    for stmt in cases {
        assert_eq!(
            error(matched_parser().parse_replacement(&stmt)),
            "duplicate identifier `r` in `#[rewrite_rule]` function"
        );
    }
}

#[test]
fn parse_statement_macro_accepts_blocks_only_in_create() {
    assert_eq!(
        error(matched_parser().parse_replacement(&parse_quote!(
            let r2 = match_stmt![If::r#if(x, { create![Yield::r#yield([x])] }, {})];
        ))),
        "only `create!` macro invocations are allowed as initializers in the body of `rewrite!`, e.g. `let r = create![Arith::add(x, y)];`"
    );
    assert_eq!(
        error(matched_parser().parse_statement(&parse_quote!(
            let t = match_stmt![If::r#if(x, { create![Yield::r#yield([x])] })];
        ))),
        "a block `{ .. }` can only be an argument of `create![..]`"
    );
}

#[test]
fn parse_block_requires_a_terminator_last() {
    let message = "a block must end with the `create![..]` of its terminator, without `let` or a semicolon, e.g. `{ create![Dialect::r#yield([x])] }`";
    let cases: [syn::Stmt; 4] = [
        parse_quote!(let [s] = create![If::r#if(x, {}, {})];),
        parse_quote!(let [s] = create![If::r#if(x, { create![Yield::r#yield([x])]; }, {})];),
        parse_quote!(let [s] = create![If::r#if(x, { let () = create![Yield::r#yield([x])]; }, {})];),
        parse_quote!(let [s] = create![If::r#if(x, { advance!() }, {})];),
    ];
    for stmt in cases {
        assert_eq!(error(matched_parser().parse_replacement(&stmt)), message);
    }
}

#[test]
fn parse_block_holds_only_built_statements() {
    let message = "a block holds only `let .. = create![..];` statements before the `create![..]` of its terminator";
    let cases: [syn::Stmt; 3] = [
        parse_quote!(let [s] = create![If::r#if(x, { replace!(r, x); create![Yield::r#yield([x])] }, {})];),
        parse_quote!(let [s] = create![If::r#if(x, { let v = f(x); create![Yield::r#yield([v])] }, {})];),
        parse_quote!(let [s] = create![If::r#if(x, { record(x); create![Yield::r#yield([x])] }, {})];),
    ];
    for stmt in cases {
        assert_eq!(error(matched_parser().parse_replacement(&stmt)), message);
    }
    assert_eq!(
        error(matched_parser().parse_replacement(&parse_quote!(
            let [s] = create![If::r#if(x, { let n @ y = create![Arith::neg(x)]; create![Yield::r#yield([y])] }, {})];
        ))),
        "`@` cannot name a statement built in the body of `rewrite!`"
    );
}

#[test]
fn parse_block_rejects_malformed_closures() {
    let cases: [(syn::Stmt, &str); 5] = [
        (
            parse_quote!(let [s] = create![For::r#for(x, [x], |i: T| { create![Yield::r#yield([i])] })];),
            "block arguments take no types: like built results, they get the placeholder type",
        ),
        (
            parse_quote!(let [s] = create![For::r#for(x, [x], |(i, j)| { create![Yield::r#yield([i])] })];),
            "block arguments are names or `_`",
        ),
        (
            parse_quote!(let [s] = create![For::r#for(x, [x], move |i| { create![Yield::r#yield([i])] })];),
            "a block `|..| { .. }` takes no modifiers",
        ),
        (
            parse_quote!(let [s] = create![For::r#for(x, [x], |i| -> T { create![Yield::r#yield([i])] })];),
            "a block `|..| { .. }` has no return type",
        ),
        (
            parse_quote!(let [s] = create![For::r#for(x, [x], |i| create![Yield::r#yield([i])])];),
            "the statements of a block `|..| { .. }` must be in braces",
        ),
    ];
    for (stmt, message) in cases {
        assert_eq!(error(matched_parser().parse_replacement(&stmt)), message);
    }
}

/// A statement in a block reads values like any built statement: nothing
/// an earlier `replace!` redirected.
#[test]
fn parse_rejects_a_block_reading_a_replaced_value() {
    let item: syn::ItemFn = parse_quote!(
        fn rule() {
            let r = match_stmt![Arith::neg(x)];
            rewrite!(r, {
                replace!(r, x);
                let [s] = create![If::r#if(x, { create![Yield::r#yield([r])] }, {
                    create![Yield::r#yield([x])]
                })];
            })
        }
    );
    assert_eq!(
        error(RuleParser::parse(&item)),
        "`r` was redirected by `replace!` above and cannot be used afterwards"
    );
}
