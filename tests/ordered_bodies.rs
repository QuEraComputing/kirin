//! Ordered bodies, forward references and printing order, against syntax
//! that shares keywords and operand shapes with the body around it.
use kirin::ir::{InsertionPoint, Rewriter};
use kirin::parsers::{EmitContext, HasParserEmitIR, parse_ast};
use kirin::prelude::*;
use kirin_arith::ArithType;
use kirin_test_utils::roundtrip;

#[derive(Debug, Clone, PartialEq, Dialect, HasParser, PrettyPrint)]
#[kirin(type = ArithType)]
enum Ordered {
    #[chumsky(format = "$kernel ({body:ports}) {{ {body:statements} return {body:yields} }}")]
    Kernel { body: DiGraph },
    #[chumsky(format = "$bracketed ({body:ports}) {{ {body:statements} out [[ ]] {body:yields} }}")]
    Bracketed { body: DiGraph },
    // Shares its keyword with the kernel's exit.
    #[chumsky(format = "$return {0}")]
    Return(SSAValue),
    #[chumsky(format = "$copy {input}")]
    Copy {
        input: SSAValue,
        result: ResultValue,
    },
    #[chumsky(format = "$sink {values}")]
    Sink { values: Vec<SSAValue> },
    #[chumsky(format = "$opt {a}[ {b}]")]
    Opt { a: SSAValue, b: Option<SSAValue> },
    #[chumsky(format = "$wrap {body}")]
    Wrap { body: DiGraph },
    #[chumsky(format = "$two {b} then {a}")]
    Two { a: Block, b: Block },
    // Operand lists and optional operands followed by a literal `=`.
    #[chumsky(format = "$assign {dsts} = {src}")]
    Assign { dsts: Vec<SSAValue>, src: SSAValue },
    #[chumsky(format = "$set[ {a} =] {b}")]
    Set { a: Option<SSAValue>, b: SSAValue },
    #[chumsky(format = "$mv {xs}[ = {y}]")]
    Move {
        xs: Vec<SSAValue>,
        y: Option<SSAValue>,
    },
    #[chumsky(format = "$mt {xs}[ : {t}][ = {y}]")]
    MoveTyped {
        xs: Vec<SSAValue>,
        t: Option<u32>,
        y: Option<SSAValue>,
    },
    // The exit's keyword can also continue an optional section.
    #[chumsky(format = "$arrow ({body:ports}) {{ {body:statements} -> {body:yields} }}")]
    Arrow { body: DiGraph },
    #[chumsky(format = "$f {a}[ -> {b}]")]
    F { a: SSAValue, b: Option<SSAValue> },
}

fn emits(text: &str) -> Result<(), String> {
    let ast = parse_ast::<Ordered>(text).map_err(|err| format!("{err:?}"))?;
    let mut stage = BuilderStageInfo::<Ordered>::default();
    Ordered::emit_parsed(&ast, &mut EmitContext::new(&mut stage))
        .map_err(|err| format!("{err:?}"))?;
    stage
        .finalize()
        .map(|_| ())
        .map_err(|err| format!("{err:?}"))
}

#[test]
fn the_exit_ends_the_statements_even_when_a_statement_shares_its_keyword() {
    for text in [
        "kernel (%x: f64) {\n  %v = copy %x\n  return %v\n}",
        "kernel (%x: f64) {\n  return %x\n}",
    ] {
        let (stage, stmt) = roundtrip::emit_statement::<Ordered>(text, &[]);
        assert_eq!(roundtrip::render_statement(&stage, stmt), text);
    }
    let (stage, stmt) = roundtrip::emit_statement::<Ordered>("return %x", &[("x", ArithType::F64)]);
    assert!(matches!(stmt.definition(&stage), Ordered::Return(_)));
}

