//! The dead-code cleanup the driver runs after each sweep, in `DiGraph`
//! bodies.

use kirin::prelude::*;
use kirin_arith::Arith;
use kirin_rewrite::{RewriteDriver, RewriteSummary, RuleSet};
use kirin_test_languages::GraphFunctionLanguage as L;
use kirin_wildcard::rewrite_rule;

/// `-(-x)` is `x`; the `neg`s are left to the cleanup.
#[rewrite_rule(language = L)]
fn double_neg() {
    let a = match_stmt![Arith::neg(x)];
    let r = match_stmt![Arith::neg(a)];
    rewrite!(r, {
        replace!(r, x);
    })
}

/// A one-function program whose body is a `DiGraph` on `%x: i64`.
fn graph_program(body: &str, yielded: &str) -> String {
    format!(
        "stage @g fn @f(i64) -> i64;\n\
         specialize @g fn @f(i64) -> i64 digraph ^graph(%x: i64) {{\n{body}\n  yield {yielded};\n}}\n"
    )
}

fn parse(input: &str) -> (Program<StageInfo<L>>, CompileStage) {
    let mut program: Program<StageInfo<L>> = Program::new();
    program.parse(input).expect("the program parses");
    let stage = program.stage_by_name("g").expect("the stage exists");
    (program, stage)
}

fn printed(input: &str) -> String {
    parse(input).0.sprint()
}

/// Run `rules` over `input`, returning the printed result.
fn rewrite(rules: &RuleSet<L>, input: &str) -> (String, RewriteSummary) {
    let (mut program, stage) = parse(input);
    let driver = RewriteDriver::new(rules);
    let summary = program
        .run_pass(stage, |rewriter| driver.run(rewriter))
        .expect("the pass succeeds");
    (program.sprint(), summary)
}

#[test]
fn dead_digraph_members_are_erased_from_the_sinks_back() {
    let no_rules = RuleSet::build(|_| Vec::<Statement>::new()).unwrap();
    // `%u` is an unused sink. `%p` has two consumers, both dead, so it is only
    // found dead once the second is. `%k` is a sink kept alive by
    // the yield.
    let input = graph_program(
        "  %u = add %x, %x -> i64;\n  \
           %p = neg %x -> i64;\n  \
           %e1 = add %p, %x -> i64;\n  \
           %e2 = add %p, %p -> i64;\n  \
           %k = neg %x -> i64;",
        "%k",
    );
    let (output, summary) = rewrite(&no_rules, &input);
    assert_eq!(
        output,
        printed(&graph_program("  %k = neg %x -> i64;", "%k"))
    );
    assert_eq!(summary.erased, 4);
}

#[test]
fn a_dead_chain_listed_users_first_is_erased_in_one_cleanup() {
    let no_rules = RuleSet::build(|_| Vec::<Statement>::new()).unwrap();
    // Each member uses the one after it: a back-to-front pass over the list,
    // as a block's cleanup makes, would find only `%c` dead.
    let input = graph_program(
        "  %c = add %b, %b -> i64;\n  \
           %b = neg %a -> i64;\n  \
           %a = neg %x -> i64;\n  \
           %k = neg %x -> i64;",
        "%k",
    );
    let (output, summary) = rewrite(&no_rules, &input);
    assert_eq!(
        output,
        printed(&graph_program("  %k = neg %x -> i64;", "%k"))
    );
    assert_eq!(
        summary,
        RewriteSummary {
            sweeps: 2,
            applied: 0,
            erased: 3,
        }
    );
}

#[test]
fn double_negation_is_removed_in_a_digraph() {
    let rules = RuleSet::build(|stage| vec![double_neg(stage)]).unwrap();
    let input = graph_program("  %a = neg %x -> i64;\n  %b = neg %a -> i64;", "%b");
    let (output, summary) = rewrite(&rules, &input);
    assert_eq!(output, printed(&graph_program("", "%x")));
    assert_eq!(
        summary,
        RewriteSummary {
            sweeps: 2,
            applied: 1,
            erased: 2,
        }
    );
}
