use kirin::prelude::*;
use kirin_array::ArrayError;
use kirin_interpreter::{ConcreteInterpreter, InterpreterError};
use kirin_struct::StructError;
use kirin_test_languages::{
    PointArrayElement as Element, PointArrayLanguage, PointArrayValue as Value,
};

#[derive(Debug, thiserror::Error)]
enum TestError {
    #[error(transparent)]
    Core(#[from] InterpreterError),
    #[error(transparent)]
    Array(#[from] ArrayError),
    #[error(transparent)]
    Struct(#[from] StructError),
}

#[test]
fn packs_and_extracts_points_after_text_roundtrip() {
    let mut program = Program::<StageInfo<PointArrayLanguage>>::new();
    program
        .parse(include_str!("programs/point_array.kirin"))
        .unwrap();
    let printed = program.sprint();
    let mut reparsed = Program::<StageInfo<PointArrayLanguage>>::new();
    reparsed.parse(&printed).unwrap();
    assert_eq!(reparsed.sprint(), printed);

    let mut interp = ConcreteInterpreter::new(&reparsed);
    let packed: Result<Product<Value>, TestError> =
        interp.call_by_name("test", "points", [1, 2, 3, 4].map(Value::Integer));
    let packed = packed.unwrap();
    let [Value::Array(array)] = packed.as_slice() else {
        panic!("expected an array of points");
    };
    assert_eq!(array.shape(), [2]);
    let Some(Element::Record(ty)) = array.element_type() else {
        panic!("expected a specialized Point array");
    };
    assert_eq!(ty.name(), "Point");

    let extracted: Result<Product<Value>, TestError> = interp.call_by_name(
        "test",
        "extract",
        [Value::Array(array.clone()), Value::Integer(1)],
    );
    let extracted = extracted.unwrap();
    let [Value::Record(point)] = extracted.as_slice() else {
        panic!("expected a Point");
    };
    assert_eq!(point.ty(), &ty);
    assert_eq!(point.get("x"), Some(&Value::Integer(3)));
    assert_eq!(point.get("y"), Some(&Value::Integer(4)));

    // Other operations read a packed array through its materialized records.
    let reshaped: Result<Product<Value>, TestError> =
        interp.call_by_name("test", "reshape", [Value::Array(array.clone())]);
    let reshaped = reshaped.unwrap();
    let [Value::Array(rows)] = reshaped.as_slice() else {
        panic!("expected a reshaped array of points");
    };
    assert_eq!(rows.shape(), [1, 2]);
    let rows = rows.as_values().unwrap();
    let rows = rows.elements();
    assert_eq!(rows[1], Value::Record(point.clone()));
    let [Value::Record(first), _] = rows else {
        panic!("expected two Points");
    };
    assert_eq!(first.get("x"), Some(&Value::Integer(1)));
    assert_eq!(first.get("y"), Some(&Value::Integer(2)));
}
