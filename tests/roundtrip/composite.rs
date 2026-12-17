use kirin::parsers::{EmitContext, HasParserEmitIR, parse_ast};
use kirin::prelude::*;
use kirin::pretty::Config;
use kirin_test_languages::{SimpleLanguage, SimpleType};

/// Create a dummy block argument SSA kind for test operand SSAs.
fn test_ssa_kind(block: Block) -> BuilderSSAKind {
    BuilderSSAKind::BlockArgument(block, 0)
}

#[test]
fn test_string_roundtrip() {
    let stage = StageInfo::<SimpleLanguage>::default();
    let doc = Document::new(Config::default(), &stage);

    for value in [
        "",
        "\"quoted\" and a backslash \\",
        r"\n \t \0 \u{1f} \b \f",
        "\n\r\t\0\u{8}\u{c}\u{1f}\u{7f}",
        "café 雪 🦀 e\u{301}\u{200d}\u{10ffff}",
    ] {
        let mut printed = String::new();
        value
            .to_owned()
            .pretty_print(&doc)
            .render_fmt(80, &mut printed)
            .unwrap();
        let parsed = kirin_test_utils::parser::parse_has_parser::<String>(&printed).unwrap();
        assert_eq!(parsed, value, "printed as {printed}");
    }
}

/// Test roundtrip: parse -> emit -> print should produce output matching input.
#[test]
fn test_roundtrip_add() {
    let mut stage: BuilderStageInfo<SimpleLanguage> = BuilderStageInfo::default();

    // Create a dummy block so block argument SSAs have a valid owner
    let _dummy = stage.block().new();

    // Create operand SSAs with types
    let ssa_a = stage
        .ssa()
        .name("a".to_string())
        .ty(SimpleType::I64)
        .kind(test_ssa_kind(_dummy))
        .new();
    let ssa_b = stage
        .ssa()
        .name("b".to_string())
        .ty(SimpleType::I64)
        .kind(test_ssa_kind(_dummy))
        .new();

    // Parse - type annotation in input
    let input = "%res = add %a, %b -> f64";
    let ast = parse_ast::<SimpleLanguage>(input).expect("parse failed");

    // Emit to get the dialect variant
    let mut emit_ctx = EmitContext::new(&mut stage);
    emit_ctx
        .register_ssa("a".to_string(), ssa_a)
        .expect("register should succeed");
    emit_ctx
        .register_ssa("b".to_string(), ssa_b)
        .expect("register should succeed");

    let statement = SimpleLanguage::emit_parsed(&ast, &mut emit_ctx).expect("emit failed");

    // Convert to StageInfo for querying
    let stage = stage.finalize().unwrap();
    let stmt_info = statement.get_info(&stage).expect("stmt should exist");
    let dialect = stmt_info.definition();

    // Verify the result has the correct type by checking the SSA
    if let SimpleLanguage::Add(_, _, res) = dialect {
        let res_ssa: kirin_ir::SSAValue = (*res).into();
        let res_info = res_ssa.get_info(&stage).expect("result SSA should exist");
        assert_eq!(res_info.ty(), &SimpleType::F64, "Result type should be F64");
    }

    // Pretty print using statement-level printer (handles result name prefix)
    let config = Config::default();
    let doc = Document::new(config, &stage);
    let arena_doc = doc.print_statement(&statement);
    let mut output = String::new();
    arena_doc
        .render_fmt(80, &mut output)
        .expect("render failed");

    // Compare (trim whitespace)
    assert_eq!(output.trim(), input);
}

/// Test roundtrip for constant instruction.
#[test]
fn test_roundtrip_constant() {
    let mut stage: BuilderStageInfo<SimpleLanguage> = BuilderStageInfo::default();

    // Parse - type annotation in input
    let input = "%x = constant 42 -> f64";
    let ast = parse_ast::<SimpleLanguage>(input).expect("parse failed");

    // Emit
    let mut emit_ctx = EmitContext::new(&mut stage);
    let statement = SimpleLanguage::emit_parsed(&ast, &mut emit_ctx).expect("emit failed");

    // Convert to StageInfo for querying
    let stage = stage.finalize().unwrap();
    let stmt_info = statement.get_info(&stage).expect("stmt should exist");
    let dialect = stmt_info.definition();

    // Verify the result has the correct type
    if let SimpleLanguage::Constant(_, res) = dialect {
        let res_ssa: kirin_ir::SSAValue = (*res).into();
        let res_info = res_ssa.get_info(&stage).expect("result SSA should exist");
        assert_eq!(res_info.ty(), &SimpleType::F64, "Result type should be F64");
    }

    // Pretty print using statement-level printer (handles result name prefix)
    let config = Config::default();
    let doc = Document::new(config, &stage);
    let arena_doc = doc.print_statement(&statement);
    let mut output = String::new();
    arena_doc
        .render_fmt(80, &mut output)
        .expect("render failed");

    // Compare
    assert_eq!(output.trim(), input);
}

