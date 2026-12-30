//! Reusing responses solved by earlier analyses.

use std::collections::HashMap;

use kirin::prelude::*;
use kirin_demand::{Demand, DemandAnalysis};
use kirin_interpreter::Callee;
use kirin_test_languages::GraphFunctionLanguage;

type Stage = StageInfo<GraphFunctionLanguage>;

const PROGRAM: &str = r#"
stage @test fn @main(i64, i64) -> i64;
stage @test fn @pick(i64, i64) -> i64, i64;
specialize @test fn @main(i64, i64) -> i64 cfg {
    ^entry(%x: i64, %y: i64) {
        %r0, %r1 = call.named @pick(%x, %y) -> i64, i64;
        ret %r0;
    }
}
specialize @test fn @pick(i64, i64) -> i64, i64 cfg {
    ^entry(%a: i64, %b: i64) { ret %a, %b; }
}
"#;

/// `@main` requests only `@pick`'s first output. With that context's
/// response stored, `@main`'s analysis takes it instead of solving `@pick`.
/// The stored response is altered to demand both parameters, so the
/// demanded `%y` shows it was used rather than recomputed.
#[test]
fn a_stored_response_is_used_instead_of_solving_the_callee() {
    let mut program: Program<Stage> = Program::new();
    ParseProgramText::parse(&mut program, PROGRAM).expect("the program parses");
    let stage = program.stage_by_name("test").expect("stage @test exists");
    let function = |name| Callee::Function(program.lookup_function_by_name(name).unwrap());

    let pick = DemandAnalysis::<Stage>::new(&program)
        .analyze(stage, function("pick"), [Demand::Live, Demand::Dead])
        .expect("@pick is analyzed");
    let key = pick.root().clone();
    assert_eq!(
        pick.response(&key).unwrap().as_slice(),
        &[Demand::Live, Demand::Dead]
    );
    let summaries = HashMap::from([(key, [Demand::Live, Demand::Live].into_iter().collect())]);

    let main = DemandAnalysis::<Stage>::new(&program)
        .with_summaries(&summaries)
        .analyze(stage, function("main"), [Demand::Live])
        .expect("@main is analyzed");
    assert_eq!(main.contexts().count(), 1, "@pick is not solved");
    assert_eq!(
        main.response(main.root()).unwrap().as_slice(),
        &[Demand::Live, Demand::Live]
    );
}

/// A call whose request has no stored response solves the callee as usual.
#[test]
fn a_call_without_a_stored_response_solves_the_callee() {
    let mut program: Program<Stage> = Program::new();
    ParseProgramText::parse(&mut program, PROGRAM).expect("the program parses");
    let stage = program.stage_by_name("test").expect("stage @test exists");
    let function = |name| Callee::Function(program.lookup_function_by_name(name).unwrap());

    // A response for both outputs does not answer `@main`'s request for the
    // first output only.
    let pick = DemandAnalysis::<Stage>::new(&program)
        .analyze(stage, function("pick"), [Demand::Live, Demand::Live])
        .expect("@pick is analyzed");
    let summaries = HashMap::from([(pick.root().clone(), pick.response(pick.root()).unwrap())]);

    let main = DemandAnalysis::<Stage>::new(&program)
        .with_summaries(&summaries)
        .analyze(stage, function("main"), [Demand::Live])
        .expect("@main is analyzed");
    assert_eq!(main.contexts().count(), 2, "@pick is solved");
    assert_eq!(
        main.response(main.root()).unwrap().as_slice(),
        &[Demand::Live, Demand::Dead]
    );
}
