use kirin::ir::{IsPure, IsSpeculatable, TestSSAValue};
use kirin_array::{Array, ArrayRefOps, DenseArray, interpreter::ArrayStorage};
use kirin_test_types::{ArrayTestType, ArrayTestValue as Value, SimpleType};

#[test]
fn value_ops_are_pure_and_only_rank_is_speculatable() {
    let rank = Array::<ArrayTestType>::Rank {
        source: TestSSAValue(0).into(),
        result: TestSSAValue(1).into(),
    };
    let len = Array::<ArrayTestType>::Len {
        source: TestSSAValue(0).into(),
        result: TestSSAValue(1).into(),
    };
    assert!(rank.is_pure() && rank.is_speculatable());
    assert!(len.is_pure() && !len.is_speculatable());

    let replace = ArrayRefOps::<ArrayTestType>::Replace {
        reference: TestSSAValue(0).into(),
        contents: TestSSAValue(1).into(),
    };
    let snapshot = ArrayRefOps::<ArrayTestType>::Snapshot {
        reference: TestSSAValue(0).into(),
        result: TestSSAValue(1).into(),
        ty: ArrayTestType::Scalar(SimpleType::I64),
    };
    assert!(!replace.is_pure());
    assert!(!snapshot.is_pure());
}

#[test]
fn typed_storage_equality_compares_element_types() {
    let typed = |element| {
        ArrayStorage::<Value, SimpleType>::typed(
            element,
            DenseArray::new([2], vec![1i64, 2]).unwrap(),
        )
    };
    assert_eq!(typed(SimpleType::I64), typed(SimpleType::I64));
    assert_ne!(typed(SimpleType::I64), typed(SimpleType::Any));
}
