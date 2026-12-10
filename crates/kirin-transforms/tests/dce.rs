//! Dead-code elimination: each test runs the pass on a program and compares
//! the printed result with the expected program.

use kirin::prelude::*;
use kirin_database::Database;
use kirin_demand::StageDemand;
use kirin_test_languages::{GraphFunctionLanguage, ScfFunctionLanguage};
use kirin_transforms::{DeadCodeElimination, Pass};

/// Define `$name(input, expected)` for language `$lang`: run the pass on
/// stage `@test` of `input` and check that the result prints as `expected`
/// does.
macro_rules! dce_on {
    ($name:ident, $lang:ty) => {
        fn $name(input: &str, expected: &str) {
            let mut program: Program<StageInfo<$lang>> = Program::new();
            program.parse(input).expect("the input parses");
            let stage = program.stage_by_name("test").expect("stage @test exists");
            let mut db = Database::new(program);
            db.register::<StageDemand<$lang>>();
            DeadCodeElimination::<$lang>::new()
                .run_on(&mut db, stage)
                .expect("the pass runs");

            let mut want: Program<StageInfo<$lang>> = Program::new();
            want.parse(expected).expect("the expected program parses");
            assert_eq!(db.program().sprint(), want.sprint());
        }
    };
}

dce_on!(dce, GraphFunctionLanguage);
dce_on!(dce_scf, ScfFunctionLanguage);

#[test]
fn an_undemanded_chain_is_erased() {
    dce(
        "stage @test fn @main(i64, i64) -> i64;
specialize @test fn @main(i64, i64) -> i64 cfg {
  ^entry(%a: i64, %b: i64) {
    %s = add %a, %b -> i64;
    %t = mul %s, %a -> i64;
    %u = sub %a, %b -> i64;
    ret %u;
  }
}
",
        "stage @test fn @main(i64, i64) -> i64;
specialize @test fn @main(i64, i64) -> i64 cfg {
  ^entry(%a: i64, %b: i64) {
    %u = sub %a, %b -> i64;
    ret %u;
  }
}
",
    );
}

/// A call is not pure, so it stays although nothing demands its result, and
/// so does `%y`, which nothing demands but the call uses.
#[test]
fn an_impure_statement_and_what_it_uses_are_kept() {
    dce(
        "stage @test fn @g(i64) -> i64;
stage @test fn @main(i64) -> i64;
specialize @test fn @g(i64) -> i64 cfg {
  ^entry(%x: i64) {
    ret %x;
  }
}
specialize @test fn @main(i64) -> i64 cfg {
  ^entry(%x: i64) {
    %y = neg %x -> i64;
    %r = call.named @g(%y) -> i64;
    %s = neg %r -> i64;
    ret %x;
  }
}
",
        "stage @test fn @g(i64) -> i64;
stage @test fn @main(i64) -> i64;
specialize @test fn @g(i64) -> i64 cfg {
  ^entry(%x: i64) {
    ret %x;
  }
}
specialize @test fn @main(i64) -> i64 cfg {
  ^entry(%x: i64) {
    %y = neg %x -> i64;
    %r = call.named @g(%y) -> i64;
    ret %x;
  }
}
",
    );
}

#[test]
fn an_undemanded_statement_in_a_nested_body_is_erased() {
    dce_scf(
        "stage @test fn @main(i64, i64) -> i64;
specialize @test fn @main(i64, i64) -> i64 cfg {
  ^entry(%x: i64, %c: i64) {
    %r = if %c then block ^then() {
      %d = neg %x -> i64;
      yield %x;
    } else block ^else() {
      yield %x;
    } -> i64;
    ret %r;
  }
}
",
        "stage @test fn @main(i64, i64) -> i64;
specialize @test fn @main(i64, i64) -> i64 cfg {
  ^entry(%x: i64, %c: i64) {
    %r = if %c then block ^then() {
      yield %x;
    } else block ^else() {
      yield %x;
    } -> i64;
    ret %r;
  }
}
",
    );
}

/// Nothing demands `%d` or `^exit`'s argument, but the branch still passes
/// `%d`, so `%d` stays.
#[test]
fn an_undemanded_value_passed_to_a_block_is_kept() {
    let input = "stage @test fn @main(i64) -> i64;
specialize @test fn @main(i64) -> i64 cfg {
  ^entry(%x: i64) {
    %d = neg %x -> i64;
    br ^exit(%d);
  }
  ^exit(%y: i64) {
    ret %x;
  }
}
";
    dce(input, input);
}
