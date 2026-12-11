//! Constant propagation preserves call-site facts with distinct abstract arguments.

use kirin::prelude::*;
use kirin_constprop::{ConstProp, ConstPropValue};
use kirin_function::Lexical;
use kirin_interpreter::{
    Callee, ForwardEval, Interpretable, InterpreterError, LinkTarget, SparseForwardEffect,
    SparseForwardInterp,
};
use kirin_test_languages::SimpleType;

#[derive(Clone, Debug, PartialEq, Eq, Hash, Dialect, HasParser, Interpretable)]
#[wraps]
#[kirin(type = SimpleType)]
enum TestLanguage {
    Lexical(Lexical<SimpleType>),
    Constant(IntConstant),
}

type Fact = ConstPropValue<i64>;

#[derive(Clone, Debug, PartialEq, Eq, Hash, Dialect, HasParser)]
#[kirin(type = SimpleType, pure, constant)]
#[chumsky(format = "constant {value} -> {result:type}")]
struct IntConstant {
    value: i64,
    #[kirin(type = SimpleType::I64)]
    result: ResultValue,
}

impl<I: SparseForwardInterp<Value = Fact>> Interpretable<I, ForwardEval> for IntConstant {
    fn interpret(&self, interp: &mut I) -> Result<I::Effect, I::Error> {
        interp.write(self.result, Fact::Const(self.value))?;
        Ok(SparseForwardEffect::Next)
    }
}

fn assert_distinct_summaries(
    text: &str,
    callee: &str,
    arguments: impl IntoIterator<Item = Fact>,
    expected: [Fact; 2],
) {
    let mut program = Program::<StageInfo<TestLanguage>>::new();
    ParseProgramText::parse(&mut program, text).unwrap();
    let stage = program.stage_by_name("test").unwrap();
    let specialization = |name| {
        let function = program.lookup_function_by_name(name).unwrap();
        program
            .unique_live_specialization::<TestLanguage>(function, stage)
            .unwrap()
    };
    let root = specialization("main");
    let callee = LinkTarget {
        stage,
        specialization: specialization(callee),
    };
    let results = ConstProp::<_, i64, InterpreterError>::new(&program)
        .analyze(stage, Callee::Specialized(root), arguments)
        .unwrap();

    let info = program.stage(stage).unwrap();
    let definition = *root.expect_info(info).definition();
    let cfg = definition.definition(info).cfgs().next().unwrap();
    let entry = cfg.blocks(info).next().unwrap();
    let facts: Vec<_> = entry
        .statements(info)
        .filter(|stmt| {
            matches!(
                stmt.definition(info),
                TestLanguage::Lexical(Lexical::Call(_))
            )
        })
        .map(|stmt| {
            let result = *stmt.results(info).next().unwrap();
            results.fact(results.root(), result.into()).unwrap()
        })
        .collect();

    assert_eq!(facts, expected.each_ref());
    assert_eq!(results.contexts_of(callee).count(), 2);
}

#[test]
fn scalar_constants_retain_their_call_site_results() {
    assert_distinct_summaries(
        r#"
stage @test fn @f(i64) -> i64;
specialize @test fn @f(i64) -> i64 cfg {
  ^entry(%x: i64) { ret %x; }
}
stage @test fn @main() -> i64;
specialize @test fn @main() -> i64 cfg {
  ^entry() {
    %two = constant 2 -> i64;
    %three = constant 3 -> i64;
    %first = call.named @f(%two) -> i64;
    %second = call.named @f(%three) -> i64;
    ret %second;
  }
}
"#,
        "f",
        [],
        [Fact::Const(2), Fact::Const(3)],
    );
}

#[test]
fn unknown_arguments_do_not_merge_distinct_known_arguments() {
    assert_distinct_summaries(
        r#"
stage @test fn @g(i64, i64) -> i64;
specialize @test fn @g(i64, i64) -> i64 cfg {
  ^entry(%x: i64, %y: i64) { ret %x; }
}
stage @test fn @main(i64, i64) -> i64;
specialize @test fn @main(i64, i64) -> i64 cfg {
  ^entry(%u: i64, %v: i64) {
    %two = constant 2 -> i64;
    %three = constant 3 -> i64;
    %first = call.named @g(%two, %u) -> i64;
    %second = call.named @g(%three, %v) -> i64;
    ret %second;
  }
}
"#,
        "g",
        [Fact::Top, Fact::Top],
        [Fact::Const(2), Fact::Const(3)],
    );
}

#[test]
fn call_with_bottom_argument_can_return_a_constant() {
    let mut program = Program::<StageInfo<TestLanguage>>::new();
    ParseProgramText::parse(
        &mut program,
        r#"
stage @test fn @seven(i64) -> i64;
specialize @test fn @seven(i64) -> i64 cfg {
  ^entry(%unused: i64) {
    %seven = constant 7 -> i64;
    ret %seven;
  }
}
stage @test fn @main(i64) -> i64;
specialize @test fn @main(i64) -> i64 cfg {
  ^entry(%arg: i64) {
    %result = call.named @seven(%arg) -> i64;
    ret %result;
  }
}
"#,
    )
    .unwrap();
    let analyzed = ConstProp::<_, i64, InterpreterError>::new(&program)
        .analyze_by_name("test", "main", [Fact::Bottom])
        .unwrap();

    assert_eq!(
        analyzed.response(analyzed.root()).unwrap().as_slice(),
        &[Fact::Const(7)]
    );
}

#[test]
fn partial_structs_retain_their_distinct_field_facts() {
    let packet = |tag| {
        Fact::struct_value(
            "packet".into(),
            vec![
                ("kind".into(), Fact::Const(0)),
                ("tag".into(), Fact::Const(tag)),
                ("flags".into(), Fact::Const(1)),
            ],
        )
    };
    let expected = [packet(2), packet(3)];
    // Seed generic record facts at the root. The identity callee routes them
    // through the same summary machinery as scalar values.
    assert_distinct_summaries(
        r#"
stage @test fn @pass(any) -> any;
specialize @test fn @pass(any) -> any cfg {
  ^entry(%record: any) { ret %record; }
}
stage @test fn @main(any, any) -> any;
specialize @test fn @main(any, any) -> any cfg {
  ^entry(%one: any, %two: any) {
    %first = call.named @pass(%one) -> any;
    %second = call.named @pass(%two) -> any;
    ret %second;
  }
}
"#,
        "pass",
        expected.clone(),
        expected,
    );
}
