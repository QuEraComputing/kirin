//! `StructBuffer` packing and reconstruction over the point-array test types.

use kirin_array::{ArrayError, interpreter::ArrayTypedValue};
use kirin_struct::{RecordRepr, StructField, StructType, StructValue, array::StructBuffer};
use kirin_test_types::{PointArrayElement as Element, PointArrayValue as Value, SimpleType};

type Buffer = StructBuffer<Value, Element>;

fn schema(name: &str, fields: &[(&str, Element)]) -> StructType<Element> {
    let fields = fields
        .iter()
        .map(|(name, ty)| StructField::new(*name, ty.clone()))
        .collect();
    StructType::new(name, fields).unwrap()
}

fn point() -> StructType<Element> {
    let i64 = Element::Scalar(SimpleType::I64);
    schema("Point", &[("x", i64.clone()), ("y", i64)])
}

fn record(ty: &StructType<Element>, fields: Vec<Value>) -> Value {
    Value::Record(StructValue::new(ty.clone(), fields, Value::matches_field_type).unwrap())
}

fn read(buffer: &Buffer, index: usize) -> Option<Value> {
    kirin_array::interpreter::ArrayBuffer::get_flat(buffer, index)
}

fn column_element(column: &Value) -> Option<Element> {
    let Value::Array(column) = column else {
        panic!("expected a column array, got {column:?}");
    };
    column.element_type()
}

#[test]
fn packs_factory_fields_into_typed_columns() {
    let ty = point();
    let rows = vec![
        record(&ty, vec![Value::Integer(1), Value::Integer(2)]),
        record(&ty, vec![Value::Integer(3), Value::Integer(4)]),
    ];
    let buffer = Buffer::pack(&ty, [2].into(), rows.clone()).unwrap();
    for (field, column) in ty.fields().iter().zip(buffer.columns()) {
        assert_eq!(column_element(column).as_ref(), Some(field.ty()));
    }
    assert_eq!(read(&buffer, 0), Some(rows[0].clone()));
    assert_eq!(read(&buffer, 1), Some(rows[1].clone()));
    assert_eq!(read(&buffer, 2), None);
}

#[test]
fn fields_without_a_factory_use_value_storage() {
    let ty = schema(
        "Flagged",
        &[
            ("flag", Element::Scalar(SimpleType::Bool)),
            ("n", Element::Scalar(SimpleType::I64)),
        ],
    );
    assert!(Value::array_factory(&Element::Scalar(SimpleType::Bool)).is_none());
    let rows = vec![
        record(&ty, vec![Value::Bool(true), Value::Integer(1)]),
        record(&ty, vec![Value::Bool(false), Value::Integer(2)]),
    ];
    let buffer = Buffer::pack(&ty, [2].into(), rows.clone()).unwrap();
    assert_eq!(column_element(&buffer.columns()[0]), None);
    assert_eq!(
        column_element(&buffer.columns()[1]),
        Some(Element::Scalar(SimpleType::I64))
    );
    assert_eq!(read(&buffer, 1), Some(rows[1].clone()));
}

#[test]
fn packs_nested_records_into_nested_columns() {
    let point = point();
    let ty = schema(
        "Segment",
        &[
            ("start", Element::Record(point.clone())),
            ("weight", Element::Scalar(SimpleType::I64)),
        ],
    );
    let rows: Vec<_> = (0..3)
        .map(|n| {
            let start = record(&point, vec![Value::Integer(n), Value::Integer(-n)]);
            record(&ty, vec![start, Value::Integer(10 * n)])
        })
        .collect();
    let buffer = Buffer::pack(&ty, [3, 1].into(), rows.clone()).unwrap();
    assert_eq!(
        column_element(&buffer.columns()[0]),
        Some(Element::Record(point))
    );
    for (index, row) in rows.iter().enumerate() {
        assert_eq!(read(&buffer, index).as_ref(), Some(row));
    }
}

#[test]
fn rejects_rows_of_another_schema() {
    let ty = point();
    let other = schema("Other", &[("x", Element::Scalar(SimpleType::I64))]);
    let rows = vec![
        record(&ty, vec![Value::Integer(1), Value::Integer(2)]),
        record(&other, vec![Value::Integer(3)]),
    ];
    assert_eq!(
        Buffer::pack(&ty, [2].into(), rows).unwrap_err(),
        ArrayError::ElementType {
            index: 1,
            expected: ty.to_string(),
        }
    );
    let rows = vec![Value::Integer(1)];
    assert!(matches!(
        Buffer::pack(&ty, [1].into(), rows),
        Err(ArrayError::ElementType { index: 0, .. })
    ));
}

#[test]
fn packs_zero_length_shapes() {
    let ty = point();
    let buffer = Buffer::pack(&ty, [0, 3].into(), Vec::new()).unwrap();
    for column in buffer.columns() {
        let Value::Array(column) = column else {
            panic!("expected a column array");
        };
        assert_eq!(column.shape(), [0, 3]);
    }
    assert_eq!(read(&buffer, 0), None);
}

#[test]
fn factory_rejects_element_types_without_a_schema() {
    let factory = Buffer::factory();
    let element = Element::Scalar(SimpleType::I64);
    assert_eq!(
        factory(&element, [0].into(), Vec::new()).unwrap_err(),
        ArrayError::UnsupportedElementType {
            element: element.to_string(),
        }
    );
}

#[test]
fn rejects_a_record_count_that_does_not_match_the_shape() {
    // Without fields there is no column to catch the mismatch.
    let empty = schema("Empty", &[]);
    let err = Buffer::pack(&empty, [5].into(), vec![]).unwrap_err();
    assert_eq!(
        err,
        ArrayError::ElementCount {
            expected: 5,
            actual: 0
        }
    );
    let rows = vec![record(&empty, vec![]), record(&empty, vec![])];
    let buffer = Buffer::pack(&empty, [2].into(), rows).unwrap();
    assert!(read(&buffer, 1).is_some());
    assert!(read(&buffer, 2).is_none());
}