#[test]
fn a_statement_may_start_with_the_exit_keyword_before_the_exit() {
    // The exit is the tail whose yields end the body.
    let text = "kernel (%x: f64) {\n  %v = copy %x\n  return %x\n  return %v\n}";
    let (stage, stmt) = roundtrip::emit_statement::<Ordered>(text, &[]);
    assert_eq!(roundtrip::render_statement(&stage, stmt), text);
    let Ordered::Kernel { body } = stmt.definition(&stage) else {
        panic!()
    };
    assert_eq!(body.expect_info(&stage).nodes().count(), 2);
}

#[test]
fn operands_followed_by_an_equals_sign_still_parse() {
    let operands = [
        ("a", ArithType::F64),
        ("b", ArithType::F64),
        ("c", ArithType::F64),
    ];
    for text in [
        "assign %a, %b = %c",
        "assign %a = %c",
        "set %a = %c",
        "set %c",
        "mv %a = %b",
        "mv %a, %b",
        "mt %a = %b",
        "mt %a : 3 = %b",
    ] {
        let (stage, stmt) = roundtrip::emit_statement::<Ordered>(text, &operands);
        assert_eq!(roundtrip::render_statement(&stage, stmt), text);
    }
}

#[test]
fn list_and_optional_operands_stop_before_the_next_results() {
    for text in [
        "kernel (%x: f64) {\n  sink\n  %v = copy %x\n  return %v\n}",
        "kernel (%x: f64) {\n  sink %x\n  %v = copy %x\n  return %v\n}",
        "kernel (%x: f64) {\n  opt %x\n  %v = copy %x\n  return %v\n}",
        "kernel (%x: f64) {\n  opt %x %x\n  %v = copy %x\n  return %v\n}",
        "kernel (%x: f64) {\n  %v = copy %x\n  sink %x, %v\n  %w = copy %v\n  return %w\n}",
    ] {
        let (stage, stmt) = roundtrip::emit_statement::<Ordered>(text, &[]);
        assert_eq!(roundtrip::render_statement(&stage, stmt), text);
    }
}

#[test]
fn escaped_brackets_in_an_ordered_tail_match_literal_brackets() {
    let text = "bracketed (%x: f64) {\n  %v = copy %x\n  out [ ] %v\n}";
    let (stage, stmt) = roundtrip::emit_statement::<Ordered>(text, &[]);
    let printed = roundtrip::render_statement(&stage, stmt);
    let (stage, stmt) = roundtrip::emit_statement::<Ordered>(&printed, &[]);
    assert_eq!(roundtrip::render_statement(&stage, stmt), printed);
}

/// Replace the first node of `body` with a new copy of `input`, appended
/// last, as a rewrite pass would. Returns the reprinted statement.
fn replace_first_node(text: &str, body: impl Fn(&Ordered) -> DiGraph) -> String {
    let (mut stage, stmt) = roundtrip::emit_statement::<Ordered>(text, &[]);
    let graph = body(stmt.definition(&stage));
    let old = graph.expect_info(&stage).first_member().unwrap();
    let Ordered::Copy {
        input,
        result: old_result,
    } = old.definition(&stage).clone()
    else {
        panic!("the first node is a copy")
    };
    {
        let mut rw = Rewriter::new(&mut stage);
        let result = rw.new_result(ArithType::F64);
        rw.create(
            InsertionPoint::DiGraph(graph),
            Ordered::Copy { input, result },
        )
        .unwrap();
        rw.replace_all_uses(old_result, result).unwrap();
        rw.erase_statement(old).unwrap();
    }
    roundtrip::render_statement(&stage, stmt)
}

#[test]
fn a_read_through_a_nested_yield_orders_the_definition_first() {
    let text = "kernel (%x: f64) {\n  %a = copy %x\n  wrap digraph ^w {\n    yield %a;\n  }\n  return %x\n}";
    let printed = replace_first_node(text, |stmt| match stmt {
        Ordered::Kernel { body } => *body,
        _ => panic!(),
    });
    emits(&printed).unwrap_or_else(|err| panic!("{err}\n{printed}"));
}

