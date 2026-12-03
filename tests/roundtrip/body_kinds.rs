//! Program round trips for all four callable body kinds and nested graphs.

use kirin_test_languages::GraphFunctionLanguage;
use kirin_test_utils::roundtrip;

/// One program with all four callable body kinds, plus a CFG-bodied
/// `@main` whose `graph_eval` statement carries a *nested* DiGraph, so the
/// nested-body path is tagged and round-tripped too.
const ALL_BODY_KINDS: &str = r#"
stage @test fn @by_cfg(i64, i64) -> i64;
stage @test fn @by_block(i64, i64) -> i64;
stage @test fn @by_digraph(i64, i64) -> i64;
stage @test fn @by_ungraph(i64, i64) -> i64;
stage @test fn @main(i64, i64) -> i64;

specialize @test fn @by_cfg(i64, i64) -> i64 {
  ^entry(%x: i64, %y: i64) {
    %s = add %x, %y -> i64;
    ret %s;
  }
  ^unused(%z: i64) {
    ret %z;
  }
}

specialize @test fn @by_block(i64, i64) -> i64 {
  block ^body(%x: i64, %y: i64) {
    %s = sub %x, %y -> i64;
    ret %s;
  }
}

specialize @test fn @by_digraph(i64, i64) -> i64 {
  digraph ^g0(%x: i64) capture(%y: i64) {
    %s = mul %x, %y -> i64;
    yield %s;
  }
}

specialize @test fn @by_ungraph(i64, i64) -> i64 {
  ungraph ^u0(%x: i64, %y: i64) {
    %s = add %x, %y -> i64;
    %t = mul %s, %s -> i64;
  }
}

specialize @test fn @main(i64, i64) -> i64 {
  ^entry(%x: i64, %y: i64) {
    %a = call.named @by_cfg(%x, %y) -> i64;
    %b = call.named @by_block(%x, %y) -> i64;
    %c = call.named @by_digraph(%x, %y) -> i64;
    %d = call.named @by_ungraph(%x, %y) -> i64;
    %e = graph_eval %a, %b digraph ^g1(%p: i64, %q: i64) {
      %n = add %p, %q -> i64;
      yield %n;
    } -> i64;
    %f = add %c, %d -> i64;
    %r = add %e, %f -> i64;
    ret %r;
  }
}
"#;

/// parse → emit → pretty-print → reparse → pretty-print, comparing both
/// renders. A missing or spurious discriminator on any of the four kinds
/// breaks either the first parse or the reparse.
#[test]
fn test_all_body_kinds_program_roundtrip() {
    roundtrip::assert_program_roundtrip::<GraphFunctionLanguage>(ALL_BODY_KINDS);
    roundtrip::assert_program_roundtrip::<GraphFunctionLanguage>(
        &ALL_BODY_KINDS.replace('\n', " "),
    );
}

/// The callable braces follow the return type and enclose any discriminator.
#[test]
fn test_printed_callable_body_boundaries() {
    use kirin::prelude::*;

    let mut program: Program<StageInfo<GraphFunctionLanguage>> = Program::new();
    program
        .parse(ALL_BODY_KINDS)
        .expect("program parse should succeed");
    let printed = program.sprint();

    for expected in [
        "@by_cfg (i64, i64) -> i64 {",
        "@by_block (i64, i64) -> i64 {\n  block ^body(%x: i64, %y: i64) {",
        "@by_digraph (i64, i64) -> i64 {\n  digraph ^g0(%x: i64) capture(%y: i64) {",
        "@by_ungraph (i64, i64) -> i64 {\n  ungraph ^u0(%x: i64, %y: i64) {",
    ] {
        assert!(
            printed.contains(expected),
            "expected {expected:?} in printed program:\n{printed}"
        );
    }

    // A CFG starts directly with its untagged member blocks.
    assert!(
        printed.contains("@by_cfg (i64, i64) -> i64 {\n  ^entry(%x: i64, %y: i64) {"),
        "CFG member blocks should print untagged:\n{printed}"
    );
    assert!(
        !printed.contains("block ^entry"),
        "CFG member blocks must not be tagged:\n{printed}"
    );
}
