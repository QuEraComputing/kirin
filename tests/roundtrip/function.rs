use kirin::prelude::*;
use kirin_arith::ArithType;
use kirin_function::{Bind, Lambda, Return};
use kirin_test_languages::{CallableLanguage, SimpleType};
use kirin_test_utils::roundtrip;

// --- Split signature projection tests ---

// Dialect using split signature projections: {sig:inputs} and {sig:return}
// separately parse and print the Signature's input types and return type.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect, HasParser, PrettyPrint)]
#[kirin(builders, type = SimpleType, crate = kirin::ir)]
#[chumsky(crate = kirin::parsers)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
enum SplitSigLanguage {
    #[chumsky(format = "fn {:name}({sig:inputs}) -> {sig:return} {body:callable}")]
    Function {
        body: CFG,
        sig: Signature<SimpleType>,
    },
    #[wraps]
    Return(Return<SimpleType>),
}

// --- Tests from function_roundtrip.rs (using shared CallableLanguage) ---

#[test]
fn test_bind_roundtrip_with_multiple_captures() {
    roundtrip::assert_statement_roundtrip::<CallableLanguage>(
        "%f = bind @closure captures(%x, %y) -> i32",
        &[("x", ArithType::I32), ("y", ArithType::I32)],
    );
}

#[test]
fn test_call_roundtrip_with_multiple_arguments() {
    roundtrip::assert_statement_roundtrip::<CallableLanguage>(
        "%r = call.named @closure(%x, %y) -> i32",
        &[("x", ArithType::I32), ("y", ArithType::I32)],
    );
}

#[test]
fn test_return_roundtrip_and_terminator_property() {
    let input = "ret %x";
    let (stage, statement) =
        roundtrip::emit_statement::<CallableLanguage>(input, &[("x", ArithType::I32)]);
    assert_eq!(
        roundtrip::render_statement::<CallableLanguage>(&stage, statement).trim(),
        input
    );

    let dialect = statement
        .get_info(&stage)
        .expect("statement should exist")
        .definition();
    assert!(dialect.is_terminator(), "return should be a terminator");
}

// --- Multi-result and void call tests ---

#[test]
fn test_void_call_roundtrip() {
    // Call with no results: no `%r =` prefix, no `-> type` suffix
    roundtrip::assert_statement_roundtrip::<CallableLanguage>(
        "call.named @bar(%x)",
        &[("x", ArithType::I32)],
    );
}

#[test]
fn test_multi_result_call_roundtrip() {
    roundtrip::assert_statement_roundtrip::<CallableLanguage>(
        "%a, %b = call.named @foo(%x) -> i32, f64",
        &[("x", ArithType::I32)],
    );
}

#[test]
fn test_void_return_roundtrip() {
    let input = "ret";
    let (stage, statement) = roundtrip::emit_statement::<CallableLanguage>(input, &[]);
    assert_eq!(
        roundtrip::render_statement::<CallableLanguage>(&stage, statement).trim(),
        input
    );

    let dialect = statement
        .get_info(&stage)
        .expect("statement should exist")
        .definition();
    assert!(dialect.is_terminator(), "return should be a terminator");
}

#[test]
fn test_multi_value_return_roundtrip() {
    roundtrip::assert_statement_roundtrip::<CallableLanguage>(
        "ret %a, %b",
        &[("a", ArithType::I32), ("b", ArithType::F64)],
    );
}

#[test]
fn quoted_names_roundtrip_through_headers_calls_and_ssa() {
    let input = r#"
stage @"logical.v1" fn @"recover.bit"(i32) -> i32;
specialize @"logical.v1" fn @"recover.bit"(i32) -> i32 cfg {
  ^"entry-0"(%"after-noise": i32) {
    ret %"after-noise";
  }
}
specialize @"logical.v1" fn @main(i32) -> i32 cfg {
  ^entry(%x: i32) {
    %"x.y" = call.named @"recover.bit"(%x) -> i32;
    ret %"x.y";
  }
}
"#;
    let mut program: Program<StageInfo<CallableLanguage>> = Program::new();
    program.parse(input).expect("parse quoted names");
    assert!(program.lookup_function_by_name("recover.bit").is_some());
    assert!(program.stage_by_name("logical.v1").is_some());
    let rendered = program.sprint();
    for name in [
        r#"@"recover.bit""#,
        r#"%"after-noise""#,
        r#"^"entry-0""#,
        r#"%"x.y""#,
    ] {
        assert!(rendered.contains(name), "{rendered}");
    }
    roundtrip::assert_program_roundtrip::<CallableLanguage>(input);
}

#[test]
fn test_lowered_function_roundtrip_print_parse_print() {
    let input = r#"
stage @A fn @main(i32) -> i32;
stage @A fn @closure(i32, i32) -> i32;

specialize @A fn @closure(i32, i32) -> i32 cfg {
  ^bb0(%capt0: i32, %arg0: i32) {
    ret %arg0;
  }
}

specialize @A fn @main(i32) -> i32 cfg {
  ^bb0(%x: i32) {
    %f = bind @closure captures(%x) -> i32;
    %r_call = call.named @closure(%x, %x) -> i32;
    ret %r_call;
  }
}
"#;
    roundtrip::assert_program_roundtrip::<CallableLanguage>(input);
}

// --- Tests from lambda_print.rs ---