#[derive(Debug, Clone, PartialEq, Dialect, HasParser, PrettyPrint)]
#[kirin(type = ArithType)]
#[chumsky(isolated)]
enum Isolated {
    #[chumsky(format = "$iso {body}")]
    Graph { body: DiGraph },
    #[chumsky(format = "$copy {input}")]
    Copy {
        input: SSAValue,
        result: ResultValue,
    },
}

#[test]
fn an_isolated_graph_prints_definitions_before_uses() {
    let text = "iso digraph ^d(%x: f64) {\n  %a = copy %x;\n  %b = copy %a;\n  yield %b;\n}";
    let (mut stage, stmt) = roundtrip::emit_statement::<Isolated>(text, &[]);
    let Isolated::Graph { body } = stmt.definition(&stage).clone() else {
        panic!()
    };
    let old = body.expect_info(&stage).first_member().unwrap();
    let Isolated::Copy {
        input,
        result: old_result,
    } = old.definition(&stage).clone()
    else {
        panic!()
    };
    {
        let mut rw = Rewriter::new(&mut stage);
        let result = rw.new_result(ArithType::F64);
        rw.create(
            InsertionPoint::DiGraph(body),
            Isolated::Copy { input, result },
        )
        .unwrap();
        rw.replace_all_uses(old_result, result).unwrap();
        rw.erase_statement(old).unwrap();
    }
    let printed = roundtrip::render_statement(&stage, stmt);
    let ast = parse_ast::<Isolated>(&printed).unwrap();
    let mut fresh = BuilderStageInfo::<Isolated>::default();
    Isolated::emit_parsed(&ast, &mut EmitContext::new(&mut fresh))
        .unwrap_or_else(|err| panic!("{err:?}\n{printed}"));
}

#[test]
fn forward_references_resolve_only_in_their_own_scope() {
    // A graph member may read a later member, from a nested block or a
    // nested graph too.
    emits("wrap digraph ^g(%p: f64) { %a = copy %b; %b = copy %p; yield %a; }").unwrap();
    emits("wrap digraph ^g(%p: f64) { two block ^x() { %q = copy %b; } then block ^y() { }; %b = copy %p; yield %b; }").unwrap();
    emits("wrap digraph ^g(%p: f64) { wrap digraph ^a { %q = copy %b; yield %q; }; %b = copy %p; yield %b; }").unwrap();
    for text in [
        // A block-local definition does not resolve a reference from
        // another body.
        "wrap digraph ^g(%p: f64) { two block ^x() { %q = copy %b; } then block ^y() { %b = copy %p; }; yield %p; }",
        // A reference that is never defined is an error, not a placeholder.
        "wrap digraph ^g(%p: f64) { two block ^x() { %q = copy %zz; } then block ^y() { }; yield %p; }",
        "wrap digraph ^g(%p: f64) { %a = copy %zz; yield %a; }",
        "wrap digraph ^g(%p: f64) { wrap digraph ^a { %q = copy %zz; yield %q; }; yield %p; }",
        // A block is dominance ordered, even inside a graph.
        "wrap digraph ^g(%p: f64) { two block ^x() { %q = copy %b; %b = copy %p; } then block ^y() { }; yield %p; }",
    ] {
        let err = emits(text).expect_err(text);
        assert!(err.contains("UndefinedSSA"), "{text}: {err}");
    }
}

#[test]
fn unresolved_names_are_reported_in_first_use_order() {
    for text in [
        "wrap digraph ^g(%p: f64) { sink %done, %z, %a, %z; %done = copy %p; yield %p; }",
        // The inner graph contributes more pending names than the outer one.
        "wrap digraph ^g(%p: f64) { sink %z; wrap digraph ^h { sink %a, %b, %z; yield %a; }; yield %p; }",
    ] {
        let err = emits(text).unwrap_err();
        assert!(err.contains("UndefinedSSA(\"z\")"), "{err}");
    }
}

