use kirin::prelude::*;
use kirin_arith::ArithType;
use kirin_test_utils::roundtrip;

#[derive(Debug, Clone, PartialEq, HasParser, PrettyPrint)]
enum Exit {
    #[chumsky(format = "return")]
    Return,
    #[chumsky(format = "finish")]
    Finish,
}

#[derive(Debug, Clone, PartialEq, Dialect, HasParser, PrettyPrint)]
#[kirin(type = ArithType)]
enum Kernel {
    #[chumsky(format = "$kernel {:name}({body:ports}) {{
        {body:statements}
        {exit} {body:yields}
    }}")]
    Entry {
        #[kirin(callable_body)]
        body: DiGraph,
        exit: Exit,
    },
    #[wraps]
    Loop(Loop),
    #[chumsky(format = "$choose ({left:ports}) {{
            {left:statements}
            {left_exit} {left:yields}
        }} else ({right:ports}) {{
            {right:statements}
            {right_exit} {right:yields}
        }} cost {cost}")]
    Choose {
        right: DiGraph,
        right_exit: Exit,
        left: DiGraph,
        left_exit: Exit,
        cost: u32,
    },
    #[wraps]
    Race(Race),
    #[chumsky(format = "$copy {input}")]
    Copy {
        input: SSAValue,
        result: ResultValue,
    },
    #[chumsky(format = "$guard {body}")]
    Guard { body: Block },
}

#[test]
fn roundtrip_ordered_regions() {
    for text in [
        "choose (%x: f64) {\n  %v = copy %x\n  return %v\n} else (%x: f64) {\n  %v = copy %x\n  finish\n} cost 7",
        "kernel @two(%x: f64, %y: f64) {\n  race (%a = %x) {\n    %p = copy %a\n    give %a when %p\n  } or (%a = %y) {\n    %p = copy %a\n    send %a if %p\n  }\n  return %x\n}",
        "kernel @empty() {\n  finish\n}",
        "kernel @nest(%x: f64) {\n  choose (%y: f64) {\n    %v = copy %y\n    return %v\n  } else () {\n    finish\n  } cost 1\n  return %x\n}",
        "kernel @task(%x: f64) {\n  %r = loop 3 bind (%a = %x) {\n    %b = copy %a\n    give %a when %b\n  }\n  return %r\n}",
    ] {
        let (stage, statement) = roundtrip::emit_statement::<Kernel>(text, &[]);
        if let Kernel::Choose { left, right, .. } = statement.definition(&stage) {
            for (graph, label) in [(left, "left"), (right, "right")] {
                let sym = graph.expect_info(&stage).name().unwrap();
                assert_eq!(stage.symbol_table().resolve(sym).unwrap(), label);
            }
            assert_eq!(roundtrip::render_statement(&stage, statement), text);
        } else {
            use kirin::parsers::{FunctionDefinition, parse_ast};
            use kirin::pretty::{Config, Document};
            let (name, _) = parse_ast::<FunctionDefinition<Kernel>>(text).unwrap();
            let mut program = Program::<StageInfo<Kernel>>::new();
            let symbol = program.intern(name);
            let doc =
                Document::with_global_symbols(Config::default(), &stage, program.global_symbols());
            doc.set_function_name(Some(symbol));
            let mut rendered = String::new();
            doc.print_statement(&statement)
                .render_fmt(80, &mut rendered)
                .unwrap();
            assert_eq!(rendered, text);
        }
    }
}

#[test]
fn ordered_regions_reject_forward_references_and_implicit_captures() {
    use kirin::parsers::{EmitContext, HasParserEmitIR, parse_ast};
    for text in [
        "choose (%a: f64) { %v = copy %a return %v } else () { return %v } cost 0",
        // A result-first declaration must not make the result visible in its own carry list.
        "kernel @k(%x: f64) { %r = loop 3 bind (%a = %r) { %b = copy %a give %a when %b } return %r }",
        "kernel @k(%x: f64) { %a = copy %b %b = copy %x return %a }",
        "kernel @k(%x: f64) { %r = loop 3 bind (%a = %x) { %b = copy %x give %a when %b } return %r }",
    ] {
        let ast = parse_ast::<Kernel>(text).unwrap();
        let mut stage = BuilderStageInfo::<Kernel>::default();
        assert!(Kernel::emit_parsed(&ast, &mut EmitContext::new(&mut stage)).is_err());
    }
}

