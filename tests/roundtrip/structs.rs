use kirin::prelude::*;
use kirin_demand::{Demand, DemandAnalysis};
use kirin_interpreter::{
    Callee, ConcreteInterpreter, InterpreterError, JoinThenWiden, LinkTarget,
    SparseForwardAnalysis, SparseForwardInterpreter, WideningStrategy,
};
use kirin_struct::{Struct, StructType};
use kirin_test_languages::{
    SimpleType, StructConstValue as Abstract, StructLanguage, StructTestValue as Value,
};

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

/// Two call sites pass different records to one context-insensitive callee,
/// so its record parameter, and so the result of either call, is the
/// field-wise join of both.
const JOINED: &str = r#"
stage @test fn @get_y(struct<Point, [x: i64, y: i64]>) -> i64;
specialize @test fn @get_y(struct<Point, [x: i64, y: i64]>) -> i64 {
  ^entry(%p: struct<Point, [x: i64, y: i64]>) {
    %y = struct.get %p, "y" -> i64;
    ret %y;
  }
}
stage @test fn @main(i64, i64, i64) -> i64;
specialize @test fn @main(i64, i64, i64) -> i64 {
  ^entry(%a: i64, %b: i64, %c: i64) {
    %p = struct.new [%a, %c] -> struct<Point, [x: i64, y: i64]>;
    %q = struct.new [%b, %b] -> struct<Point, [x: i64, y: i64]>;
    %y1 = call.named @get_y(%p) -> i64;
    %y2 = call.named @get_y(%q) -> i64;
    ret %y1;
  }
}
"#;

fn parse(text: &str) -> TestProgram {
    let mut program = TestProgram::new();
    program.parse(text).expect("record program parses");
    program
}

fn run(program: &TestProgram) -> Result<Product<Value>, InterpreterError> {
    ConcreteInterpreter::new(program).call_by_name(
        "test",
        "point",
        [Value::Integer(7), Value::Integer(8)],
    )
}

/// One summary per callable, whatever its arguments. Constprop's own key is
/// context-sensitive (full argument tuples); `joins_records_field_by_field`
/// needs this one so both call sites share a context.
#[derive(Default)]
struct PerCallable;

impl SparseForwardAnalysis<Abstract> for PerCallable {
    type SummaryKey = LinkTarget;

    fn summary_key(&mut self, target: LinkTarget, _: &Product<Abstract>) -> LinkTarget {
        target
    }
}

impl WideningStrategy<Abstract> for PerCallable {
    fn merge(
        &self,
        current: &Product<Abstract>,
        incoming: &Product<Abstract>,
        visits: usize,
    ) -> Result<Product<Abstract>, InterpreterError> {
        JoinThenWiden { widen_after: 2 }.merge(current, incoming, visits)
    }
}

fn analyze(program: &TestProgram, function: &str, args: Vec<Abstract>) -> Vec<Abstract> {
    let engine: SparseForwardInterpreter<'_, _, Abstract, InterpreterError, PerCallable> =
        SparseForwardInterpreter::new(program);
    let analyzed = engine
        .analyze_by_name("test", function, args)
        .expect("analysis converges");
    analyzed
        .response(analyzed.root())
        .expect("a return is reached")
        .as_slice()
        .to_vec()
}

/// The `struct.new` statements of the stage, in order of creation.
fn struct_news(program: &TestProgram) -> Vec<(ResultValue, Vec<SSAValue>)> {
    let stage = program
        .stage(program.stage_by_name("test").unwrap())
        .unwrap();
    stage
        .statement_arena()
        .iter()
        .filter_map(|statement| match statement.definition() {
            StructLanguage::Struct(Struct::New { result, fields, .. }) => {
                Some((*result, fields.clone()))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn creates_and_reads_a_record_after_text_roundtrip() {
    let printed = parse(POINT).sprint();
    let reparsed = parse(&printed);
    assert_eq!(reparsed.sprint(), printed);
    let stage = reparsed
        .stage(reparsed.stage_by_name("test").unwrap())
        .unwrap();
    let (record, _) = struct_news(&reparsed)[0].clone();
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

    let message = |text: String| match run(&parse(&text)) {
        Err(InterpreterError::Message(message)) => message,
        other => panic!("expected a struct error, got {other:?}"),
    };
    assert_eq!(
        message(POINT.replace("[%x, %y]", "[%x]")),
        "expected 2 struct fields, got 1"
    );
    assert_eq!(
        message(POINT.replace("y: i64]>", "y: f64]>")),
        "struct field \"y\" does not match its declared type"
    );
    assert_eq!(
        message(POINT.replace("\"y\"", "\"z\"")),
        "unknown struct field \"z\""
    );
}

#[test]
fn unused_record_leaves_its_fields_undemanded() {
    let program = parse(&POINT.replace("ret %result;", "ret %x;"));
    let stage = program.stage_by_name("test").unwrap();
    let function = program.lookup_function_by_name("point").unwrap();
    let engine: DemandAnalysis<'_, StageInfo<StructLanguage>> = DemandAnalysis::new(&program);
    let analyzed = engine
        .analyze(stage, Callee::Function(function), [Demand::Live])
        .expect("demand converges");
    let (_, fields) = struct_news(&program)[0].clone();
    let demand = |value| analyzed.fact(analyzed.root(), value).copied();
    assert_eq!(demand(fields[0]), Some(Demand::Live));
    assert_ne!(demand(fields[1]), Some(Demand::Live));
}

#[test]
fn propagates_constants_through_record_fields() {
    let program = parse(POINT);
    assert_eq!(
        analyze(&program, "point", vec![Abstract::Top, Abstract::Integer(8)]),
        [Abstract::Integer(8)]
    );
    assert_eq!(
        analyze(&program, "point", vec![Abstract::Integer(7), Abstract::Top]),
        [Abstract::Top]
    );
}

#[test]
fn reads_a_summarized_record_as_its_summary() {
    let program = parse(JOINED);
    for summary in [Abstract::Top, Abstract::Bottom] {
        assert_eq!(analyze(&program, "get_y", vec![summary.clone()]), [summary]);
    }
}

#[test]
fn joins_records_field_by_field() {
    // `PerCallable` is context-insensitive: both call sites share one
    // `@get_y` context, whose parameter joins `[a, c]` with `[b, b]`.
    let program = parse(JOINED);
    let joined_y = |args: [i64; 3]| analyze(&program, "main", args.map(Abstract::Integer).to_vec());
    assert_eq!(joined_y([1, 3, 3]), [Abstract::Integer(3)]);
    assert_eq!(joined_y([1, 2, 3]), [Abstract::Top]);
}
