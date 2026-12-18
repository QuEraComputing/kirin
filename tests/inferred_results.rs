use kirin::ir::{GetInfo, HasResults, Placeholder, SSAKind};
use kirin::parsers::{BoxedParser, DirectlyParsable, TokenInput, parse_ast};
use kirin::prelude::*;
use kirin_arith::ArithType;
use kirin_function::{Call, CallNamed};
use kirin_test_utils::roundtrip;

/// An arithmetic type, or `None` until inference fills it in. The placeholder
/// is distinct from every real type, so a printed one cannot pass for a
/// declaration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Ty(Option<ArithType>);

impl std::fmt::Display for Ty {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            Some(ty) => ty.fmt(f),
            None => f.write_str("unknown"),
        }
    }
}

impl DirectlyParsable for Ty {}
impl Placeholder for Ty {
    fn placeholder() -> Self {
        Ty(None)
    }
}

impl<'t> HasParser<'t> for Ty {
    type Output = Self;
    const INFER_RESULT_TYPES: bool = true;
    fn parser<I: TokenInput<'t>>() -> BoxedParser<'t, I, Self> {
        use kirin::parsers::chumsky::Parser;
        ArithType::parser().map(|ty| Self(Some(ty))).boxed()
    }
}

#[derive(Debug, Clone, PartialEq, Dialect, HasParser, PrettyPrint)]
#[kirin(type = Ty)]
enum Compact {
    #[chumsky(format = "$graph ({body:ports}) {{ {body:statements} return {body:yields} }}")]
    Graph { body: DiGraph },
    #[chumsky(format = "$many[ -> {results:type}]")]
    Many { results: Vec<ResultValue> },
    #[chumsky(format = "$tail -> {tail:type}")]
    Tail {
        first: ResultValue,
        tail: Vec<ResultValue>,
    },
    #[wraps]
    Call(Call<Ty>),
}

#[test]
fn names_determine_arity_when_the_clause_is_absent() {
    for (source, count) in [("many", 0), ("%a = many", 1), ("%a, %b = many", 2)] {
        let CompactAST::Many { results } = parse_ast::<Compact>(source).unwrap().into_root() else {
            panic!("expected many");
        };
        assert_eq!(results.len(), count);
        for (i, result) in results.iter().enumerate() {
            assert_eq!(result.result_index, i);
            assert_eq!(result.name.value, ["a", "b"][i]);
            assert_eq!(result.ty, Some(Ty::placeholder()));
        }
    }
}

#[test]
fn wrapped_calls_use_the_ir_type_policy() {
    let source = "%a, %b = call.named @pair(%x)";
    assert!(parse_ast::<Call<ArithType>>(source).is_err());
    // Without the opt-in, the error names it.
    let errors = parse_ast::<CallNamed<ArithType>>("%a, %b = named @pair(%x)").unwrap_err();
    assert!(
        errors
            .iter()
            .any(|e| e.message.contains("INFER_RESULT_TYPES")),
        "{errors:?}"
    );
    let operands = [("x", Ty(Some(ArithType::F64)))];
    let (stage, call) = roundtrip::emit_statement::<Compact>(source, &operands);
    let results = call.definition(&stage).results().collect::<Vec<_>>();
    assert_eq!(results.len(), 2);
    for (i, result) in results.into_iter().enumerate() {
        let info = SSAValue::from(*result).expect_info(&stage);
        assert_eq!(info.kind(), &SSAKind::Result(call, i));
        assert_eq!(info.ty(), &Ty::placeholder());
    }

    let typed = "%a, %b = call.named @pair(%x) -> i32, f64";
    let (stage, call) = roundtrip::emit_statement::<Compact>(typed, &operands);
    assert_eq!(roundtrip::render_statement(&stage, call), typed);
}

#[test]
fn explicit_or_required_clauses_still_check_arity() {
    for text in [
        "%a = many ->",
        "%a, %b = many -> i64",
        "%a = many -> i64, f64",
        "%a, %b = tail",
        "%a, %b = tail -> i64, f64",
        "%a, %b = call.named @pair(%x) -> f64",
    ] {
        assert!(parse_ast::<Compact>(text).is_err(), "{text}");
    }
    parse_ast::<Compact>("%a, %b = tail -> f64").unwrap();
}

#[test]
fn deferred_body_retains_call_span_and_yielded_results() {
    let source = "graph (%x: f64) { %a, %b = call.named @pair(%x) return %b, %a }";
    let parsed = parse_ast::<Compact>(source).unwrap();
    let CompactAST::Graph { body } = parsed.root() else {
        panic!("expected graph")
    };
    let span = parsed.region(&body.body).statements[0].statement.span;
    assert_eq!(
        &source[span.start..span.end],
        "%a, %b = call.named @pair(%x)"
    );
    let (stage, root) = roundtrip::emit_statement::<Compact>(source, &[]);
    let Compact::Graph { body } = root.definition(&stage) else {
        panic!("expected graph")
    };
    let graph = body.expect_info(&stage);
    let call = graph.first_member().unwrap();
    let results = call
        .definition(&stage)
        .results()
        .copied()
        .map(SSAValue::from)
        .collect::<Vec<_>>();
    assert_eq!(graph.yields(), &[results[1], results[0]]);
    assert!(parse_ast::<Compact>("graph () { %a, %b = many -> i64 return %a }").is_err());
}

#[test]
fn emit_regionless_call_from_custom_token_input() {
    use kirin::parsers::chumsky::{
        input::{Input, Stream},
        prelude::{Parser, SimpleSpan},
    };
    use kirin::parsers::{Bodies, EmitContext, HasParserEmitIR};

    let source = "%a, %b = call.named @pair()";
    let tokens = kirin_lexer::lex_source(source);
    let end = SimpleSpan::from(source.len()..source.len());
    let input = Stream::from_iter(tokens).map(end, |(token, span)| (token, SimpleSpan::from(span)));
    let output = Compact::parser().parse(input).into_result().unwrap();
    let mut stage = StageInfo::<Compact>::default();
    let (call, result) = stage
        .with_builder(|builder| {
            let mut ctx = EmitContext::new(builder);
            let call = Compact::emit_statement(&output, &mut ctx, &mut Bodies::default()).unwrap();
            (call, ctx.lookup_ssa("b").unwrap())
        })
        .unwrap();
    let info = result.expect_info(&stage);
    assert_eq!(info.kind(), &SSAKind::Result(call, 1));
    assert_eq!(info.ty(), &Ty::placeholder());
}
