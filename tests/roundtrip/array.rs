use kirin::prelude::*;
use kirin_array::Array;
use kirin_function::Return;
use kirin_test_types::RankedType;
use kirin_test_utils::roundtrip;

/// Language whose IR type nests arrays, with Array + Function + Return.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect, HasParser, PrettyPrint)]
#[kirin(builders, type = RankedType, crate = kirin::ir)]
#[chumsky(crate = kirin::parsers)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
enum ArrayLanguage {
    #[chumsky(format = "fn {:name}{sig} {body:callable}")]
    Function {
        #[kirin(callable_body)]
        body: CFG,
        sig: Signature<RankedType>,
    },
    #[wraps]
    Array(Array<RankedType>),
    #[wraps]
    Return(Return<RankedType>),
}

fn operands() -> Vec<(&'static str, RankedType)> {
    let array = RankedType::Array(kirin_array::ArrayType::new(RankedType::I64, [None]));
    vec![
        ("a", array.clone()),
        ("b", RankedType::I64),
        ("c", RankedType::I64),
        ("d", RankedType::I64),
        ("e", array),
    ]
}

/// The statement prints exactly as written, and its printed form roundtrips.
fn assert_prints_as_written(input: &str) {
    let operands = operands();
    let (stage, statement) = roundtrip::emit_statement::<ArrayLanguage>(input, &operands);
    let rendered = roundtrip::render_statement(&stage, statement);
    assert_eq!(rendered.trim(), input);
    roundtrip::assert_statement_roundtrip::<ArrayLanguage>(input, &operands);
}

#[test]
fn reference_operations_roundtrip() {
    assert_prints_as_written("%r = new_ref %a -> array_ref<?xi64>");
    assert_prints_as_written("%r = snapshot %a -> array<?xi64>");
    assert_prints_as_written("replace %a, %e");
}

#[test]
fn construction_and_shape_operations_roundtrip() {
    assert_prints_as_written("%r = from_elements [%b, %c] -> array<2xi64>");
    assert_prints_as_written("%r = from_elements [] -> array<0xi64>");
    assert_prints_as_written("%r = reshape %a -> array<2x2xi64>");
    assert_prints_as_written("%r = reshape %a shape(%b, %c) -> array<?x?xi64>");
    assert_prints_as_written("%r = rank %a -> i64");
    assert_prints_as_written("%r = dim %a, %b -> i64");
    assert_prints_as_written("%r = len %a -> i64");
}

#[test]
fn element_operations_roundtrip() {
    assert_prints_as_written("%r = extract %a[%b, %c] -> i64");
    assert_prints_as_written("%r = extract %a[] -> i64");
    assert_prints_as_written("%r = set %a[%b], %c -> array<?xi64>");
    assert_prints_as_written("%r = set %a[], %c -> array<i64>");
}

#[test]
fn axis_operations_roundtrip() {
    assert_prints_as_written("%r = slice %a, axis 0, step %d -> array<?xi64>");
    assert_prints_as_written("%r = slice %a, axis 1, start %b, step %d -> array<4x?xi64>");
    assert_prints_as_written("%r = slice %a, axis 0, stop %c, step %d -> array<?xi64>");
    assert_prints_as_written("%r = slice %a, axis 0, start %b, stop %c, step %d -> array<?xi64>");
    assert_prints_as_written("%r = window %a, axis 1, %b, %c -> array<4x?xi64>");
    assert_prints_as_written("%r = take %a, axis 0, %b -> array<?xi64>");
}

#[test]
fn rank_one_edit_operations_roundtrip() {
    assert_prints_as_written("%r = splice %a, %b, %c, %e -> array<?xi64>");
    assert_prints_as_written("%r = set_slice %a, step %d, %e -> array<?xi64>");
    assert_prints_as_written("%r = set_slice %a, start %b, stop %c, step %d, %e -> array<?xi64>");
    assert_prints_as_written("%r = delete_slice %a, step %d -> array<?xi64>");
    assert_prints_as_written("%r = delete_slice %a, start %b, step %d -> array<?xi64>");
    assert_prints_as_written("%r = concat %a, %e -> array<?xi64>");
    assert_prints_as_written("%r = repeat %a, %b -> array<?xi64>");
}

#[test]
fn a_slice_bound_takes_one_operand() {
    let operands = operands();
    for input in [
        "%r = slice %a, axis 0, start %b, %c, step %d -> array<?xi64>",
        "%r = slice %a, %b, step %d -> array<?xi64>",
    ] {
        let mut stage: StageInfo<ArrayLanguage> = StageInfo::default();
        stage.with_builder(|b| {
            let block = b.block().new();
            for (index, (name, ty)) in operands.iter().enumerate() {
                b.ssa()
                    .name((*name).to_string())
                    .ty(ty.clone())
                    .kind(BuilderSSAKind::BlockArgument(block, index))
                    .new();
            }
        });
        assert!(
            ParseStatementTextExt::parse_statement(&mut stage, input).is_err(),
            "{input}"
        );
    }
}

#[test]
fn nested_array_types_roundtrip_in_a_program() {
    let input = r#"
stage @test fn @main(array<2xarray<?xi64>>, i64) -> array<?xi64>;

specialize @test fn @main(array<2xarray<?xi64>>, i64) -> array<?xi64> cfg {
  ^entry(%rows: array<2xarray<?xi64>>, %i: i64) {
    %row = extract %rows[%i] -> array<?xi64>;
    %cell = new_ref %row -> array_ref<?xi64>;
    %current = snapshot %cell -> array<?xi64>;
    ret %current;
  }
}
"#;
    roundtrip::assert_program_roundtrip::<ArrayLanguage>(input);
}
