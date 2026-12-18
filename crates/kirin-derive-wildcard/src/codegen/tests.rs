use quote::quote;
use syn::parse_quote;

use super::RuleCodegen;
use crate::model::{RuleModel, StmtId, StmtKind, ValueId, WalkResult};
use crate::parse::RuleParser;
use crate::rewrite_rule::RuleArgs;

fn args() -> RuleArgs {
    RuleArgs {
        language: parse_quote!(L),
        crate_path: parse_quote!(::kirin_wildcard),
    }
}

/// The rule's first statement that is not a hole: the first one it writes.
fn first_written(model: &RuleModel) -> StmtId {
    *model
        .body()
        .iter()
        .find(|&&s| !matches!(model.statement(s).kind, StmtKind::Hole))
        .expect("the rule writes a statement")
}

/// The rule's first native call.
fn first_native_call(model: &RuleModel) -> StmtId {
    *model
        .body()
        .iter()
        .find(|&&s| matches!(model.statement(s).kind, StmtKind::NativeCompute { .. }))
        .expect("the rule makes a native call")
}

/// The arguments and results of the rule's first native call.
fn first_call(model: &RuleModel) -> (Vec<ValueId>, Vec<ValueId>) {
    let stmt = model.statement(first_native_call(model));
    let StmtKind::NativeCompute { args, .. } = &stmt.kind else {
        panic!("expected a native computation");
    };
    (
        args.iter().map(|arg| arg.value).collect(),
        stmt.results.clone(),
    )
}

// --- signature ---

/// The rule keeps its attributes, visibility and name, takes the stage to
/// build its pattern in, and returns the pattern as a `PatternRule`.
#[test]
fn signature_takes_the_stage_and_returns_the_pattern() {
    let item: syn::ItemFn = parse_quote!(
        #[inline]
        pub fn add_zero() {
            let r = match_stmt![Arith::add(x, y)];
            replace!(r, x)
        }
    );
    let codegen = RuleCodegen::new(RuleParser::parse(&item).unwrap(), item, args());
    let expected = quote! {
        #[inline]
        pub fn add_zero(
            stage: &mut impl ::kirin_wildcard::__private::ir::AsBuildStage<::kirin_wildcard::PatternLanguage<L>>,
        ) -> ::kirin_wildcard::PatternRule<L>
    };
    assert_eq!(codegen.signature().to_string(), expected.to_string());
}

/// A generic rule keeps its parameters and where clause, which gains the
/// bounds the body needs of any language.
#[test]
fn signature_keeps_generics_and_bounds_the_language() {
    let item: syn::ItemFn = parse_quote!(
        fn add_zero<L>()
        where
            L: From<Arith<L::Type>>,
        {
            let r = match_stmt![Arith::add(x, y)];
            replace!(r, x)
        }
    );
    let codegen = RuleCodegen::new(RuleParser::parse(&item).unwrap(), item, args());
    let expected = quote! {
        fn add_zero<L>(
            stage: &mut impl ::kirin_wildcard::__private::ir::AsBuildStage<::kirin_wildcard::PatternLanguage<L>>,
        ) -> ::kirin_wildcard::PatternRule<L>
        where
            // Spaced as `syn` prints the original bound.
            L: From<Arith<L::Type> >,
            L: ::kirin_wildcard::__private::ir::Dialect + 'static,
            <L as ::kirin_wildcard::__private::ir::Dialect>::Type: ::kirin_wildcard::__private::ir::Placeholder
    };
    assert_eq!(codegen.signature().to_string(), expected.to_string());
}

/// A rule generic over something else than its language still gets the
/// language's bounds, which then hold trivially.
#[test]
fn signature_adds_the_bounds_without_a_where_clause() {
    let item: syn::ItemFn = parse_quote!(
        fn add_zero<V: Clone>() {
            let r = match_stmt![Arith::add(x, y)];
            replace!(r, x)
        }
    );
    let codegen = RuleCodegen::new(RuleParser::parse(&item).unwrap(), item, args());
    let signature = codegen.signature().to_string();
    let bounds = quote! {
        where
            L: ::kirin_wildcard::__private::ir::Dialect + 'static,
            <L as ::kirin_wildcard::__private::ir::Dialect>::Type: ::kirin_wildcard::__private::ir::Placeholder
    };
    assert!(
        signature.contains(&quote!(fn add_zero<V: Clone>).to_string()),
        "{signature}"
    );
    assert!(signature.ends_with(&bounds.to_string()), "{signature}");
}

