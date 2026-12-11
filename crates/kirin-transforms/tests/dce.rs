//! Dead-code elimination: each test runs the pass on a program and compares
//! the printed result with the expected program.

use kirin::prelude::*;
use kirin_arith::{Arith, ArithType};
use kirin_cf::ControlFlow;
use kirin_database::Database;
use kirin_demand::StageDemand;
use kirin_function::Return;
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

/// Nothing demands `^exit`'s argument, so it goes, and with it the operand
/// the branch passes and `%d`.
#[test]
fn an_undemanded_block_argument_is_removed() {
    dce(
        "stage @test fn @main(i64) -> i64;
specialize @test fn @main(i64) -> i64 cfg {
  ^entry(%x: i64) {
    %d = neg %x -> i64;
    br ^exit(%d);
  }
  ^exit(%y: i64) {
    ret %x;
  }
}
",
        "stage @test fn @main(i64) -> i64;
specialize @test fn @main(i64) -> i64 cfg {
  ^entry(%x: i64) {
    br ^exit();
  }
  ^exit() {
    ret %x;
  }
}
",
    );
}

/// Both edges of the `cond_br` go to `^join`, whose first argument nothing
/// demands: each edge loses its operand for it, and `%d` goes too.
#[test]
fn an_undemanded_block_argument_is_removed_from_both_edges_of_a_branch() {
    dce(
        "stage @test fn @main(i64, i64) -> i64;
specialize @test fn @main(i64, i64) -> i64 cfg {
  ^entry(%x: i64, %c: i64) {
    %d = neg %x -> i64;
    cond_br %c then=^join(%d, %x) else=^join(%x, %c);
  }
  ^join(%y: i64, %z: i64) {
    ret %z;
  }
}
",
        "stage @test fn @main(i64, i64) -> i64;
specialize @test fn @main(i64, i64) -> i64 cfg {
  ^entry(%x: i64, %c: i64) {
    cond_br %c then=^join(%x) else=^join(%c);
  }
  ^join(%z: i64) {
    ret %z;
  }
}
",
    );
}

/// `%i` only feeds `%i2`, which only feeds `%i` on the next iteration, so
/// both go. `%k` reaches the return, so it stays.
#[test]
fn an_undemanded_loop_carried_value_is_removed() {
    dce(
        "stage @test fn @main(i64, i64) -> i64;
specialize @test fn @main(i64, i64) -> i64 cfg {
  ^entry(%n: i64, %c: i64) {
    br ^loop(%n, %n);
  }
  ^loop(%i: i64, %k: i64) {
    %i2 = add %i, %n -> i64;
    cond_br %c then=^loop(%i2, %k) else=^exit(%k);
  }
  ^exit(%r: i64) {
    ret %r;
  }
}
",
        "stage @test fn @main(i64, i64) -> i64;
specialize @test fn @main(i64, i64) -> i64 cfg {
  ^entry(%n: i64, %c: i64) {
    br ^loop(%n);
  }
  ^loop(%k: i64) {
    cond_br %c then=^loop(%k) else=^exit(%k);
  }
  ^exit(%r: i64) {
    ret %r;
  }
}
",
    );
}

/// `%a`'s only user is in a later block, which is cleaned first.
#[test]
fn an_undemanded_chain_across_blocks_is_erased() {
    dce(
        "stage @test fn @main(i64) -> i64;
specialize @test fn @main(i64) -> i64 cfg {
  ^entry(%x: i64) {
    %a = neg %x -> i64;
    br ^next();
  }
  ^next() {
    %b = neg %a -> i64;
    ret %x;
  }
}
",
        "stage @test fn @main(i64) -> i64;
specialize @test fn @main(i64) -> i64 cfg {
  ^entry(%x: i64) {
    br ^next();
  }
  ^next() {
    ret %x;
  }
}
",
    );
}

