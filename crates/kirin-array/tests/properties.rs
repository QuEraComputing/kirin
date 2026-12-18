use kirin::ir::{IsPure, IsSpeculatable, TestSSAValue};
use kirin_array::{Array, ArrayError, ArrayRefOps, DenseArray, interpreter::ArrayStorage};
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
fn storage_equality_is_by_shape_and_values_and_transitive() {
    let typed = |element| {
        ArrayStorage::<Value, SimpleType>::typed(
            element,
            DenseArray::new([2], vec![1i64, 2]).unwrap(),
        )
    };
    let values = ArrayStorage::<Value, SimpleType>::values(
        DenseArray::new([2], vec![Value::Integer(1), Value::Integer(2)]).unwrap(),
    );
    let (i64_typed, any_typed) = (typed(SimpleType::I64), typed(SimpleType::Any));
    assert_eq!(i64_typed, values);
    assert_eq!(values, any_typed);
    assert_eq!(i64_typed, any_typed);

    let reshaped = ArrayStorage::<Value, SimpleType>::typed(
        SimpleType::I64,
        DenseArray::new([1, 2], vec![1i64, 2]).unwrap(),
    );
    assert_ne!(i64_typed, reshaped);
}

#[test]
fn set_flat_rejects_an_out_of_range_index_in_either_form() {
    let typed = ArrayStorage::<Value, SimpleType>::typed(
        SimpleType::I64,
        DenseArray::new([2], vec![1i64, 2]).unwrap(),
    );
    let values = ArrayStorage::<Value, SimpleType>::values(
        DenseArray::new([2], vec![Value::Integer(1), Value::Integer(2)]).unwrap(),
    );
    for storage in [typed, values] {
        assert_eq!(
            storage.set_flat(2, Value::Integer(7)).unwrap_err(),
            ArrayError::Index {
                index: 2,
                extent: 2
            }
        );
    }
}
