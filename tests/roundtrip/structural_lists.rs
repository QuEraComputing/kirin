use kirin::ir::{HasArgumentsMut, HasResultsMut, Rewriter, SSAKind, Use};
use kirin::prelude::*;
use kirin_arith::ArithType;
use kirin_test_languages::{Inputs, StructuralLists as Language};
use kirin_test_utils::roundtrip;

#[test]
fn lists_roundtrip_and_keep_their_storage() {
    let operands = &[("x", ArithType::I64), ("y", ArithType::I64)];
    for input in [
        "%a, %b = pair (%x, %y) -> i64, i64",
        "%a, %b = boxed (%x, %y, %x) -> i64, i64",
        "%a = single (%x) -> i64",
        "%a, %b = inline (%x, %y) -> i64, i64",
        "%a, %b, %c = inline (%x, %x, %y) -> i64, i64, i64",
        "%a = custom (%x, %y) -> i64",
        "custom ()",
        "%a, %b = fixed (%x) -> i64, i64",
        "%a, %b, %c, %d = fixed (%x, %y) -> i64, i64, i64, i64",
        "boxed_custom (%x, %y, %x)",
        "fxarg %x, %y",
    ] {
        let (stage, stmt) = roundtrip::emit_statement::<Language>(input, operands);
        let printed = roundtrip::render_statement(&stage, stmt);
        let (reparsed, new_stmt) = roundtrip::emit_statement::<Language>(&printed, operands);
        assert_eq!(roundtrip::render_statement(&reparsed, new_stmt), printed);
        if let Language::Inline { args, outputs } = stmt.definition(&stage) {
            assert_eq!(args.spilled(), args.len() > 2);
            assert_eq!(outputs.spilled(), outputs.len() > 2);
        }
        verify_derived(&stage).unwrap();
    }
}

#[test]
fn rejects_wrong_arity() {
    // A short fixed list reaches the emit-time check, which names the field.
    for (input, field) in [
        ("%a, %b = pair () -> i64, i64", "args"),
        ("%a, %b = pair (%x, %x) -> i64", "outputs"),
        ("%a, %b = boxed () -> i64", "outputs"),
    ] {
        let mut stage = StageInfo::<Language>::default();
        let err = ParseStatementTextExt::parse_statement(&mut stage, input).unwrap_err();
        assert!(
            err.to_string()
                .contains(&format!("{field} expects 2 values")),
            "{input}: {err}"
        );
    }
    // A fixed list stops at its length, so extra entries and a result name
    // count other than the literal lengths are syntax errors.
    for input in [
        "%a, %b = pair (%x, %x) -> i64, i64, i64",
        "%a = pair (%x, %x) -> i64",
        "%a, %b, %c = boxed () -> i64, i64, i64",
        "%a = fixed () -> i64",
        "fxarg %x, %x, %x",
        "fxarg %x",
    ] {
        let mut stage = StageInfo::<Language>::default();
        assert!(
            ParseStatementTextExt::parse_statement(&mut stage, input).is_err(),
            "{input}"
        );
    }
}

#[test]
fn fixed_results_take_their_own_names() {
    let operands = &[("x", ArithType::I64)];
    let (stage, stmt) =
        roundtrip::emit_statement::<Language>("%a, %b, %c = fixed (%x) -> i64, i64, i64", operands);
    let Language::Fixed {
        first,
        second,
        rest,
        ..
    } = stmt.definition(&stage)
    else {
        panic!("expected fixed");
    };
    let results = [first[0], **second, rest[0]];
    let names: Vec<_> = results
        .iter()
        .map(|r| {
            let name = r.expect_info(&stage).name().unwrap();
            stage.symbol_table().resolve(name).unwrap().clone()
        })
        .collect();
    assert_eq!(names, ["a", "b", "c"]);
    assert!(stmt.results(&stage).copied().eq(results));
}

#[test]
fn builders_mutation_and_rewrite_follow_all_edges() {
    let mut stage = BuilderStageInfo::<Language>::default();
    let x = stage.block_argument().index(0);
    let y = stage.block_argument().index(1);
    let pair = Language::op_pair(&mut stage, [x, x]);
    let inline = Language::op_inline(&mut stage, 3, [x, y]);
    let custom = Language::op_custom(&mut stage, 2, Inputs(vec![x, y, x]));
    let block = stage
        .block()
        .argument(ArithType::I64)
        .argument(ArithType::I64)
        .stmt(pair.id)
        .stmt(inline.id)
        .stmt(custom.id)
        .new();
    let mut stage = stage.finalize().unwrap();
    let args = block.expect_info(&stage).arguments();
    let (x, y) = (SSAValue::from(args[0]), SSAValue::from(args[1]));
    let uses = x.expect_info(&stage).uses();
    assert_eq!(uses.len(), 5);
    for index in 0..2 {
        assert!(uses.contains(&Use::StatementOperand {
            stmt: pair.id,
            index
        }));
    }
    for (stmt, expected) in [
        (pair.id, pair.outputs.as_slice()),
        (inline.id, inline.outputs.as_slice()),
        (custom.id, custom.outputs.as_slice()),
    ] {
        assert!(stmt.results(&stage).eq(expected.iter()));
        for (index, result) in expected.iter().enumerate() {
            assert_eq!(
                *result.expect_info(&stage).kind(),
                SSAKind::Result(stmt, index)
            );
        }
    }
    verify_derived(&stage).unwrap();
    let mut op = custom.id.definition(&stage).clone();
    *op.arguments_mut().next().unwrap() = y;
    *op.results_mut().nth(1).unwrap() = pair.outputs[0];
    assert!(op.arguments().copied().eq([y, y, x]));
    assert!(
        op.results()
            .copied()
            .eq([custom.outputs[0], pair.outputs[0]])
    );

    assert_eq!(Rewriter::new(&mut stage).replace_all_uses(x, y).unwrap(), 5);
    assert!(x.expect_info(&stage).uses().is_empty());
    assert_eq!(y.expect_info(&stage).uses().len(), 7);
    assert!(pair.id.arguments(&stage).copied().eq([y, y]));
    assert!(inline.id.arguments(&stage).copied().eq([y, y]));
    assert!(custom.id.arguments(&stage).copied().eq([y, y, y]));
    verify_derived(&stage).unwrap();
}
