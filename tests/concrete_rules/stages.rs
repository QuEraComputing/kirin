//! Each rule set borrows the same program, including its shared function registry.
use super::{Counter, Op, TWICE};
use kirin::prelude::*;
use kirin_interpreter::{ConcreteInterpreter, ConcreteRules, ConcreteStep, InterpreterError};
use kirin_test_languages::ArithFunctionLanguage as Arithmetic;

#[derive(Debug, StageMeta, ParseDispatch)]
enum Stages {
    #[stage(name = "cfg")]
    Cfg(StageInfo<Arithmetic>),
    #[stage(name = "test")]
    Graph(StageInfo<Op>),
}

impl ConcreteRules<Arithmetic> for Counter<'_> {
    type Value = i64;
    type Error = InterpreterError;

    fn evaluate(
        &mut self,
        op: &Arithmetic,
        args: Product<i64>,
    ) -> Result<ConcreteStep<i64>, Self::Error> {
        match op {
            Arithmetic::Return(_) => {
                self.0.push(args[0]);
                Ok(ConcreteStep::Return(args))
            }
            _ => Err(InterpreterError::Custom("expected return")),
        }
    }
}

#[test]
fn borrowed_rules_project_the_selected_stage_for_calls_and_resumptions() {
    let mut program = Program::<Stages>::new();
    let other = r#"
stage @cfg fn @main(i64) -> i64;
specialize @cfg fn @main(i64) -> i64 cfg {
  ^entry(%x: i64) { ret %x; }
}
stage @test fn @empty(i64) -> i64;
specialize @test fn @empty(i64) -> i64 digraph ^g(%x: i64) { yield %x; }
"#;
    program.parse(&format!("{other}{TWICE}")).unwrap();
    let mut trace = vec![];
    let mut counter = Counter(&mut trace);
    let mut graph = ConcreteInterpreter::new(&program).with_rules::<Op, _, _>(&mut counter);
    assert_eq!(
        graph.call_by_name("test", "main", [3]).unwrap().as_slice(),
        &[15]
    );
    assert_eq!(
        graph.call_by_name("test", "empty", [9]).unwrap().as_slice(),
        &[9]
    );
    let mut cfg = ConcreteInterpreter::new(&program).with_rules::<Arithmetic, _, _>(&mut counter);
    assert_eq!(
        cfg.call_by_name("cfg", "main", [4]).unwrap().as_slice(),
        &[4]
    );
    // A graph with no operations never dispatches a statement, so checking
    // the dialect only when evaluating a statement would let this through.
    assert_eq!(
        cfg.call_by_name("test", "empty", [5]),
        Err(InterpreterError::MissingStageInfo(
            program.stage_by_name("test").unwrap()
        ))
    );
    assert_eq!(trace, [6, 12, 15, 4]);
}

#[test]
fn prepared_calls_are_scoped_to_one_typed_stage() {
    use kirin_interpreter::{Callee, PreparedRules};
    let mut program = Program::<Stages>::new();
    let other = r#"
stage @cfg fn @main(i64) -> i64;
specialize @cfg fn @main(i64) -> i64 cfg {
  ^entry(%x: i64) { ret %x; }
}
"#;
    program.parse(&format!("{TWICE}{other}")).unwrap();
    let graph = program.stage_by_name("test").unwrap();
    let cfg = program.stage_by_name("cfg").unwrap();
    let entry = Callee::Function(program.lookup_function_by_name("main").unwrap());
    assert!(
        matches!(PreparedRules::<Op>::new(&program,cfg,entry),Err(InterpreterError::MissingStageInfo(stage)) if stage == cfg)
    );
    let main = PreparedRules::<Op>::new(&program, graph, entry).unwrap();
    let other = PreparedRules::<Arithmetic>::new(&program, cfg, entry).unwrap();
    let mut trace = Vec::new();
    let mut rules = Counter(&mut trace);
    let args = Product::from_vec(vec![3]);
    assert_eq!(
        main.call(&mut rules, args.clone()).unwrap().as_slice(),
        &[15]
    );
    assert_eq!(other.call(&mut rules, args).unwrap().as_slice(), &[3]);
    assert_eq!(trace, [6, 12, 15, 3]);
}