// --- value_ident ---

#[test]
fn value_ident_prefixes_the_value_name() {
    let item: syn::ItemFn = parse_quote!(
        fn rule() {
            let s = match_stmt![Arith::add(x, y)];
            let (q, _) = divmod(x, y);
            replace!(s, x)
        }
    );
    let codegen = RuleCodegen::new(RuleParser::parse(&item).unwrap(), item, args());
    let model = &codegen.model;

    let (call_args, results) = first_call(model);
    assert_eq!(codegen.value_ident(call_args[0]), "value_x");
    assert_eq!(codegen.value_ident(call_args[1]), "value_y");
    assert_eq!(codegen.value_ident(results[0]), "value_q");
}

#[test]
fn value_ident_numbers_an_anonymous_value() {
    let item: syn::ItemFn = parse_quote!(
        fn rule() {
            let s = match_stmt![Arith::add(x, y)];
            let (q, _) = divmod(x, y);
            replace!(s, x)
        }
    );
    let codegen = RuleCodegen::new(RuleParser::parse(&item).unwrap(), item, args());
    let model = &codegen.model;

    let (_, results) = first_call(model);
    let anonymous = results[1];
    assert_eq!(
        codegen.value_ident(anonymous),
        format!("value_{}", anonymous.index())
    );
}

#[test]
fn value_ident_is_the_same_for_every_use() {
    let item: syn::ItemFn = parse_quote!(
        fn rule() {
            let s = match_stmt![Arith::add(x, y)];
            let (q, _) = divmod(x, y);
            replace!(s, x)
        }
    );
    let codegen = RuleCodegen::new(RuleParser::parse(&item).unwrap(), item, args());
    let model = &codegen.model;

    let (_, results) = first_call(model);
    assert_eq!(
        codegen.value_ident(results[1]),
        codegen.value_ident(results[1])
    );
}

#[test]
fn value_ident_strips_a_raw_prefix() {
    let item: syn::ItemFn = parse_quote!(
        fn rule() {
            let s = match_stmt![Arith::neg(x)];
            let r#type = f(x);
            replace!(s, x)
        }
    );
    let codegen = RuleCodegen::new(RuleParser::parse(&item).unwrap(), item, args());
    let model = &codegen.model;

    let (_, results) = first_call(model);
    assert_eq!(codegen.value_ident(results[0]), "value_type");
}

// --- hole ---

#[test]
fn hole_builds_an_operand_in_the_stage() {
    let item: syn::ItemFn = parse_quote!(
        fn rule() {
            let s = match_stmt![Arith::neg(x)];
            let q = f(x);
            replace!(s, x)
        }
    );
    let codegen = RuleCodegen::new(RuleParser::parse(&item).unwrap(), item, args());
    let model = &codegen.model;

    let (call_args, _) = first_call(model);
    let hole = model.value(call_args[0]).stmt;
    let statement = codegen.statement_ident(hole);
    let expected = quote! {
        let value_x: ::kirin_wildcard::__private::ir::ResultValue = stage
            .statement_result()
            .name("x")
            .ty(::kirin_wildcard::__private::ir::Placeholder::placeholder())
            .new();
        let #statement = stage
            .statement()
            .definition(::kirin_wildcard::PatternLanguage::<L>::wildcard(
                ::kirin_wildcard::Hole::< <L as ::kirin_wildcard::__private::ir::Dialect>::Type>::new_hole(value_x)
            ))
            .new();
    };
    assert_eq!(codegen.hole(hole).to_string(), expected.to_string());
}

#[test]
fn results_leaves_an_anonymous_value_unnamed() {
    let item: syn::ItemFn = parse_quote!(
        fn rule() {
            let s = match_stmt![Arith::add(x, y)];
            let (q, _) = divmod(x, y);
            replace!(s, x)
        }
    );
    let codegen = RuleCodegen::new(RuleParser::parse(&item).unwrap(), item, args());
    let model = &codegen.model;

    let (code, idents) = codegen.results(first_native_call(model));
    let (_, results) = first_call(model);
    assert_eq!(
        idents,
        [
            codegen.value_ident(results[0]),
            codegen.value_ident(results[1])
        ]
    );
    // Only `q` is named.
    assert_eq!(code.to_string().matches(". name").count(), 1, "{code}");
}