#[test]
fn sibling_regions_own_distinct_ports_and_resolve_outer_operands() {
    let (stage, root) = roundtrip::emit_statement::<Kernel>(
        "kernel @f(%x: f64, %y: f64) {
            race (%x = %y) { %p = copy %x give %x when %p }
            or (%x = %x) { %p = copy %x send %x if %p }
            return %x
        }",
        &[],
    );
    let Kernel::Entry { body, .. } = root.definition(&stage) else {
        panic!()
    };
    let outer = body.expect_info(&stage);
    assert_eq!(
        stage.symbol_table().resolve(outer.name().unwrap()).unwrap(),
        "body"
    );
    let race = outer.first_member().unwrap();
    let Kernel::Race(Race { a, b, xs, ys }) = race.definition(&stage) else {
        panic!()
    };
    let x = SSAValue::from(outer.ports()[0]);
    let y = SSAValue::from(outer.ports()[1]);
    assert_eq!(xs, &[y]);
    assert_eq!(ys, &[x]);
    assert_eq!(outer.yields(), &[x]);
    assert_ne!(a, b);
    assert_ne!(a.expect_info(&stage).ports(), b.expect_info(&stage).ports());
    for (graph, label) in [(a, "a"), (b, "b")] {
        let sym = graph.expect_info(&stage).name().unwrap();
        assert_eq!(stage.symbol_table().resolve(sym).unwrap(), label);
        let inner = graph.expect_info(&stage);
        assert_eq!(inner.parent(), Some(race));
        let local = SSAValue::from(inner.ports()[0]);
        assert_ne!(local, x);
        assert_ne!(local, y);
        let copy = inner.first_member().unwrap();
        assert_eq!(copy.owner(&stage), Some(race));
        let Kernel::Copy { input, result } = copy.definition(&stage) else {
            panic!()
        };
        assert_eq!(*input, local);
        assert_eq!(inner.yields(), &[local, SSAValue::from(*result)]);
    }
}

#[test]
fn malformed_regions_are_parse_errors() {
    for source in [
        "choose () { finish } @r() { finish } cost 0",
        "choose () { finish } else () { finish }",
        "race (%a = %x) { give %a when %a } or (%b = %x) { give %b when %b }",
        "loop 2 bind (%a = %b) { give %a when }",
    ] {
        assert!(
            kirin::parsers::parse_ast::<Kernel>(source).is_err(),
            "{source}"
        );
    }
}

#[path = "support/graph_statements.rs"]
mod statements;
use statements::{Loop, Race, Shift};

#[derive(Clone, Debug, PartialEq, Dialect, HasParser, PrettyPrint)]
#[kirin(type = ArithType)]
enum Namespaced {
    #[wraps]
    #[chumsky(format = "first")]
    First(Loop),
    #[wraps]
    #[chumsky(format = "second")]
    Second(Loop),
    #[chumsky(format = "$copy {value}")]
    Copy {
        value: SSAValue,
        result: ResultValue,
    },
}

#[test]
fn namespace_selects_the_exact_wrapper() {
    for name in ["first", "second"] {
        let source =
            format!("%r = {name}.loop 3 bind (%a = %x) {{\n  %p = copy %a\n  give %a when %p\n}}");
        let (stage, stmt) =
            roundtrip::emit_statement::<Namespaced>(&source, &[("x", ArithType::F64)]);
        assert!(matches!(
            (name, stmt.definition(&stage)),
            ("first", Namespaced::First(_)) | ("second", Namespaced::Second(_))
        ));
        assert_eq!(roundtrip::render_statement(&stage, stmt), source);
    }
}

#[derive(Debug, Clone, PartialEq, Dialect, HasParser, PrettyPrint)]
#[kirin(type = ArithType)]
#[chumsky(format = "$barrier")]
struct Barrier;

#[derive(Debug, Clone, PartialEq, Dialect, HasParser, PrettyPrint)]
#[kirin(type = ArithType)]
#[chumsky(format = "$delay {ticks}")]
struct Delay {
    ticks: u32,
}

#[test]
fn leaf_asts_have_only_parsed_fields() {
    use kirin::parsers::parse_ast;
    let barrier: BarrierAST = parse_ast::<Barrier>("barrier").unwrap();
    assert_eq!(barrier, BarrierAST());
    let delay: DelayAST<'_> = parse_ast::<Delay>("delay 4").unwrap();
    let DelayAST { ticks } = delay;
    assert_eq!(ticks, 4);
    let (stage, stmt) = roundtrip::emit_statement::<Barrier>("barrier", &[]);
    assert_eq!(roundtrip::render_statement(&stage, stmt), "barrier");
}

