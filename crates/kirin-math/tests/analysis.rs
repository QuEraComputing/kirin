use kirin::prelude::*;
use kirin_demand::{Demand, DemandAnalysis};
use kirin_interpreter::{Body, Callee, ProgramPoint};
use kirin_liveness::DenseLiveness;
use kirin_test_languages::MathLanguage;

#[test]
fn demand_skips_dead_operands_but_liveness_includes_them() {
    type Stage = StageInfo<MathLanguage>;
    let mut program = Program::<Stage>::new();
    program
        .parse(
            r#"
stage @test fn @main(f64, f64, f64, f64) -> f64;
specialize @test fn @main(f64, f64, f64, f64) -> f64 cfg {
    ^entry(%a: f64, %b: f64, %c: f64, %d: f64) {
        %dead = pow %a, %b -> f64;
        %used = atan2 %c, %d -> f64;
        ret %used;
    }
}
"#,
        )
        .unwrap();
    let id = program.stage_by_name("test").unwrap();
    let stage = program.stage(id).unwrap();
    let callee = Callee::Function(program.lookup_function_by_name("main").unwrap());
    let live = DenseLiveness::<Stage>::new(&program)
        .analyze(id, callee)
        .unwrap();
    let root = live.root();
    let Body::CFG(cfg) = root.body(&program).unwrap() else {
        panic!("expected CFG")
    };
    let block = cfg.blocks(stage).next().unwrap();
    let entry = live.fact(root, ProgramPoint::BlockEntry(block)).unwrap();
    let demand = DemandAnalysis::<Stage>::new(&program)
        .analyze(id, callee, [Demand::Live])
        .unwrap();
    for (i, arg) in block.expect_info(stage).arguments().iter().enumerate() {
        let value = SSAValue::from(*arg);
        assert!(entry.contains(value));
        assert_eq!(
            demand.fact(demand.root(), value) == Some(&Demand::Live),
            i >= 2
        );
    }
    for stmt in block.statements(stage) {
        for result in stmt.expect_info(stage).definition().results() {
            assert!(!entry.contains(SSAValue::from(*result)));
        }
    }
}
