use kirin::prelude::*;
use kirin_interpreter::{ConcreteInterpreter, InterpreterError};
use kirin_struct::{Struct, StructError, StructType};
use kirin_test_languages::{SimpleType, StructLanguage, StructTestValue as Value};

#[derive(Debug, thiserror::Error)]
enum TestError {
    #[error(transparent)]
    Core(#[from] InterpreterError),
    #[error(transparent)]
    Struct(#[from] StructError),
}

type TestProgram = Program<StageInfo<StructLanguage>>;

const POINT: &str = r#"
stage @test fn @point(i64, i64) -> i64;
specialize @test fn @point(i64, i64) -> i64 {
  ^entry(%x: i64, %y: i64) {
    %point = struct.new [%x, %y] -> struct<Point, [x: i64, y: i64]>;
    %result = struct.get %point, "y" -> i64;
    ret %result;
  }
}
"#;

fn parse(text: &str) -> TestProgram {
    let mut program = TestProgram::new();
    program.parse(text).expect("record program parses");
    program
}

fn run(program: &TestProgram) -> Result<Product<Value>, TestError> {
    ConcreteInterpreter::new(program).call_by_name(
        "test",
        "point",
        [Value::Integer(7), Value::Integer(8)],
    )
}

#[test]
fn creates_and_reads_a_record_after_text_roundtrip() {
    let printed = parse(POINT).sprint();
    let reparsed = parse(&printed);
    assert_eq!(reparsed.sprint(), printed);
    let stage = reparsed
        .stage(reparsed.stage_by_name("test").unwrap())
        .unwrap();
    let record = stage
        .statement_arena()
        .iter()
        .find_map(|statement| match statement.definition() {
            StructLanguage::Struct(Struct::New { result, .. }) => Some(*result),
            _ => None,
        })
        .unwrap();
    let ty = record.expect_info(stage).ty();
    assert_eq!(ty.to_string(), "struct<Point, [x: i64, y: i64]>");
    assert_eq!(run(&reparsed).unwrap().as_slice(), &[Value::Integer(8)]);
}

#[test]
fn rejects_invalid_records_and_field_access() {
    let duplicate = "struct<Point, [x: i64, x: i64]>";
    let errors = parse_ast::<StructType<SimpleType>>(duplicate).unwrap_err();
    assert!(
        errors
            .iter()
            .any(|error| error.message.contains("duplicate struct field"))
    );

    let wrong_arity = parse(&POINT.replace("[%x, %y]", "[%x]"));
    assert!(matches!(
        run(&wrong_arity),
        Err(TestError::Struct(StructError::Arity {
            expected: 2,
            actual: 1
        }))
    ));

    let wrong_type = parse(&POINT.replace("y: i64]>", "y: f64]>"));
    assert!(matches!(
        run(&wrong_type),
        Err(TestError::Struct(StructError::FieldType { field })) if field == "y"
    ));

    let unknown_field = parse(&POINT.replace("\"y\"", "\"z\""));
    assert!(matches!(
        run(&unknown_field),
        Err(TestError::Struct(StructError::UnknownField(field))) if field == "z"
    ));
}