#[derive(Debug, Clone, PartialEq, Dialect, HasParser, PrettyPrint)]
#[kirin(type = ArithType)]
#[chumsky(format = "$tag {value}")]
struct Tagged<T: Clone + PartialEq + std::fmt::Debug + 'static> {
    value: u32,
    #[kirin(default)]
    tag: std::marker::PhantomData<T>,
}

#[test]
fn erased_ir_parameter_is_selected_at_emission() {
    use kirin::parsers::{EmitContext, HasParserEmitIR, parse_ast};
    let parsed: TaggedAST<'_> = parse_ast::<Tagged<u32>>("tag 7").unwrap();
    let TaggedAST { value } = parsed;
    assert_eq!(value, 7);
    assert_eq!(parsed, parse_ast::<Tagged<bool>>("tag 7").unwrap());
    let mut stage = BuilderStageInfo::<Tagged<bool>>::default();
    let stmt = Tagged::<bool>::emit_parsed(&parsed, &mut EmitContext::new(&mut stage)).unwrap();
    assert_eq!(stmt.definition(&stage.finalize().unwrap()).value, 7);
    let mut stage = BuilderStageInfo::<Tagged<u32>>::default();
    let stmt = kirin::parsers::EmitIR::emit(&parsed, &mut EmitContext::new(&mut stage)).unwrap();
    assert_eq!(stmt.definition(&stage.finalize().unwrap()).value, 7);
    let (stage, stmt) = roundtrip::emit_statement::<Tagged<u32>>("tag 7", &[]);
    assert_eq!(roundtrip::render_statement(&stage, stmt), "tag 7");
}

#[derive(Debug, Clone, PartialEq, Dialect, HasParser, PrettyPrint)]
#[kirin(type = ArithType)]
enum Region {
    #[chumsky(format = "$nested ({body:ports}) {{ {body:statements} finish {body:yields} }}")]
    Nested { body: DiGraph },
    #[chumsky(format = "$wait {ticks}")]
    Wait { ticks: u32 },
}

#[test]
fn recursive_enum_is_the_parser_output() {
    use kirin::parsers::parse_ast;
    let text = "nested () { wait 4 finish }";
    let root: RegionAST<'_> = parse_ast::<Region>(text).unwrap();
    assert_eq!(root, root.clone());
    match root {
        RegionAST::Nested { body } => assert_eq!(body.statements.len(), 1),
        RegionAST::Wait { .. } => panic!("expected nested graph"),
    }
    roundtrip::emit_statement::<Region>(text, &[]);
}

#[derive(Debug, Clone, PartialEq, Dialect, HasParser, PrettyPrint)]
#[kirin(type = ArithType)]
enum TaggedLanguage {
    #[wraps]
    #[chumsky(format = "flag")]
    Flag(Tagged<bool>),
    #[wraps]
    #[chumsky(format = "number")]
    Number(Tagged<u32>),
}

#[test]
fn wrapped_dialects_restore_erased_types_by_variant() {
    for text in ["flag.tag 7", "number.tag 7"] {
        let (stage, stmt) = roundtrip::emit_statement::<TaggedLanguage>(text, &[]);
        match stmt.definition(&stage) {
            TaggedLanguage::Flag(value) => assert_eq!((text, value.value), ("flag.tag 7", 7)),
            TaggedLanguage::Number(value) => assert_eq!((text, value.value), ("number.tag 7", 7)),
        }
        assert_eq!(roundtrip::render_statement(&stage, stmt), text);
    }
}

#[derive(Debug, Clone, PartialEq, Dialect, HasParser, PrettyPrint)]
#[kirin(type = ArithType)]
#[wraps]
struct WrappedRegion(Region);

#[test]
fn wrapped_recursive_statement_uses_its_host() {
    use kirin::parsers::{EmitContext, HasParserEmitIR, parse_ast};
    let root: RegionAST<'_, WrappedRegion> =
        parse_ast::<WrappedRegion>("nested () { wait 4 finish }").unwrap();
    let mut stage = BuilderStageInfo::default();
    let stmt = WrappedRegion::emit_parsed(&root, &mut EmitContext::new(&mut stage)).unwrap();
    let stage = stage.finalize().unwrap();
    let WrappedRegion(Region::Nested { body }) = stmt.definition(&stage) else {
        panic!()
    };
    let nested = body.expect_info(&stage).first_member().unwrap();
    assert!(matches!(
        nested.definition(&stage),
        WrappedRegion(Region::Wait { ticks: 4 })
    ));
}