/// The entry does not reach `^u1` or `^u2`. `%d`'s only user is in `^u2`,
/// which `^u1` branches to, so `^u2` is cleaned first: `%e` goes, then `%d`,
/// then `^u1`'s argument.
#[test]
fn an_undemanded_chain_across_unreached_blocks_is_erased() {
    dce(
        "stage @test fn @main(i64) -> i64;
specialize @test fn @main(i64) -> i64 cfg {
  ^entry(%x: i64) {
    ret %x;
  }
  ^u1(%y: i64) {
    %d = neg %y -> i64;
    br ^u2();
  }
  ^u2() {
    %e = neg %d -> i64;
    ret %x;
  }
}
",
        "stage @test fn @main(i64) -> i64;
specialize @test fn @main(i64) -> i64 cfg {
  ^entry(%x: i64) {
    ret %x;
  }
  ^u1() {
    br ^u2();
  }
  ^u2() {
    ret %x;
  }
}
",
    );
}

/// The same blocks listed the other way round, so `^u2` uses `%d` before
/// the block defining it is listed. Text cannot list a use before its
/// definition, so the input is built through the IR builder. The walk
/// follows the branch from `^u1` to `^u2`, not the block list.
#[test]
fn an_undemanded_chain_across_unreached_blocks_listed_in_reverse_is_erased() {
    type L = GraphFunctionLanguage;
    let mut program: Program<StageInfo<L>> = Program::new();
    let stage = program
        .add_stage()
        .stage(StageInfo::default())
        .name("test")
        .new();
    let info = program.stage_mut(stage).expect("stage @test exists");

    // ^entry(%x: i64) { ret %x; }
    let entry = info.with_builder(|b| {
        let x = b.block_argument().index(0);
        let ret = Return::<ArithType>::new(b, vec![x]);
        b.block()
            .name("entry")
            .argument(ArithType::I64)
            .arg_name("x")
            .terminator(ret)
            .new()
    });
    let x: SSAValue = entry.expect_info(info).arguments()[0].into();

    let definition = info.with_builder(|b| {
        // ^u1(%y: i64) { %d = neg %y -> i64; br ^u2(); }
        let y = b.block_argument().index(0);
        let d = Arith::<ArithType>::op_neg(b, y);
        let d_value: SSAValue = d.result.into();
        // ^u2() { %e = neg %d -> i64; ret %x; }
        let e = Arith::<ArithType>::op_neg(b, d_value);
        let ret = Return::<ArithType>::new(b, vec![x]);
        let u2 = b.block().name("u2").stmt(e).terminator(ret).new();
        let br = b
            .statement()
            .definition(L::Cf(ControlFlow::Branch {
                target: Successor::from_block(u2),
                args: vec![],
            }))
            .new();
        let u1 = b
            .block()
            .name("u1")
            .argument(ArithType::I64)
            .arg_name("y")
            .stmt(d)
            .terminator(br)
            .new();
        let body = b.cfg().add_block(entry).add_block(u2).add_block(u1).new();
        L::op_function(
            b,
            body,
            Signature::new(vec![ArithType::I64], ArithType::I64, ()),
        )
    });
    program
        .define_function::<L>()
        .stage(stage)
        .name("main")
        .signature(Signature::new(vec![ArithType::I64], ArithType::I64, ()))
        .definition(definition)
        .new()
        .expect("@main is defined");

    let mut db = Database::new(program);
    db.register::<StageDemand<L>>();
    DeadCodeElimination::<L>::new()
        .run_on(&mut db, stage)
        .expect("the pass runs");

    let mut want: Program<StageInfo<L>> = Program::new();
    want.parse(
        "stage @test fn @main(i64) -> i64;
specialize @test fn @main(i64) -> i64 cfg {
  ^entry(%x: i64) {
    ret %x;
  }
  ^u2() {
    ret %x;
  }
  ^u1() {
    br ^u2();
  }
}
",
    )
    .expect("the expected program parses");
    assert_eq!(db.program().sprint(), want.sprint());
}

