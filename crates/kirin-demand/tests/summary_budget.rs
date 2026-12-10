//! Check that the built-in demand summary budget merges overflow requests.

use std::fmt::Write as _;

use kirin::prelude::*;
use kirin_demand::{Demand, DemandAnalysis, OutputDemandAnalysis};
use kirin_interpreter::LinkTarget;
use kirin_test_languages::GraphFunctionLanguage;

#[test]
fn requests_beyond_the_budget_join_one_shared_summary() {
    // Use distinct requests that each demand three outputs. A summary with
    // more than three live parameters must have joined separate requests.
    const OUTPUTS: u32 = 9;
    const REQUESTS: usize = 66;
    let args: Vec<_> = (0..OUTPUTS).map(|slot| format!("%a{slot}")).collect();
    let params = args
        .iter()
        .map(|arg| format!("{arg}: i64"))
        .collect::<Vec<_>>()
        .join(", ");
    let args = args.join(", ");
    let types = ["i64"; OUTPUTS as usize].join(", ");
    let mut text = format!(
        "stage @test fn @pass({types}) -> i64;
         stage @test fn @main({types}) -> i64;
         specialize @test fn @pass({types}) -> i64 cfg {{
           ^entry({params}) {{ ret {args}; }}
         }}
         specialize @test fn @main({types}) -> i64 cfg {{
           ^entry({params}) {{\n"
    );
    let mut returned = Vec::new();
    for mask in (1..1_u32 << OUTPUTS)
        .filter(|mask| mask.count_ones() == 3)
        .take(REQUESTS)
    {
        let results: Vec<_> = (0..OUTPUTS)
            .map(|slot| format!("%r{mask}_{slot}"))
            .collect();
        writeln!(
            text,
            "{} = call.named @pass({args}) -> {types};",
            results.join(", "),
        )
        .unwrap();
        returned.extend(
            results
                .into_iter()
                .enumerate()
                .filter_map(|(slot, result)| ((mask & (1 << slot)) != 0).then_some(result)),
        );
    }
    writeln!(text, "ret {}; }} }}", returned.join(", ")).unwrap();

    let mut program = Program::<StageInfo<GraphFunctionLanguage>>::new();
    ParseProgramText::parse(&mut program, &text).unwrap();
    let stage = program.stage_by_name("test").unwrap();
    let function = program.lookup_function_by_name("pass").unwrap();
    let target = LinkTarget {
        stage,
        specialization: program
            .unique_live_specialization::<GraphFunctionLanguage>(function, stage)
            .unwrap(),
    };
    let analyzed = DemandAnalysis::<_>::new(&program)
        .analyze_by_name("test", "main", [Demand::Live; REQUESTS * 3])
        .unwrap();
    let live_counts: Vec<_> = analyzed
        .contexts_of(target)
        .map(|key| {
            analyzed
                .response(key)
                .unwrap()
                .iter()
                .filter(|&&fact| fact == Demand::Live)
                .count()
        })
        .collect();

    assert_eq!(live_counts.len(), 65);
    assert_eq!(live_counts.iter().filter(|&&count| count == 3).count(), 64);
    assert_eq!(live_counts.iter().filter(|&&count| count > 3).count(), 1);

    let analyzed = DemandAnalysis::<_>::new_with_analysis(
        &program,
        OutputDemandAnalysis::with_budget(REQUESTS),
    )
    .analyze_by_name("test", "main", [Demand::Live; REQUESTS * 3])
    .unwrap();
    assert_eq!(analyzed.contexts_of(target).count(), REQUESTS);
    assert!(
        analyzed
            .contexts_of(target)
            .all(|key| key.outputs().is_some())
    );
}