#[derive(Clone, Debug, PartialEq, Dialect, HasParser)]
#[kirin(type = T)]
#[chumsky(format = "$count {value}")]
struct Count<T>
where
    T: kirin::ir::CompileTimeValue + 'static,
{
    value: u32,
    #[kirin(default)]
    marker: std::marker::PhantomData<T>,
}

#[test]
fn erased_ir_type_keeps_where_bounds_at_emission() {
    use kirin::parsers::{EmitContext, HasParserEmitIR, parse_ast};
    let ast: CountAST<'_> = parse_ast::<Count<ArithType>>("count 3").unwrap();
    let mut stage = BuilderStageInfo::default();
    let stmt = Count::<ArithType>::emit_parsed(&ast, &mut EmitContext::new(&mut stage)).unwrap();
    assert_eq!(stmt.definition(&stage.finalize().unwrap()).value, 3);
}

// A retained default would precede the required host parameter once another
// parameter is erased, which Rust rejects.
#[derive(Debug, Clone, PartialEq, Dialect, HasParser, PrettyPrint)]
#[kirin(type = ArithType)]
enum Defaulted<
    T: Clone + PartialEq + std::fmt::Debug + kirin::pretty::PrettyPrint + 'static = u32,
    Tag: Clone + PartialEq + std::fmt::Debug + 'static = (),
> {
    #[chumsky(
        format = "$scoped {value} ({body:ports}) {{ {body:statements} finish {body:yields} }}"
    )]
    Scoped {
        value: T,
        body: DiGraph,
        #[kirin(default)]
        tag: std::marker::PhantomData<Tag>,
    },
    #[chumsky(format = "$wait {ticks}")]
    Wait { ticks: u32 },
}

#[test]
fn retained_defaults_coexist_with_an_erased_parameter() {
    let text = "scoped 3 () {\n  wait 4\n  finish\n}";
    let (stage, stmt) = roundtrip::emit_statement::<Defaulted>(text, &[]);
    assert_eq!(roundtrip::render_statement(&stage, stmt), text);
}

// The erased parameter must not survive in a retained parameter's bound.
trait ConvertsTo<U> {}
impl ConvertsTo<u64> for u32 {}

#[derive(Debug, Clone, PartialEq, Dialect, HasParser, PrettyPrint)]
#[kirin(type = ArithType)]
#[chumsky(format = "$convert {value}")]
struct Convert<
    T: Clone + PartialEq + std::fmt::Debug + kirin::pretty::PrettyPrint + ConvertsTo<U> + 'static,
    U: Clone + PartialEq + std::fmt::Debug + 'static,
> {
    value: T,
    #[kirin(default)]
    target: std::marker::PhantomData<U>,
}

#[test]
fn erased_parameter_is_dropped_from_retained_bounds() {
    let (stage, stmt) = roundtrip::emit_statement::<Convert<u32, u64>>("convert 9", &[]);
    assert_eq!(roundtrip::render_statement(&stage, stmt), "convert 9");
}

#[derive(Debug, Clone, PartialEq, Dialect, HasParser, PrettyPrint)]
#[kirin(type = ArithType)]
enum Library {
    #[wraps]
    #[chumsky(format = "lib")]
    Kernels(Kernel),
}

#[test]
fn function_definition_accepts_a_namespaced_keyword() {
    use kirin::parsers::{FunctionDefinition, parse_ast};
    let (name, _) =
        parse_ast::<FunctionDefinition<Library>>("lib.kernel @f(%x: f64) {\n  return %x\n}")
            .unwrap();
    assert_eq!(name, "f");
}

#[test]
fn abbreviation_collapses_ordered_bodies() {
    use kirin::pretty::{Config, Document};
    for (text, expected) in [
        (
            "choose (%x: f64) {\n  %v = copy %x\n  return %v\n} else () {\n  finish\n} cost 7",
            "choose (%x: f64) {...} else () {...} cost 7",
        ),
        (
            "race (%a = %x) {\n  %p = copy %a\n  give %a when %p\n} or (%a = %x) {\n  send %a if %a\n}",
            "race (%a = %x) {...} or (%a = %x) {...}",
        ),
    ] {
        let (stage, stmt) = roundtrip::emit_statement::<Kernel>(text, &[("x", ArithType::F64)]);
        let doc = Document::new(Config::default(), &stage);
        let mut rendered = String::new();
        doc.print_statement_abbreviated(&stmt)
            .render_fmt(80, &mut rendered)
            .unwrap();
        assert_eq!(rendered, expected);
    }
}