/// Nothing demands `%s`, so it goes with what both arms yield for it, and
/// `%d` with it.
#[test]
fn an_undemanded_if_result_is_removed() {
    dce_scf(
        "stage @test fn @main(i64, i64) -> i64;
specialize @test fn @main(i64, i64) -> i64 cfg {
  ^entry(%x: i64, %c: i64) {
    %r, %s = if %c then block ^then() {
      %d = neg %x -> i64;
      yield %x, %d;
    } else block ^else() {
      yield %x, %x;
    } -> i64, i64;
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

/// Nothing demands `%r` or `%s`, so both results go with what the arms
/// yield for them, and `%d` with them. The `if` itself stays: it is not
/// pure.
#[test]
fn every_undemanded_if_result_is_removed() {
    dce_scf(
        "stage @test fn @main(i64, i64) -> i64;
specialize @test fn @main(i64, i64) -> i64 cfg {
  ^entry(%x: i64, %c: i64) {
    %r, %s = if %c then block ^then() {
      %d = neg %x -> i64;
      yield %x, %d;
    } else block ^else() {
      yield %x, %x;
    } -> i64, i64;
    ret %x;
  }
}
",
        "stage @test fn @main(i64, i64) -> i64;
specialize @test fn @main(i64, i64) -> i64 cfg {
  ^entry(%x: i64, %c: i64) {
    if %c then block ^then() {
      yield;
    } else block ^else() {
      yield;
    };
    ret %x;
  }
}
",
    );
}

/// Nothing demands `%junk` or `%j`, so the middle carried value goes: its
/// result, initial value, body argument and yielded value. The values on
/// either side stay paired with their own initial values and results.
#[test]
fn an_undemanded_for_carried_value_is_removed() {
    dce_scf(
        "stage @test fn @main(i64, i64, i64, i64) -> i64;
specialize @test fn @main(i64, i64, i64, i64) -> i64 cfg {
  ^entry(%lo: i64, %hi: i64, %s: i64, %x: i64) {
    %sum, %junk, %last = for %lo..%hi step %s iter_args(%x, %s, %lo) do block ^body(%i: i64, %acc: i64, %j: i64, %l: i64) {
      %acc2 = add %acc, %i -> i64;
      %j2 = add %j, %i -> i64;
      %l2 = add %l, %i -> i64;
      yield %acc2, %j2, %l2;
    } -> i64, i64, i64;
    %r = add %sum, %last -> i64;
    ret %r;
  }
}
",
        "stage @test fn @main(i64, i64, i64, i64) -> i64;
specialize @test fn @main(i64, i64, i64, i64) -> i64 cfg {
  ^entry(%lo: i64, %hi: i64, %s: i64, %x: i64) {
    %sum, %last = for %lo..%hi step %s iter_args(%x, %lo) do block ^body(%i: i64, %acc: i64, %l: i64) {
      %acc2 = add %acc, %i -> i64;
      %l2 = add %l, %i -> i64;
      yield %acc2, %l2;
    } -> i64, i64;
    %r = add %sum, %last -> i64;
    ret %r;
  }
}
",
    );
}

/// Nothing demands `%flag`, but the body branches on `%f`, so the second
/// carried value stays.
#[test]
fn a_for_carried_value_the_body_needs_is_kept() {
    let input = "stage @test fn @main(i64, i64, i64, i64, i64) -> i64;
specialize @test fn @main(i64, i64, i64, i64, i64) -> i64 cfg {
  ^entry(%lo: i64, %hi: i64, %s: i64, %x: i64, %c: i64) {
    %sum, %flag = for %lo..%hi step %s iter_args(%x, %c) do block ^body(%i: i64, %acc: i64, %f: i64) {
      %acc2 = add %acc, %i -> i64;
      %g = if %f then block ^then() {
        yield %i;
      } else block ^else() {
        yield %acc;
      } -> i64;
      yield %acc2, %g;
    } -> i64, i64;
    ret %sum;
  }
}
";
    dce_scf(input, input);
}
