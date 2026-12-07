//! `#[rewrite_rule]` building statements that own blocks: each block
//! argument of a `create![..]` becomes a block of the pattern, holding the
//! statements written in it and ending in its terminator.

use kirin::prelude::*;
use kirin_arith::Arith;
use kirin_scf::{For, If, Yield};
use kirin_test_languages::ScfFunctionLanguage as L;
use kirin_test_utils::roundtrip;
use kirin_wildcard::{PatternLanguage, PatternRule, rewrite_rule};

/// Replaces a `neg` with a loop whose body holds an `scf.if`: the `if` reads
/// the loop variable, and its arms read a value the body computed before it.
#[rewrite_rule(language = L)]
fn neg_to_loop() {
    let r = match_stmt![Arith::neg(x)];
    rewrite!(r, {
        let [s] = create![For::r#for(x, x, x, [x], |i, acc| {
            let n = create![Arith::add(acc, i)];
            let [t] = create![If::r#if(i, { create![Yield::r#yield([n])] }, {
                create![Yield::r#yield([acc])]
            },)];
            create![Yield::r#yield([t])]
        })];
        replace!(r, s);
    })
}

/// The same name bound in two sibling blocks, each visible only in its own.
#[rewrite_rule(language = L)]
fn neg_to_if() {
    let r = match_stmt![Arith::neg(x)];
    rewrite!(r, {
        let [s] = create![If::r#if(
            x,
            {
                let n = create![Arith::neg(x)];
                create![Yield::r#yield([n])]
            },
            {
                let n = create![Arith::add(x, x)];
                create![Yield::r#yield([n])]
            },
        )];
        replace!(r, s);
    })
}

/// Build `rule`'s pattern in a stage of its own, and finalize it.
fn build(
    rule: impl FnOnce(&mut BuilderStageInfo<PatternLanguage<L>>) -> PatternRule<L>,
) -> (StageInfo<PatternLanguage<L>>, Statement) {
    let mut stage = BuilderStageInfo::default();
    let pattern = rule(&mut stage).pattern();
    let stage = stage.finalize().expect("the rule builds a valid pattern");
    (stage, pattern)
}

#[test]
fn a_block_reads_its_arguments_and_the_values_around_it() {
    let (stage, pattern) = build(neg_to_loop);
    let expected = r#"
wildcard.pattern @neg_to_loop block ^neg_to_loop_pat {
  %x = wildcard.hole -> i64;
  %r = neg %x -> i64;
  wildcard.rewrite %r block ^neg_to_loop_rw {
    %s = for %x .. %x step %x iter_args (%x) do block ^0(%i: i64, %acc: i64) {
      %n = add %acc, %i -> i64;
      %t = if %i then block ^1 {
        yield %n;
      } else block ^2 {
        yield %acc;
      } -> i64;
      yield %t;
    } -> i64;
    wildcard.replace %r with %s;
  };
}
"#;
    assert_eq!(
        roundtrip::render_statement(&stage, pattern).trim(),
        expected.trim()
    );
}

#[test]
fn sibling_blocks_bind_the_same_name_apart() {
    let (stage, pattern) = build(neg_to_if);
    let expected = r#"
wildcard.pattern @neg_to_if block ^neg_to_if_pat {
  %x = wildcard.hole -> i64;
  %r = neg %x -> i64;
  wildcard.rewrite %r block ^neg_to_if_rw {
    %s = if %x then block ^0 {
      %n = neg %x -> i64;
      yield %n;
    } else block ^1 {
      %n = add %x, %x -> i64;
      yield %n;
    } -> i64;
    wildcard.replace %r with %s;
  };
}
"#;
    assert_eq!(
        roundtrip::render_statement(&stage, pattern).trim(),
        expected.trim()
    );
}