/// Test roundtrip for return instruction.
#[test]
fn test_roundtrip_return() {
    let mut stage: BuilderStageInfo<SimpleLanguage> = BuilderStageInfo::default();

    // Create a dummy block so block argument SSAs have a valid owner
    let _dummy = stage.block().new();

    // Create operand SSA
    let ssa_v = stage
        .ssa()
        .name("v".to_string())
        .ty(SimpleType::I64)
        .kind(test_ssa_kind(_dummy))
        .new();

    // Parse
    let input = "return %v";
    let ast = parse_ast::<SimpleLanguage>(input).expect("parse failed");

    // Emit
    let mut emit_ctx = EmitContext::new(&mut stage);
    emit_ctx
        .register_ssa("v".to_string(), ssa_v)
        .expect("register should succeed");

    let statement = SimpleLanguage::emit_parsed(&ast, &mut emit_ctx).expect("emit failed");

    // Convert to StageInfo for querying and pretty printing
    let stage = stage.finalize().unwrap();

    // Pretty print using statement-level printer
    let config = Config::default();
    let doc = Document::new(config, &stage);
    let arena_doc = doc.print_statement(&statement);
    let mut output = String::new();
    arena_doc
        .render_fmt(80, &mut output)
        .expect("render failed");

    // Compare
    assert_eq!(output.trim(), input);
}

/// Test roundtrip for a full function with CFG containing multiple blocks and statements.
#[test]
fn test_roundtrip_function() {
    let mut stage: BuilderStageInfo<SimpleLanguage> = BuilderStageInfo::default();

    let input = r#"%f = function (f64) -> f64 cfg {
    ^entry(%x: f64) {
        %y = add %x, %x -> f64;
        %z = constant 42 -> f64;
        %w = add %y, %z -> f64;
        return %w;
    }
}"#;

    let ast = parse_ast::<SimpleLanguage>(input).expect("parse failed");

    // Emit to IR
    let mut emit_ctx = EmitContext::new(&mut stage);
    let statement = SimpleLanguage::emit_parsed(&ast, &mut emit_ctx).expect("emit failed");

    // The function format "$function {2} {0}" doesn't include a type
    // annotation, so the emit path leaves the function result SSA untyped.
    // Set missing types before finalize.
    let untyped: Vec<_> = stage
        .ssa_infos()
        .filter(|ssa| ssa.ty().is_none())
        .map(|ssa| ssa.id())
        .collect();
    for ssa in untyped {
        stage
            .ssa_mut(ssa)
            .expect("live value")
            .set_ty(SimpleType::F64);
    }

    // Pretty print using Document method with 4-space indentation to match input
    let config = Config {
        tab_spaces: 4,
        ..Default::default()
    };
    let stage = stage.finalize().unwrap();
    let doc = Document::new(config, &stage);
    let arena_doc = doc.print_statement(&statement);
    let max_width = doc.config().max_width;
    let mut output = String::new();
    arena_doc
        .render_fmt(max_width, &mut output)
        .expect("render failed");

    // Note: output has a trailing newline from pretty printer
    assert_eq!(output.trim_end(), input);
}

/// Test roundtrip for a function with multiple blocks in the CFG.
#[test]
fn test_roundtrip_function_multiple_blocks() {
    let mut stage: BuilderStageInfo<SimpleLanguage> = BuilderStageInfo::default();

    let input = r#"%f = function (f64) -> f64 cfg {
    ^entry(%x: f64) {
        %y = add %x, %x -> f64;
        return %y;
    }
    ^second(%a: f64) {
        %b = constant 100 -> f64;
        return %b;
    }
}"#;

    let ast = parse_ast::<SimpleLanguage>(input).expect("parse failed");

    // Emit to IR
    let mut emit_ctx = EmitContext::new(&mut stage);
    let statement = SimpleLanguage::emit_parsed(&ast, &mut emit_ctx).expect("emit failed");

    // The function format doesn't include a type annotation for the result,
    // so the emit path leaves the function result SSA untyped. Set missing types.
    let untyped: Vec<_> = stage
        .ssa_infos()
        .filter(|ssa| ssa.ty().is_none())
        .map(|ssa| ssa.id())
        .collect();
    for ssa in untyped {
        stage
            .ssa_mut(ssa)
            .expect("live value")
            .set_ty(SimpleType::F64);
    }

    // Pretty print using Document method with 4-space indentation to match input
    let config = Config {
        tab_spaces: 4,
        ..Default::default()
    };
    let stage = stage.finalize().unwrap();
    let doc = Document::new(config, &stage);
    let arena_doc = doc.print_statement(&statement);
    let max_width = doc.config().max_width;
    let mut output = String::new();
    arena_doc
        .render_fmt(max_width, &mut output)
        .expect("render failed");
    // Note: output has a trailing newline from pretty printer
    assert_eq!(output.trim_end(), input);
}