#[test]
fn nested_pending_names_share_their_eventual_definitions() {
    emits(
        "wrap digraph ^g(%p: f64) {
            sink %a;
            wrap digraph ^h {
                sink %b;
                wrap digraph ^i { sink %a, %b, %c, %d; yield %c; };
                %b = copy %d;
                yield %b;
            };
            %c = copy %p;
            %d = copy %c;
            %a = copy %d;
            yield %a;
        }",
    )
    .unwrap();
}

#[test]
fn graph_resolves_many_pending_definitions_in_reverse_order() {
    use std::fmt::Write;

    let mut text = String::from("wrap digraph ^g(%x0: f64) {");
    for i in (2..=2048).step_by(2) {
        write!(text, " %x{i} = copy %x{};", i - 1).unwrap();
    }
    for i in (1..2048).step_by(2).rev() {
        write!(text, " %x{i} = copy %x{};", i - 1).unwrap();
    }
    text.push_str(" yield %x2048; }");
    emits(&text).unwrap();
}

#[test]
fn abbreviating_a_deeply_nested_ordered_body_prints_nothing_nested() {
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(|| {
            let mut builder = BuilderStageInfo::<Ordered>::default();
            let mut stmt = builder
                .statement()
                .definition(Ordered::Sink { values: vec![] })
                .new();
            for _ in 0..20_000 {
                let body = builder.digraph().node(stmt).new();
                stmt = builder
                    .statement()
                    .definition(Ordered::Kernel { body })
                    .new();
            }
            let stage = builder.finalize().unwrap();
            let doc = kirin::pretty::Document::new(kirin::pretty::Config::default(), &stage);
            let mut rendered = String::new();
            doc.print_statement_abbreviated(&stmt)
                .render_fmt(80, &mut rendered)
                .unwrap();
            assert_eq!(rendered, "kernel () {...}");
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn no_statement_can_take_the_exit() {
    for text in [
        "arrow (%x: f64) {\n  f %x\n  -> %x\n}",
        "arrow (%x: f64) {\n  f %x -> %x\n  -> %x\n}",
        "arrow (%x: f64) {\n  f %x\n  ->\n}",
    ] {
        let (stage, stmt) = roundtrip::emit_statement::<Ordered>(text, &[]);
        assert_eq!(roundtrip::render_statement(&stage, stmt), text);
    }
    let err = parse_ast::<Ordered>("arrow (%x: f64) { f %x }").unwrap_err();
    assert!(err[0].message.contains("expected `->`"), "{err:?}");
}

#[test]
fn variadic_operands_scale_to_long_lists() {
    let source = format!("sink {}", vec!["%x"; 4096].join(", "));
    let parsed = parse_ast::<Ordered>(&source).unwrap();
    let OrderedAST::Sink { values } = parsed.root() else {
        panic!("expected sink")
    };
    assert_eq!(values.len(), 4096);
    assert_eq!(values[4095].name.span.end, source.len());
}

#[test]
fn malformed_results_and_operands_are_rejected() {
    for source in [
        "% = copy %x",
        "%x, = copy %y",
        "sink %x,,",
        "sink %x: missing",
    ] {
        assert!(parse_ast::<Ordered>(source).is_err(), "{source}");
    }
}

#[test]
fn operand_and_result_list_errors_list_every_continuation() {
    let kernel = |body: &str| format!("kernel (%x: f64) {{ {body} return %x }}");
    for (source, message, span) in [
        // Result names that end the operands are reported as a whole.
        (
            "sink %a =".to_string(),
            "found '%a' expected something else",
            5..9,
        ),
        (
            "sink %x %a , %a =".to_string(),
            "found '%a' expected ':', ',', or end of input",
            8..10,
        ),
        (
            "mv %x %a = copy %x".to_string(),
            "found '%a' expected ':', ',', '=', or end of input",
            6..8,
        ),
        (
            "sink %x: f64 %a".to_string(),
            "found '%a' expected ',', or end of input",
            13..15,
        ),
        (
            "sink =".to_string(),
            "found '=' expected SSA value, or end of input",
            5..6,
        ),
        (
            "sink %x, =".to_string(),
            "found '=' expected SSA value, or end of input",
            9..10,
        ),
        // A result name list can continue with `,`.
        (
            "%a".to_string(),
            "found end of input expected ',', or '='",
            2..2,
        ),
        (
            kernel("sink %x %a :"),
            "found ':' expected ',', or '='",
            30..31,
        ),
    ] {
        let errors = parse_ast::<Ordered>(&source).unwrap_err();
        assert_eq!(errors[0].message, message, "{source}");
        assert_eq!(errors[0].span.into_range(), span, "{source}");
    }
}

/// A graph body's undefined name becomes a forward reference that is never
/// defined. The emission fails, and what it created is discarded, so no
/// statement is left reading the reference and later sessions on the stage
/// do not report it.
#[test]
fn a_failed_graph_emission_leaves_the_stage_usable() {
    let valid = "wrap digraph ^h(%q: f64) { %c = copy %q; yield %c; }";
    for broken in [
        "wrap digraph ^g(%p: f64) { %a = copy %zz; yield %a; }",
        "wrap digraph ^g(%p: f64) { %a = copy %p; yield %zz; }",
        "wrap digraph ^g(%p: f64) { %a = copy %p; wrap digraph ^i(%r: f64) { %b = copy %zz; yield %b; }; yield %a; }",
    ] {
        let mut stage = StageInfo::<Ordered>::default();
        let err = ParseStatementTextExt::parse_statement(&mut stage, broken)
            .expect_err("`%zz` is never defined");
        assert!(
            matches!(err, ChumskyError::Emit(EmitError::UndefinedSSA(ref name)) if name == "zz"),
            "{broken}: {err:?}"
        );
        assert_eq!(stage.statement_arena().iter().count(), 0, "{broken}");
        ParseStatementTextExt::parse_statement(&mut stage, valid)
            .unwrap_or_else(|err| panic!("after {broken}: {err:?}"));
        stage
            .with_builder(|_| ())
            .unwrap_or_else(|err| panic!("after {broken}: {err:?}"));
        kirin::ir::verify_derived(&stage).unwrap_or_else(|err| panic!("after {broken}: {err:?}"));

        // A builder that is not a session is finalized clean as well.
        let mut builder = BuilderStageInfo::<Ordered>::default();
        let err = ParseStatementTextExt::parse_statement(&mut builder, broken)
            .expect_err("`%zz` is never defined");
        assert!(matches!(err, ChumskyError::Emit(_)), "{broken}: {err:?}");
        ParseStatementTextExt::parse_statement(&mut builder, valid)
            .unwrap_or_else(|err| panic!("after {broken}: {err:?}"));
        builder
            .finalize()
            .unwrap_or_else(|err| panic!("after {broken}: {err:?}"));
    }
}

/// A failed parse is undone entirely: the stage has the same arenas, and so
/// gives the same ids, as a copy that never saw the failed text.
#[test]
fn a_failed_parse_restores_arena_lengths_and_ids() {
    let valid = "wrap digraph ^h(%q: f64) { %c = copy %q; yield %c; }";
    let broken = "wrap digraph ^g(%p: f64) { %a = copy %zz; yield %a; }";
    let lengths = |stage: &StageInfo<Ordered>| {
        [
            stage.ssa_arena().len(),
            stage.statement_arena().len(),
            stage.block_arena().len(),
            stage.digraph_arena().len(),
        ]
    };
    let mut stage = StageInfo::<Ordered>::default();
    ParseStatementTextExt::parse_statement(&mut stage, valid).expect("valid text");
    let mut clone = stage.clone();
    let before = lengths(&stage);
    let _ = ParseStatementTextExt::parse_statement(&mut stage, broken)
        .expect_err("`%zz` is never defined");
    assert_eq!(lengths(&stage), before);
    let next = ParseStatementTextExt::parse_statement(&mut stage, valid).expect("valid text");
    let expected = ParseStatementTextExt::parse_statement(&mut clone, valid).expect("valid text");
    assert_eq!(next, expected);
    assert_eq!(lengths(&stage), lengths(&clone));
    let dump = |stage: &StageInfo<Ordered>| {
        let ssas = stage.ssa_arena().iter().map(|i| format!("{:?}", **i));
        let stmts = stage.statement_arena().iter().map(|i| format!("{:?}", **i));
        ssas.chain(stmts).collect::<Vec<_>>()
    };
    assert_eq!(dump(&stage), dump(&clone));

    // The same holds on a builder that is not in a session.
    let mut builder = BuilderStageInfo::<Ordered>::default();
    ParseStatementTextExt::parse_statement(&mut builder, valid).expect("valid text");
    let before = (builder.next_ssa_id(), builder.statement_arena().next_id());
    let _ = ParseStatementTextExt::parse_statement(&mut builder, broken)
        .expect_err("`%zz` is never defined");
    assert_eq!(
        (builder.next_ssa_id(), builder.statement_arena().next_id()),
        before
    );
}

/// Inside a session, a failed parse through the lent `Builder` undoes only
/// its own attempt: the arenas and next ids are as before it, the earlier
/// statement stays, and a later valid parse in the same session commits.
#[test]
fn a_failed_parse_in_a_session_keeps_the_session_usable() {
    let valid = "wrap digraph ^h(%q: f64) { %c = copy %q; yield %c; }";
    let broken = "wrap digraph ^g(%p: f64) { %a = copy %zz; yield %a; }";
    let mut stage = StageInfo::<Ordered>::default();
    let mut clone = StageInfo::<Ordered>::default();
    let (first, second) = stage
        .try_with_builder(|b| -> Result<_, ChumskyError> {
            let first = ParseStatementTextExt::parse_statement(b, valid)?;
            let before = (
                b.next_ssa_id(),
                b.statement_arena().next_id(),
                b.block_arena().next_id(),
                b.digraph_arena().next_id(),
                b.block_arena().len(),
                b.statement_arena().len(),
            );
            let err = ParseStatementTextExt::parse_statement(b, broken)
                .expect_err("`%zz` is never defined");
            assert!(matches!(err, ChumskyError::Emit(_)), "{err:?}");
            let after = (
                b.next_ssa_id(),
                b.statement_arena().next_id(),
                b.block_arena().next_id(),
                b.digraph_arena().next_id(),
                b.block_arena().len(),
                b.statement_arena().len(),
            );
            assert_eq!(after, before);
            assert!(b.statement_arena().get(first).is_some());
            let second = ParseStatementTextExt::parse_statement(b, valid)?;
            Ok((first, second))
        })
        .expect("the session commits");
    let expected = clone
        .try_with_builder(|b| -> Result<_, ChumskyError> {
            Ok((
                ParseStatementTextExt::parse_statement(b, valid)?,
                ParseStatementTextExt::parse_statement(b, valid)?,
            ))
        })
        .expect("the session commits");
    assert_eq!((first, second), expected);
    let dump = |stage: &StageInfo<Ordered>| {
        let ssas = stage.ssa_arena().iter().map(|i| format!("{:?}", **i));
        let stmts = stage.statement_arena().iter().map(|i| format!("{:?}", **i));
        ssas.chain(stmts).collect::<Vec<_>>()
    };
    assert_eq!(dump(&stage), dump(&clone));
    kirin::ir::verify_derived(&stage).expect("derived facts are consistent");
}

/// `EmitContext::new` accepts a `&mut &mut BuilderStageInfo`, as callers that
/// hold the builder by reference write it.
#[test]
fn emit_context_accepts_a_builder_reference() {
    let mut owned = BuilderStageInfo::<Ordered>::default();
    let mut stage: &mut BuilderStageInfo<Ordered> = &mut owned;
    let _ctx = EmitContext::new(&mut stage);
}