#[test]
fn rewritten_ordered_body_prints_definitions_before_uses() {
    use kirin::ir::{InsertionPoint, Rewriter};
    use kirin::parsers::{EmitContext, HasParserEmitIR, parse_ast};
    let text = "choose (%x: f64) {\n  %a = copy %x\n  %b = copy %a\n  return %b\n} else () {\n  finish\n} cost 0";
    let (mut stage, stmt) = roundtrip::emit_statement::<Kernel>(text, &[]);
    let Kernel::Choose { left, .. } = stmt.definition(&stage).clone() else {
        panic!()
    };
    let info = left.expect_info(&stage);
    let port = SSAValue::from(info.ports()[0]);
    let old = info.first_member().unwrap();
    let Kernel::Copy {
        result: old_result, ..
    } = old.definition(&stage).clone()
    else {
        panic!()
    };
    {
        let mut rw = Rewriter::new(&mut stage);
        let result = rw.new_result(ArithType::F64);
        let input = port;
        let new = rw
            .create(
                InsertionPoint::DiGraph(left),
                Kernel::Copy { input, result },
            )
            .unwrap();
        rw.replace_all_uses(old_result, result).unwrap();
        rw.erase_statement(old).unwrap();
        assert!(left.expect_info(rw.stage()).nodes().last() == Some(new));
    }
    let printed = roundtrip::render_statement(&stage, stmt);
    let ast = parse_ast::<Kernel>(&printed).unwrap();
    let mut fresh = BuilderStageInfo::<Kernel>::default();
    Kernel::emit_parsed(&ast, &mut EmitContext::new(&mut fresh))
        .unwrap_or_else(|err| panic!("{err:?}\n{printed}"));
}

#[test]
fn rewritten_ordered_body_orders_reads_from_nested_blocks() {
    use kirin::ir::{InsertionPoint, Rewriter};
    use kirin::parsers::{EmitContext, HasParserEmitIR, parse_ast};
    let text = "kernel @g(%x: f64) {\n  %a = copy %x\n  guard block ^b() {\n    %c = copy %a;\n  }\n  return %x\n}";
    let (mut stage, stmt) = roundtrip::emit_statement::<Kernel>(text, &[]);
    let Kernel::Entry { body, .. } = stmt.definition(&stage).clone() else {
        panic!()
    };
    let info = body.expect_info(&stage);
    let port = SSAValue::from(info.ports()[0]);
    let old = info.first_member().unwrap();
    let Kernel::Copy {
        result: old_result, ..
    } = old.definition(&stage).clone()
    else {
        panic!()
    };
    {
        let mut rw = Rewriter::new(&mut stage);
        let result = rw.new_result(ArithType::F64);
        rw.create(
            InsertionPoint::DiGraph(body),
            Kernel::Copy {
                input: port,
                result,
            },
        )
        .unwrap();
        rw.replace_all_uses(old_result, result).unwrap();
        rw.erase_statement(old).unwrap();
    }
    let printed = roundtrip::render_statement(&stage, stmt);
    let guard = printed.find("guard").unwrap();
    let copy = printed.find("copy %x").unwrap();
    assert!(copy < guard, "{printed}");
    let ast = parse_ast::<Kernel>(&printed).unwrap();
    let mut fresh = BuilderStageInfo::<Kernel>::default();
    Kernel::emit_parsed(&ast, &mut EmitContext::new(&mut fresh))
        .unwrap_or_else(|err| panic!("{err:?}\n{printed}"));
}

#[derive(Debug, Clone, PartialEq, Dialect, HasParser, PrettyPrint)]
#[kirin(type = ArithType)]
enum Shifts {
    #[wraps]
    #[chumsky(format = "small")]
    Small(Shift<u32>),
    #[wraps]
    Plain(Shift<u64>),
}

#[test]
fn generic_handwritten_statement_composes_under_a_host() {
    for text in ["%r = small.shift %x by 3", "%r = shift %x by 3"] {
        let (stage, stmt) = roundtrip::emit_statement::<Shifts>(text, &[("x", ArithType::F64)]);
        assert_eq!(roundtrip::render_statement(&stage, stmt), text);
    }
    assert!(kirin::parsers::parse_ast::<Shifts>("%r, %s = shift %x by 3").is_err());
    let (stage, stmt) =
        roundtrip::emit_statement::<Shift<u32>>("%r = shift %x by 3", &[("x", ArithType::F64)]);
    assert_eq!(stmt.definition(&stage).amount, 3);
}