// --- dialect_statement ---

/// The code `dialect_statement` generates for the rule's first statement, a dialect
/// statement.
fn first_dialect_statement(item: &syn::ItemFn) -> (String, String, syn::Ident) {
    let codegen = RuleCodegen::new(RuleParser::parse(item).unwrap(), item.clone(), args());
    let model = &codegen.model;
    let stmt = first_written(model);
    let StmtKind::Dialect {
        path,
        args,
        result_fields,
    } = &model.statement(stmt).kind
    else {
        panic!("expected a dialect statement");
    };
    let tokens = codegen.dialect_statement(stmt, path, args, result_fields);
    let statement = codegen.statement_ident(stmt);
    (
        tokens.to_string(),
        codegen.results(stmt).0.to_string(),
        statement,
    )
}

#[test]
fn dialect_statement_builds_with_the_dialect_constructor() {
    let item: syn::ItemFn = parse_quote!(
        fn rule() {
            let r = match_stmt![Arith::add(x, y)];
            replace!(r, x)
        }
    );
    let (tokens, results, statement) = first_dialect_statement(&item);
    let definition = quote! {
        let #statement = stage
            .statement()
            .definition(::kirin_wildcard::PatternLanguage::<L>::stmt(
                Arith::new_add(
                    <::kirin_wildcard::__private::ir::SSAValue>::from(value_x),
                    <::kirin_wildcard::__private::ir::SSAValue>::from(value_y),
                    value_r
                )
            ))
            .new();
    };
    assert_eq!(tokens, format!("{results} {definition}"));
}