// Lambda (CFG-containing) works with #[wraps] delegation.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect, HasParser, PrettyPrint)]
#[kirin(builders, type = SimpleType, crate = kirin::ir)]
#[chumsky(crate = kirin::parsers)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
enum LambdaLanguage {
    #[wraps]
    Lambda(Lambda<SimpleType>),
    #[wraps]
    Bind(Bind<SimpleType>),
    #[wraps]
    Return(Return<SimpleType>),
}

#[test]
fn test_lambda_parse_roundtrip() {
    let input = "%f = lambda @closure captures(%x, %y) cfg { } -> i32";
    let operands = &[("x", SimpleType::I32), ("y", SimpleType::I32)];
    roundtrip::assert_statement_roundtrip::<LambdaLanguage>(input, operands);

    let (stage, statement) = roundtrip::emit_statement::<LambdaLanguage>(input, operands);
    let lambda = statement.definition(&stage);
    assert!(matches!(lambda.callable_body(), Some(Body::CFG(_))));
    assert!(lambda.signature().is_none());
}

#[test]
fn test_lambda_parse_roundtrip_single_capture() {
    roundtrip::assert_statement_roundtrip::<LambdaLanguage>(
        "%f = lambda @closure captures(%x) cfg { } -> i32",
        &[("x", SimpleType::I32)],
    );
}

// --- Program auto-creation tests (moved from digraph.rs) ---

#[test]
fn test_specialize_without_stage_auto_creates() {
    let mut program: Program<StageInfo<CallableLanguage>> = Program::new();
    program
        .add_stage()
        .stage(StageInfo::default())
        .name("A")
        .new();

    // No `stage` declaration -- specialize auto-creates the staged function
    let input = "specialize @A fn @foo(i32) -> i32 cfg { ^bb0(%x: i32) { ret %x; } }";
    let functions = program
        .parse(input)
        .expect("should parse without stage declaration");
    assert_eq!(functions.len(), 1, "should create one function");
}

#[test]
fn test_specialize_without_stage_roundtrip() {
    // First parse: with explicit stage declaration
    let mut program: Program<StageInfo<CallableLanguage>> = Program::new();
    program
        .add_stage()
        .stage(StageInfo::default())
        .name("A")
        .new();

    let input = r#"
stage @A fn @foo(i32) -> i32;
specialize @A fn @foo(i32) -> i32 cfg { ^bb0(%x: i32) { ret %x; } }
"#;
    program.parse(input).expect("should parse");

    // Print and reparse for stability
    let printed = program.sprint();
    let mut program2: Program<StageInfo<CallableLanguage>> = Program::new();
    program2
        .add_stage()
        .stage(StageInfo::default())
        .name("A")
        .new();
    program2.parse(printed.trim()).expect("should reparse");
    let printed2 = program2.sprint();

    assert_eq!(
        printed.trim(),
        printed2.trim(),
        "roundtrip should be stable"
    );
}

// --- Split signature projection roundtrip tests ---

#[test]
fn test_split_sig_program_multiple_params() {
    let input = r#"
stage @A fn @main(i32, i64) -> i32;

specialize @A fn @main(i32, i64) -> i32 cfg {
  ^bb0(%x: i32, %y: i64) {
    ret %x;
  }
}
"#;
    roundtrip::assert_program_roundtrip::<SplitSigLanguage>(input);
}

#[test]
fn test_split_sig_program_single_param() {
    let input = r#"
stage @A fn @main(i32) -> i32;

specialize @A fn @main(i32) -> i32 cfg {
  ^bb0(%x: i32) {
    ret %x;
  }
}
"#;
    roundtrip::assert_program_roundtrip::<SplitSigLanguage>(input);
}

#[test]
fn test_split_sig_program_many_params() {
    // Exercises split signature with three input types and a different return type
    let input = r#"
stage @A fn @compute(i32, i64, f32) -> f64;

specialize @A fn @compute(i32, i64, f32) -> f64 cfg {
  ^bb0(%x: i32, %y: i64, %z: f32) {
    ret %x;
  }
}
"#;
    roundtrip::assert_program_roundtrip::<SplitSigLanguage>(input);
}

#[test]
fn test_split_sig_program_multiple_and_no_returns() {
    let input = r#"
stage @A fn @pair(i32, f64) -> i32, f64;
stage @A fn @sink(i32);

specialize @A fn @pair(i32, f64) -> i32, f64 {
  ^bb0(%x: i32, %y: f64) {
    ret %x, %y;
  }
}

specialize @A fn @sink(i32) -> {
  ^bb0(%x: i32) {
    ret;
  }
}
"#;
    roundtrip::assert_program_roundtrip::<SplitSigLanguage>(input);
}

/// A definition that fails to parse keeps its kind and span through the
/// session that emits it, rather than becoming an emission failure.
#[test]
fn a_definition_that_fails_to_parse_reports_its_own_kind() {
    let input = "stage @source fn @f(i64) -> i64;\n\
                 specialize @source fn @f(i64) -> i64 cfg { ^entry(%x: i64) { ret %x %x; } }";
    let mut program: Program<StageInfo<kirin_test_languages::ArithFunctionLanguage>> =
        Program::new();
    let error = program
        .parse(input)
        .expect_err("the body is not valid text");
    assert_eq!(
        error.kind,
        kirin::parsers::FunctionParseErrorKind::DefinitionParseFailed,
        "{error}"
    );
    assert!(error.span.is_some(), "{error}");
}
