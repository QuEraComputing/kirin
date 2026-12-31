use std::{
    convert::Infallible,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use kirin::prelude::*;
use kirin_array::{
    Array, ArrayError, ArrayRef, ArrayRefType, ArrayType, DenseArray,
    interpreter::{ArrayBuffer, ArrayRefValue, ArrayStorage, ArrayTypedValue, ArrayValue},
};
use kirin_constant::Constant;
use kirin_interpreter::{ConcreteInterpreter, InterpreterError};
use kirin_test_languages::{ArrayLanguage, ArrayValueLanguage};
use kirin_test_types::{ArrayPureValue, ArrayTestType, ArrayTestValue as Value, SimpleType};

type ArrayProgram = Program<StageInfo<ArrayLanguage>>;

#[derive(Debug, thiserror::Error)]
enum TestError {
    #[error(transparent)]
    Core(#[from] InterpreterError),
    #[error(transparent)]
    Array(#[from] ArrayError),
    #[error(transparent)]
    Infallible(#[from] Infallible),
}

fn parse(source: &str) -> ArrayProgram {
    let mut program = ArrayProgram::new();
    ParseProgramText::parse(&mut program, source).expect("array program parses");
    program
}

fn run(source: &str, function: &str) -> Result<Product<Value>, TestError> {
    run_with_args(source, function, [])
}

fn run_with_args(
    source: &str,
    function: &str,
    args: impl IntoIterator<Item = Value>,
) -> Result<Product<Value>, TestError> {
    let program = parse(source);
    let printed = program.sprint();
    let reparsed = parse(&printed);
    assert_eq!(reparsed.sprint(), printed);
    let mut interpreter = ConcreteInterpreter::new(&reparsed);
    interpreter.call_by_name("test", function, args)
}

fn array(shape: impl Into<std::sync::Arc<[usize]>>, elements: &[i64]) -> Value {
    Value::from_array(
        DenseArray::new(
            shape,
            elements.iter().copied().map(Value::Integer).collect(),
        )
        .unwrap(),
    )
}

#[test]
fn value_domain_without_references_runs_array_value_ops() {
    let source = r#"
stage @test fn @pure(i64, i64, i64) -> i64, i64, array<2xi64>;
specialize @test fn @pure(i64, i64, i64) -> i64, i64, array<2xi64> {
  ^entry(%zero: i64, %one: i64, %two: i64) {
    %pair = array.from_elements [%one, %two] -> array<2xi64>;
    %updated = array.set %pair[%zero], %two -> array<2xi64>;
    %len = array.len %updated -> i64;
    %first = array.extract %updated[%zero] -> i64;
    ret %len, %first, %updated;
  }
}
"#;
    let mut program = Program::<StageInfo<ArrayValueLanguage>>::new();
    ParseProgramText::parse(&mut program, source).expect("array program parses");
    let mut interpreter = ConcreteInterpreter::new(&program);
    let result: Product<ArrayPureValue> = interpreter
        .call_by_name("test", "pure", [0, 1, 2].map(ArrayPureValue::Integer))
        .map_err(|error: TestError| error)
        .unwrap();
    let updated = DenseArray::new([2], vec![ArrayPureValue::Integer(2); 2]).unwrap();
    assert_eq!(
        result,
        [
            ArrayPureValue::Integer(2),
            ArrayPureValue::Integer(2),
            ArrayPureValue::Array(updated),
        ]
        .into_iter()
        .collect::<Product<_>>()
    );
}

const LIST: &str = include_str!("programs/list.kirin");
const MATRIX: &str = include_str!("programs/matrix.kirin");

#[test]
fn dense_constant_records_its_shape_in_ssa() {
    let mut stage = BuilderStageInfo::<ArrayLanguage>::default();
    let value = parse_ast::<DenseArray<i64>>("dense<[2, 1], [7, 8]>").unwrap();
    let constant = Constant::<DenseArray<i64>, ArrayTestType>::new(&mut stage, (*value).clone());
    let ty = ArrayTestType::Array(ArrayType::new(SimpleType::I64, [Some(2), Some(1)]));
    assert_eq!(
        stage.ssa_info(constant.result).and_then(|info| info.ty()),
        Some(&ty)
    );
}

fn constants_program(literal: &str, annotation: &str, result_type: &str) -> String {
    format!(
        r#"
stage @test fn @constants() -> {result_type};
specialize @test fn @constants() -> {result_type} {{
  ^entry() {{
    %scalar = constant 7;
    %dense = constant {literal}{annotation};
    ret %dense;
  }}
}}
"#
    )
}

#[test]
fn dense_constants_roundtrip_and_execute_with_optional_annotations() {
    for (literal, annotation, ty, expected) in [
        (
            "dense<[2, 2], [-1, 2, 3, 4]>",
            "",
            "array<2x2xi64>",
            array([2, 2], &[-1, 2, 3, 4]),
        ),
        (
            "dense<[2, 2], [-1, 2, 3, 4]>",
            " -> array<2x2xi64>",
            "array<2x2xi64>",
            array([2, 2], &[-1, 2, 3, 4]),
        ),
        (
            "dense<[2, 2], [1, 2, 3, 4]>",
            " -> array<?x2xi64>",
            "array<?x2xi64>",
            array([2, 2], &[1, 2, 3, 4]),
        ),
        ("dense<[], [7]>", "", "array<i64>", array([], &[7])),
        (
            "dense<[0, 2], []>",
            "",
            "array<0x2xi64>",
            array([0, 2], &[]),
        ),
    ] {
        let source = constants_program(literal, annotation, ty);
        let printed = parse(&source).sprint();
        assert!(printed.contains("constant 7 -> i64"));
        assert!(printed.contains(&format!("constant {literal} -> {ty}")));
        assert_eq!(run(&source, "constants").unwrap().as_slice(), [expected]);
    }
}

#[test]
fn typed_factories_and_constants_use_unboxed_storage() {
    let source = r#"
stage @test fn @constructed() -> array<2xi64>;
specialize @test fn @constructed() -> array<2xi64> {
  ^entry() {
    %first = constant 7;
    %second = constant 8;
    %value = array.from_elements [%first, %second] -> array<2xi64>;
    ret %value;
  }
}
stage @test fn @literal() -> array<2xi64>;
specialize @test fn @literal() -> array<2xi64> {
  ^entry() {
    %value = constant dense<[2], [7, 8]>;
    ret %value;
  }
}
stage @test fn @generic() -> array<2xany>;
specialize @test fn @generic() -> array<2xany> {
  ^entry() {
    %first = constant 7;
    %second = constant 8;
    %value = array.from_elements [%first, %second] -> array<2xany>;
    ret %value;
  }
}
stage @test fn @empty() -> array<0xi64>;
specialize @test fn @empty() -> array<0xi64> {
  ^entry() {
    %value = array.from_elements [] -> array<0xi64>;
    ret %value;
  }
}
"#;
    let printed = parse(source).sprint();
    let program = parse(&printed);
    assert_eq!(program.sprint(), printed);
    let stage = program
        .stage(program.stage_by_name("test").unwrap())
        .unwrap();
    let payload = stage
        .statement_arena()
        .iter()
        .find_map(|stmt| match stmt.definition() {
            ArrayLanguage::ArrayConstant(constant) => Some(&constant.value),
            _ => None,
        })
        .unwrap();
    assert!(payload.is_unique());

    let mut interpreter = ConcreteInterpreter::<_, Value, TestError>::new(&program);
    for function in ["constructed", "literal"] {
        let result = interpreter.call_by_name("test", function, []).unwrap();
        let [Value::Array(storage)] = result.as_slice() else {
            panic!("expected a single array result from {function}");
        };
        assert_eq!(storage.element_type(), Some(SimpleType::I64));
        assert_eq!(storage.shape(), &[2]);
        if function == "literal" {
            assert!(!payload.is_unique(), "the result shares the IR buffer");
        }
        assert_eq!(
            storage.clone().into_values().unwrap().elements(),
            &[7.into(), 8.into()]
        );
        drop(result);
        if function == "literal" {
            assert!(
                payload.is_unique(),
                "dropping the result releases its share"
            );
        }
    }

    let result = interpreter.call_by_name("test", "generic", []).unwrap();
    let [Value::Array(storage)] = result.as_slice() else {
        panic!("expected a single array result from generic");
    };
    assert_eq!(storage.element_type(), None);
    assert_eq!(result.as_slice(), [array([2], &[7, 8])]);

    let result = interpreter.call_by_name("test", "empty", []).unwrap();
    let [Value::Array(storage)] = result.as_slice() else {
        panic!("expected a single array result from empty");
    };
    assert_eq!(storage.element_type(), Some(SimpleType::I64));
    assert_eq!(storage.shape(), &[0]);
}

#[test]
fn typed_cpu_storage_accepts_borrowed_elements_and_values() {
    #[derive(Debug, Clone)]
    enum BorrowedValue<'a> {
        Scalar(&'a str),
        Array(ArrayStorage<'a, Self, bool>),
    }

    impl<'a> From<ArrayStorage<'a, Self, bool>> for BorrowedValue<'a> {
        fn from(array: ArrayStorage<'a, Self, bool>) -> Self {
            Self::Array(array)
        }
    }

    impl<'a> TryFrom<BorrowedValue<'a>> for &'a str {
        type Error = ();

        fn try_from(value: BorrowedValue<'a>) -> Result<Self, Self::Error> {
            match value {
                BorrowedValue::Scalar(text) => Ok(text),
                BorrowedValue::Array(_) => Err(()),
            }
        }
    }

    impl<'a> From<&'a str> for BorrowedValue<'a> {
        fn from(text: &'a str) -> Self {
            Self::Scalar(text)
        }
    }

    let text = String::from("borrowed");
    let factory = ArrayStorage::typed_factory::<&str>();
    let BorrowedValue::Array(array) =
        factory(&true, Box::new([1]), vec![BorrowedValue::Scalar(&text)]).unwrap()
    else {
        panic!("expected an array");
    };
    assert_eq!(array.element_type(), Some(true));
    assert!(matches!(
        array.into_values().unwrap().elements(),
        [BorrowedValue::Scalar("borrowed")]
    ));
}

#[test]
fn composite_buffer_extract_reconstructs_only_the_requested_row() {
    #[derive(Debug)]
    struct Columns {
        x: ArrayStorage<'static, Value, SimpleType>,
        y: ArrayStorage<'static, Value, SimpleType>,
        reads: Arc<AtomicUsize>,
    }

    impl ArrayBuffer<Value> for Columns {
        fn shape(&self) -> &[usize] {
            self.x.shape()
        }

        fn get_flat(&self, index: usize) -> Option<Value> {
            let x = self.x.get_flat(index)?;
            let y = self.y.get_flat(index)?;
            self.reads.fetch_add(1, Ordering::Relaxed);
            Some(Value::from_array(DenseArray::new([2], vec![x, y]).unwrap()))
        }
    }

    let reads = Arc::new(AtomicUsize::new(0));
    let column =
        |elements| ArrayStorage::typed(SimpleType::I64, DenseArray::new([2], elements).unwrap());
    let columns = Columns {
        x: column(vec![1_i64, 3]),
        y: column(vec![2_i64, 4]),
        reads: reads.clone(),
    };
    let storage = ArrayStorage::from_buffer(SimpleType::Any, columns).unwrap();
    let source = r#"
stage @test fn @read(array<2xany>) -> any;
specialize @test fn @read(array<2xany>) -> any {
  ^entry(%pairs: array<2xany>) {
    %axis = constant 0;
    %last = constant -1;
    %rank = array.rank %pairs -> i64;
    %extent = array.dim %pairs, %axis -> i64;
    %len = array.len %pairs -> i64;
    %row = array.extract %pairs[%last] -> any;
    ret %row;
  }
}
"#;
    let result = run_with_args(source, "read", [Value::from(storage)]).unwrap();
    assert_eq!(result.as_slice(), [array([2], &[3, 4])]);
    assert_eq!(reads.load(Ordering::Relaxed), 1);
}

#[test]
fn dense_constants_reject_invalid_literals_and_incompatible_annotations() {
    for literal in ["dense<[2], [-1]>", "dense<[2], [-1, \"eight\"]>"] {
        let source = constants_program(literal, "", "array<2xi64>");
        assert!(
            ArrayProgram::new().parse(&source).is_err(),
            "parsed {literal}"
        );
    }
    for annotation in ["array<3x2xi64>", "array<4xi64>", "array<2x2xf64>", "i64"] {
        let source = constants_program(
            "dense<[2, 2], [1, 2, 3, 4]>",
            &format!(" -> {annotation}"),
            "array<2x2xi64>",
        );
        let error = ArrayProgram::new().parse(&source).unwrap_err().to_string();
        assert!(
            error.contains(&format!(
                "constant %dense has type array<2x2xi64>, incompatible with annotation {annotation}"
            )),
            "{error}"
        );
    }
}

#[test]
fn dense_payload_roundtrips_elements_that_need_quoting() {
    let stage = StageInfo::<ArrayLanguage>::default();
    let value = DenseArray::new([1], vec!["two words".to_string()]).unwrap();
    let printed = value.sprint(&stage);
    assert_eq!(printed.trim_end(), r#"dense<[1], ["two words"]>"#);
    assert_eq!(
        parse_ast::<DenseArray<String>>(&printed)
            .unwrap()
            .into_root(),
        value
    );
}

#[test]
fn from_elements_prints_only_elements_and_result_type() {
    let printed = parse(MATRIX).sprint();
    for constructor in [
        "array.from_elements [%last, %zero] -> array<2xi64>",
        "array.from_elements [%two] -> array<i64>",
        "array.from_elements [] -> array<0x2xi64>",
    ] {
        assert!(
            printed.contains(constructor),
            "missing {constructor} in:\n{printed}"
        );
    }
}

#[test]
fn from_elements_checks_the_result_type() {
    let source = r#"
stage @test fn @construct() -> RESULT_TYPE;
specialize @test fn @construct() -> RESULT_TYPE {
  ^entry() {
    %one = constant 1 -> i64;
    %result = array.from_elements [%one] -> RESULT_TYPE;
    ret %result;
  }
}
"#;
    for (ty, expected) in [
        (
            "array<2xi64>",
            ArrayError::ElementCount {
                expected: 2,
                actual: 1,
            },
        ),
        ("array<?xi64>", ArrayError::ExpectedStaticShape),
        (
            "array<1xf64>",
            ArrayError::ElementType {
                index: 0,
                expected: "f64".into(),
            },
        ),
        ("i64", ArrayError::ExpectedArrayType),
    ] {
        let result = run(&source.replace("RESULT_TYPE", ty), "construct");
        assert!(matches!(result, Err(TestError::Array(actual)) if actual == expected));
    }

    let non_scalar = source
        .replace("RESULT_TYPE", "array<1xi64>")
        .replace("constant 1 -> i64", "constant dense<[], [1]>");
    assert!(matches!(
        run(&non_scalar, "construct"),
        Err(TestError::Array(ArrayError::ElementType { index: 0, expected })) if expected == "i64"
    ));
}

#[test]
fn constructors_record_the_declared_result_type_in_ssa() {
    let mut stage = BuilderStageInfo::<Array<ArrayTestType>>::default();
    let value = stage
        .ssa()
        .ty(ArrayTestType::Scalar(SimpleType::I64))
        .kind(BuilderSSAKind::Test)
        .new();
    let static_type = ArrayTestType::Array(ArrayType::new(SimpleType::I64, [Some(2)]));
    let source =
        Array::op_from_elements(&mut stage, vec![value, value], static_type.clone()).result;
    assert_eq!(
        stage.ssa_info(source).and_then(|info| info.ty()),
        Some(&static_type)
    );

    let target_type = ArrayTestType::Array(ArrayType::new(SimpleType::I64, [None, Some(2)]));
    let reshaped = Array::op_reshape(&mut stage, source, vec![value], target_type.clone()).result;
    assert_eq!(
        stage.ssa_info(reshaped).and_then(|info| info.ty()),
        Some(&target_type)
    );
}

#[test]
fn compact_array_types_roundtrip_with_nested_element_types() {
    let source = "array<?x4xi64>";
    let ty = parse_ast::<ArrayType<SimpleType>>(source)
        .unwrap()
        .into_root();
    assert_eq!(ty.shape(), &[None, Some(4)]);
    assert_eq!(ty.element(), &SimpleType::I64);
    assert_eq!(ty.to_string(), source);

    let nested = parse_ast::<ArrayType<ArrayType<SimpleType>>>(
        "array < 2 x array< ? /* rows */ x 4 x i64 >>",
    )
    .unwrap()
    .into_root();
    assert_eq!(nested.shape(), &[Some(2)]);
    assert_eq!(nested.element(), &ty);
    assert_eq!(nested.to_string(), "array<2xarray<?x4xi64>>");
    assert_eq!(
        parse_ast::<ArrayType<ArrayType<SimpleType>>>(&nested.to_string())
            .unwrap()
            .into_root(),
        nested
    );

    let ref_type = "array_ref<?x4xi64>";
    let reference = parse_ast::<ArrayRefType<SimpleType>>(ref_type).unwrap();
    assert_eq!(reference.contents(), &ty);
    assert_eq!(reference.to_string(), ref_type);
}

#[test]
fn python_list_aliases_and_immutable_array_snapshots() {
    let values = run(LIST, "list_example").unwrap();
    assert_eq!(
        values.as_slice(),
        [
            array([3], &[1, 2, 3]),
            array([4], &[1, 2, 3, 4]),
            4.into(),
            array([6], &[1, 1, 2, 7, 2, 7]),
            array([12], &[3, 2, 1, 1, 2, 3, 3, 2, 1, 1, 2, 3]),
            array([3], &[1, 2, 3]),
        ],
    );
}

#[test]
fn python_slice_defaults_clipping_and_errors() {
    let values = run(LIST, "slice_bounds").unwrap();
    assert_eq!(
        values.as_slice(),
        [array([2], &[1, 3]), array([0], &[]), array([0], &[])]
    );
    assert!(matches!(
        run(LIST, "bad_index"),
        Err(TestError::Array(ArrayError::Index {
            index: 0,
            extent: 0
        })),
    ));
    assert!(matches!(
        run(LIST, "bad_step"),
        Err(TestError::Array(ArrayError::ZeroStep)),
    ));
}

#[test]
fn rank_two_indexing_and_selection() {
    let values = run(MATRIX, "matrix").unwrap();
    assert_eq!(
        values.as_slice(),
        [
            2.into(),
            3.into(),
            6.into(),
            array([2, 3], &[1, 2, 3, 6, 5, 6]),
            array([2, 2], &[3, 1, 6, 4]),
            array([2, 1], &[2, 5]),
            array([2, 2], &[1, 3, 4, 6]),
        ],
    );
}

#[test]
fn matrix_reshape_fills_dynamic_axes_and_preserves_element_order() {
    let values = run_with_args(MATRIX, "reshape_matrix", [3.into()]).unwrap();
    assert_eq!(
        values.as_slice(),
        [
            array([2, 3], &[1, 2, 3, 4, 5, 6]),
            array([3, 2], &[1, 2, 3, 4, 5, 6]),
            array([2, 3], &[1, 2, 3, 4, 5, 6]),
            3.into(),
            4.into(),
        ]
    );
    assert!(matches!(
        run_with_args(MATRIX, "reshape_matrix", [4.into()]),
        Err(TestError::Array(ArrayError::ElementCount {
            expected: 8,
            actual: 6
        })),
    ));
    assert!(matches!(
        run_with_args(MATRIX, "reshape_matrix", [(-1).into()]),
        Err(TestError::Array(ArrayError::InvalidExtent(-1))),
    ));
    let missing_extent = MATRIX.replace("shape(%rows) ->", "->");
    assert!(matches!(
        run_with_args(&missing_extent, "reshape_matrix", [3.into()]),
        Err(TestError::Array(ArrayError::DynamicExtentCount {
            expected: 1,
            actual: 0
        })),
    ));
}

#[test]
fn rank_zero_and_empty_axes() {
    let values = run(MATRIX, "scalar_and_empty").unwrap();
    assert_eq!(
        values.as_slice(),
        [0.into(), 2.into(), array([0, 2], &[]), array([2, 0], &[])]
    );
}

#[test]
fn matrix_aliases_observe_element_updates_and_row_resizing() {
    let values = run(MATRIX, "matrix_ref").unwrap();
    assert_eq!(
        values.as_slice(),
        [
            array([1, 2], &[1, 2]),
            array([1, 2], &[1, 3]),
            array([2, 2], &[1, 3, 2, 4]),
        ],
    );
}

#[test]
fn failed_replacements_preserve_reference_contents() {
    let initial = array([1, 2], &[1, 2]).into_array().unwrap();
    let ty = ArrayRefType::new(ArrayType::new(SimpleType::I64, [None, Some(2)]));
    let reference = ArrayRef::new(ty, initial.clone(), Value::matches_element_type).unwrap();
    let handle = Value::from_array_ref(reference.clone());
    let wrong_element =
        Value::from_array(DenseArray::new([1, 2], vec![handle.clone(), 1.into()]).unwrap());
    for (next, expected) in [
        (
            array([2], &[3, 4]),
            ArrayError::Rank {
                expected: 2,
                actual: 1,
            },
        ),
        (
            array([2, 1], &[3, 4]),
            ArrayError::StaticExtent {
                axis: 1,
                expected: 2,
                actual: 1,
            },
        ),
        (
            wrong_element,
            ArrayError::ElementType {
                index: 0,
                expected: "i64".into(),
            },
        ),
    ] {
        let result = run_with_args(
            MATRIX,
            "replace_matrix",
            [handle.clone(), handle.clone(), next],
        );
        assert!(matches!(result, Err(TestError::Array(actual)) if actual == expected));
        assert_eq!(reference.snapshot().unwrap(), initial);
    }
}

#[test]
fn python_extended_slice_assignment_and_deletion() {
    let values = run(LIST, "extended_slice").unwrap();
    assert_eq!(
        values.as_slice(),
        [
            array([4], &[1, 8, 3, 7]),
            array([2], &[1, 3]),
            array([3], &[1, 7, 8]),
        ]
    );
    assert!(matches!(
        run(LIST, "bad_slice_assignment"),
        Err(TestError::Array(ArrayError::ElementCount {
            expected: 1,
            actual: 0
        })),
    ));
}

#[test]
fn python_shallow_copy_preserves_identity_of_nested_elements() {
    assert_eq!(run(LIST, "shallow_copy").unwrap().as_slice(), [9.into()]);
}

#[test]
fn set_keeps_typed_storage_when_the_element_converts() {
    let source = r#"
stage @test fn @update() -> array<2xi64>;
specialize @test fn @update() -> array<2xi64> {
  ^entry() {
    %value = constant dense<[2], [7, 8]>;
    %last = constant -1;
    %nine = constant 9;
    %updated = array.set %value[%last], %nine -> array<2xi64>;
    ret %updated;
  }
}
"#;
    let result = run(source, "update").unwrap();
    let [Value::Array(storage)] = result.as_slice() else {
        panic!("expected a single array result");
    };
    assert_eq!(storage.element_type(), Some(SimpleType::I64));
    assert_eq!(result.as_slice(), [array([2], &[7, 9])]);

    let typed = ArrayStorage::typed(
        SimpleType::I64,
        DenseArray::new([2], vec![7_i64, 8]).unwrap(),
    );
    assert_eq!(typed, typed.clone());
    let nested = typed.clone().set_flat(0, array([], &[1])).unwrap();
    assert_eq!(
        nested.element_type(),
        None,
        "a non-scalar falls back to values"
    );
    assert_eq!(nested.get_flat(0), Some(array([], &[1])));
    assert_eq!(
        typed.get_flat(0),
        Some(Value::Integer(7)),
        "the source is unchanged"
    );
}

#[test]
fn snapshots_check_elements_with_the_language_relation() {
    let source = r#"
stage @test fn @widen() -> array<?xany>;
stage @test fn @narrow() -> array<?xi64>;
specialize @test fn @widen() -> array<?xany> {
  ^entry() {
    %one = constant 1 -> i64;
    %seed = array.from_elements [%one] -> array<1xi64>;
    %list = array.new_ref %seed -> array_ref<?xi64>;
    %result = array.snapshot %list -> array<?xany>;
    ret %result;
  }
}
specialize @test fn @narrow() -> array<?xi64> {
  ^entry() {
    %one = constant 1 -> i64;
    %inner = array.from_elements [] -> array<0xi64>;
    %empty = array.new_ref %inner -> array_ref<?xi64>;
    %seed = array.from_elements [%one, %empty] -> array<2xany>;
    %list = array.new_ref %seed -> array_ref<?xany>;
    %result = array.snapshot %list -> array<?xi64>;
    ret %result;
  }
}
"#;
    assert_eq!(run(source, "widen").unwrap().as_slice(), [array([1], &[1])]);
    assert!(matches!(
        run(source, "narrow"),
        Err(TestError::Array(ArrayError::ElementType { index: 1, ref expected })) if expected == "i64"
    ));
}

#[test]
fn array_errors_keep_distinct_interpreter_messages() {
    let messages = [
        ArrayError::ZeroStep,
        ArrayError::Index {
            index: 3,
            extent: 2,
        },
        ArrayError::Rank {
            expected: 1,
            actual: 2,
        },
    ]
    .map(|error| InterpreterError::from(error).to_string());
    assert!(
        messages
            .iter()
            .all(|message| message != "invalid array operation")
    );
    assert_ne!(messages[0], messages[1]);
    assert_ne!(messages[1], messages[2]);
}