#[test]
fn dialect_statement_maps_a_raw_name_and_keeps_the_dialect_path() {
    let item: syn::ItemFn = parse_quote!(
        fn rule() {
            let r = match_stmt![scf::Scf::r#if(c)];
            replace!(r, c)
        }
    );
    let (tokens, _, _) = first_dialect_statement(&item);
    let constructor = quote!(scf::Scf::new_if).to_string();
    assert!(tokens.contains(&constructor), "{tokens}");
}

/// A list `[..]` of arguments or results is passed as one `Vec`, spelled out
/// so an empty list has a type.
#[test]
fn dialect_statement_passes_each_list_as_a_vec() {
    let item: syn::ItemFn = parse_quote!(
        fn rule() {
            let (q, [r]) = match_stmt![Func::call(f, [x, y], [])];
            replace!(q, x)
        }
    );
    let (tokens, results, statement) = first_dialect_statement(&item);
    let definition = quote! {
        let #statement = stage
            .statement()
            .definition(::kirin_wildcard::PatternLanguage::<L>::stmt(
                Func::new_call(
                    <::kirin_wildcard::__private::ir::SSAValue>::from(value_f),
                    <::std::vec::Vec<::kirin_wildcard::__private::ir::SSAValue>>::from([
                        <::kirin_wildcard::__private::ir::SSAValue>::from(value_x),
                        <::kirin_wildcard::__private::ir::SSAValue>::from(value_y)
                    ]),
                    <::std::vec::Vec<::kirin_wildcard::__private::ir::SSAValue>>::from([]),
                    value_q,
                    <::std::vec::Vec<::kirin_wildcard::__private::ir::ResultValue>>::from([value_r])
                )
            ))
            .new();
    };
    assert_eq!(tokens, format!("{results} {definition}"));
}

// --- native_name / native_compute ---

#[test]
fn native_name_spells_out_the_whole_path() {
    let cases: [(syn::Path, &str); 4] = [
        (parse_quote!(log2), "log2"),
        (parse_quote!(math::log2), "math::log2"),
        (parse_quote!(::std::f64::sqrt), "::std::f64::sqrt"),
        (parse_quote!(r#type::convert), "type::convert"),
    ];
    for (path, name) in cases {
        assert_eq!(RuleModel::native_name(&path), name);
    }
}

#[test]
fn native_compute_builds_a_named_native_call() {
    let item: syn::ItemFn = parse_quote!(
        fn rule() {
            let s = match_stmt![Arith::add(x, y)];
            let (q, r) = math::divmod(x, y);
            replace!(s, x)
        }
    );
    let codegen = RuleCodegen::new(RuleParser::parse(&item).unwrap(), item, args());
    let model = &codegen.model;
    let stmt = first_native_call(model);
    let StmtKind::NativeCompute {
        func,
        args: operands,
        ..
    } = &model.statement(stmt).kind
    else {
        panic!("expected a native computation");
    };

    let (results, _) = codegen.results(stmt);
    let statement = codegen.statement_ident(stmt);
    let expected = quote! {
        #results
        let #statement = stage
            .statement()
            .definition(::kirin_wildcard::PatternLanguage::<L>::wildcard(
                ::kirin_wildcard::NativeCall::< <L as ::kirin_wildcard::__private::ir::Dialect>::Type>::new_native_call(
                    ::std::string::String::from("math::divmod"),
                    ::std::vec![
                        <::kirin_wildcard::__private::ir::SSAValue>::from(value_x),
                        <::kirin_wildcard::__private::ir::SSAValue>::from(value_y)
                    ],
                    ::std::vec![value_q, value_r],
                )
            ))
            .new();
    };
    assert_eq!(
        codegen.native_compute(stmt, func, operands).to_string(),
        expected.to_string()
    );
}

// --- constraint / replace / erase / rewrite ---

#[test]
fn constraint_replace_and_erase_use_their_builders() {
    let item: syn::ItemFn = parse_quote!(
        fn rule() {
            let r = match_stmt![Arith::add(x, y)];
            is_power_of_two(x);
            rewrite!(r, {
                replace!(r, x);
                erase!(r);
            })
        }
    );
    let codegen = RuleCodegen::new(RuleParser::parse(&item).unwrap(), item, args());
    let model = &codegen.model;

    let constraint = *model
        .body()
        .iter()
        .find(|&&s| matches!(model.statement(s).kind, StmtKind::Constraint { .. }))
        .unwrap();
    let StmtKind::Constraint { success } = model.statement(constraint).kind else {
        panic!("expected a constraint");
    };
    let (constraint_id, success_id) = (
        codegen.statement_ident(constraint),
        codegen.value_ident(success),
    );
    let expected = quote! {
        let #constraint_id = ::kirin_wildcard::Constraint::< <L as ::kirin_wildcard::__private::ir::Dialect>::Type>::new(stage, #success_id).id;
    };
    assert_eq!(
        codegen.constraint(constraint, success).to_string(),
        expected.to_string()
    );

    let rewrite = *model.body().last().unwrap();
    let StmtKind::Rewrite { body, .. } = &model.statement(rewrite).kind else {
        panic!("expected a rewrite");
    };
    let [replace, erase] = body[..] else {
        panic!("expected a replace and an erase");
    };
    let StmtKind::Replace {
        matched,
        replacement,
    } = model.statement(replace).kind
    else {
        panic!("expected a replace");
    };
    let replace_id = codegen.statement_ident(replace);
    let expected = quote! {
        let #replace_id = ::kirin_wildcard::Replace::< <L as ::kirin_wildcard::__private::ir::Dialect>::Type>::new(stage, value_r, value_x).id;
    };
    assert_eq!(
        codegen
            .replace(replace, matched.value, replacement.value)
            .to_string(),
        expected.to_string()
    );

    // The erased statement is named by the `Statement` built for it.
    let StmtKind::Erase { stmt: target } = model.statement(erase).kind else {
        panic!("expected an erase");
    };
    let (erase_id, target_id) = (
        codegen.statement_ident(erase),
        codegen.statement_ident(target),
    );
    let expected = quote! {
        let #erase_id = ::kirin_wildcard::Erase::< <L as ::kirin_wildcard::__private::ir::Dialect>::Type>::new(stage, #target_id).id;
    };
    assert_eq!(
        codegen.erase(erase, target).to_string(),
        expected.to_string()
    );
}

#[test]
fn rewrite_builds_its_body_block_then_the_rewrite() {
    let item: syn::ItemFn = parse_quote!(
        fn add_zero() {
            let r = match_stmt![Arith::add(x, y)];
            rewrite!(r, {
                replace!(r, x);
                erase!(r);
            })
        }
    );
    let codegen = RuleCodegen::new(RuleParser::parse(&item).unwrap(), item, args());
    let model = &codegen.model;

    let rewrite = *model.body().last().unwrap();
    let StmtKind::Rewrite { root, body, .. } = &model.statement(rewrite).kind else {
        panic!("expected a rewrite");
    };
    let (rewrite_id, root_id) = (
        codegen.statement_ident(rewrite),
        codegen.statement_ident(*root),
    );
    let actions = body.iter().map(|&s| codegen.statement(s));
    let action_ids = body.iter().map(|&s| codegen.statement_ident(s));
    // The root is named by the `Statement` built for it.
    let expected = quote! {
        #(#actions)*
        let rewrite_body = stage.block().name("add_zero_rw")#(.stmt(#action_ids))*.new();
        let #rewrite_id = ::kirin_wildcard::Rewrite::< <L as ::kirin_wildcard::__private::ir::Dialect>::Type>::new(stage, #root_id, rewrite_body).id;
    };
    assert_eq!(
        codegen.rewrite(rewrite, *root, body, None).to_string(),
        expected.to_string()
    );
}

#[test]
fn rewrite_ends_its_body_block_in_the_walk_result() {
    let item: syn::ItemFn = parse_quote!(
        fn neg_skip() {
            let r = match_stmt![Arith::neg(x)];
            rewrite!(r, {
                replace!(r, x);
                skip!()
            })
        }
    );
    let codegen = RuleCodegen::new(RuleParser::parse(&item).unwrap(), item, args());
    let model = &codegen.model;

    let rewrite = *model.body().last().unwrap();
    let StmtKind::Rewrite {
        root,
        body,
        walk_result,
    } = &model.statement(rewrite).kind
    else {
        panic!("expected a rewrite");
    };
    let walk_result = walk_result.expect("the body ends in `skip!()`");
    let rewrite_id = codegen.statement_ident(rewrite);
    let root_id = codegen.statement_ident(*root);
    let walk_result_id = codegen.statement_ident(walk_result);
    let [replace] = body.as_slice() else {
        panic!("expected one action");
    };
    let replace_code = codegen.statement(*replace);
    let replace_id = codegen.statement_ident(*replace);
    let expected = quote! {
        #replace_code
        let #walk_result_id = ::kirin_wildcard::Skip::< <L as ::kirin_wildcard::__private::ir::Dialect>::Type>::new(stage).id;
        let rewrite_body = stage.block().name("neg_skip_rw").stmt(#replace_id).terminator(#walk_result_id).new();
        let #rewrite_id = ::kirin_wildcard::Rewrite::< <L as ::kirin_wildcard::__private::ir::Dialect>::Type>::new(stage, #root_id, rewrite_body).id;
    };
    assert_eq!(
        codegen
            .rewrite(rewrite, *root, body, Some(walk_result))
            .to_string(),
        expected.to_string()
    );
}

#[test]
fn walk_result_builds_the_walk_result_terminator() {
    let item: syn::ItemFn = parse_quote!(
        fn neg_decide() {
            let r = match_stmt![Arith::neg(x)];
            rewrite!(r, {
                replace!(r, x);
                decide(x)
            })
        }
    );
    let codegen = RuleCodegen::new(RuleParser::parse(&item).unwrap(), item, args());
    let model = &codegen.model;

    let walk_result = model.walk_result().expect("the body ends in a native call");
    let StmtKind::WalkResult(WalkResult::Value(value)) = &model.statement(walk_result).kind else {
        panic!("expected a walk result value");
    };
    let walk_result_id = codegen.statement_ident(walk_result);
    let value_id = codegen.value_ident(value.value);
    let expected = quote! {
        let #walk_result_id = ::kirin_wildcard::WalkResultOf::< <L as ::kirin_wildcard::__private::ir::Dialect>::Type>::new(stage, #value_id).id;
    };
    assert_eq!(
        codegen.statement(walk_result).to_string(),
        expected.to_string()
    );
}

// --- pattern ---

#[test]
fn pattern_builds_its_body_with_the_rewrite_as_terminator() {
    let item: syn::ItemFn = parse_quote!(
        fn add_zero() {
            let r = match_stmt![Arith::add(x, y)];
            rewrite!(r, {
                replace!(r, x);
                erase!(r);
            })
        }
    );
    let codegen = RuleCodegen::new(RuleParser::parse(&item).unwrap(), item, args());
    let model = &codegen.model;

    let body = model.body();
    let code = body.iter().map(|&s| codegen.statement(s));
    let (rewrite, matched) = body.split_last().unwrap();
    let ids = matched.iter().map(|&s| codegen.statement_ident(s));
    let rewrite_id = codegen.statement_ident(*rewrite);
    let expected = quote! {
        #(#code)*
        let pattern_body = stage
            .block()
            .name("add_zero_pat")
            #(.stmt(#ids))*
            .terminator(#rewrite_id)
            .new();
        let pattern_name = stage
            .symbol_table_mut()
            .intern(::std::string::String::from("add_zero"));
        let pattern = ::kirin_wildcard::Pattern::< <L as ::kirin_wildcard::__private::ir::Dialect>::Type>::new(stage, pattern_name, pattern_body).id;
    };
    assert_eq!(codegen.pattern().to_string(), expected.to_string());
}

// --- whole expansion ---

/// The whole expansion of a rule using every kind of statement: holes, a named
/// statement, `_`, a constraint, a native call and a statement built in the
/// rewrite's body, `replace!` and `erase!`. A snapshot, so a change to the
/// generated code shows up as a readable diff.
#[test]
fn generate_expands_a_rule_using_every_statement() {
    let item: syn::ItemFn = parse_quote!(
        /// Rewrites `-x + _` into `-log2(x)` when `x` is a power of two.
        pub fn rule() {
            let a = match_stmt![Arith::neg(x)];
            let s @ r = match_stmt![Arith::add(a, _)];
            is_power_of_two(x);
            rewrite!(s, {
                let k = math::log2(x);
                let n = create![Arith::neg(k)];
                replace!(r, n);
                erase!(s);
            })
        }
    );
    let code = RuleCodegen::generate(RuleParser::parse(&item).unwrap(), item, args());
    insta::assert_snapshot!(kirin_test_utils::rustfmt(code.to_string()));
}

/// The whole expansion of a rule whose native calls use `?` and bind
/// several values or none: a fallible check returns `Ok(None)` on `None`, a
/// fallible action propagates its error, and the results are split into one
/// `NativeValue` each.
#[test]
fn generate_expands_native_calls_with_try() {
    let item: syn::ItemFn = parse_quote!(
        fn rule() {
            let r = match_stmt![Arith::neg(x)];
            let v = constant_value(x)?;
            is_small(v);
            rewrite!(r, {
                let (q, k) = split(v);
                emit(q, k)?;
                replace!(r, x);
            })
        }
    );
    let code = RuleCodegen::generate(RuleParser::parse(&item).unwrap(), item, args());
    insta::assert_snapshot!(kirin_test_utils::rustfmt(code.to_string()));
}

/// The whole expansion of a rule generic over its language, bounded by a
/// `From` for each dialect it uses. The generated function keeps the
/// parameter and the bounds, adds the ones its body needs of any language,
/// and converts the statements it matches and builds with
/// `PatternLanguage::stmt`, whose `Embed` route those `From`s give.
#[test]
fn generate_expands_a_rule_generic_over_its_language() {
    let item: syn::ItemFn = parse_quote!(
        /// Rewrites `-a == -b` into `a == b` in any language containing
        /// `Arith` and `Cmp`.
        pub fn eq_of_negs<L>()
        where
            L: From<Arith<L::Type>> + From<Cmp<L::Type>>,
        {
            let na = match_stmt![Arith::neg(a)];
            let nb = match_stmt![Arith::neg(b)];
            let r = match_stmt![Cmp::eq(na, nb)];
            rewrite!(r, {
                let eq = create![Cmp::eq(a, b)];
                replace!(r, eq);
            })
        }
    );
    let code = RuleCodegen::generate(RuleParser::parse(&item).unwrap(), item, args());
    insta::assert_snapshot!(kirin_test_utils::rustfmt(code.to_string()));
}
