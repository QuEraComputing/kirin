//! The stage-wide demand analysis, run through the analysis database.

use kirin::ir::HasResults;
use kirin::ir::walk::{PreOrder, WalkOrder, WalkResult};
use kirin::prelude::{CompileStage, GetInfo, ParseProgramText, Program, SSAValue, StageInfo};
use kirin_database::Database;
use kirin_demand::StageDemand;
use kirin_interpreter::{Body, Callee, Linker, SameStageLinker};
use kirin_test_languages::{ArithFunctionLanguage as L, ScfFunctionLanguage};

type Db = Database<StageInfo<L>>;

fn database(input: &str) -> (Db, CompileStage) {
    let mut program: Program<StageInfo<L>> = Program::new();
    ParseProgramText::parse(&mut program, input).expect("the program parses");
    let stage = program.stage_by_name("test").expect("stage @test exists");
    let mut db = Database::new(program);
    db.register::<StageDemand<L>>();
    (db, stage)
}

/// The values of `function`'s body, one list per block in block order: the
/// block's arguments, then its statements' results.
fn values(db: &Db, stage: CompileStage, function: &str) -> Vec<Vec<SSAValue>> {
    let program = db.program();
    let info = program.stage(stage).expect("the stage exists");
    let function = program
        .lookup_function_by_name(function)
        .expect("the function exists");
    let target = SameStageLinker
        .resolve(program, stage, &Callee::Function(function))
        .expect("the function has a specialization");
    let Ok(Body::CFG(cfg)) = target.body(program) else {
        panic!("the function has a CFG body")
    };
    cfg.blocks(info)
        .map(|block| {
            let args = block
                .expect_info(info)
                .arguments()
                .iter()
                .copied()
                .map(SSAValue::from);
            let results = block.statements(info).flat_map(|stmt| {
                stmt.expect_info(info)
                    .definition()
                    .results()
                    .copied()
                    .map(SSAValue::from)
                    .collect::<Vec<_>>()
            });
            args.chain(results).collect()
        })
        .collect()
}

/// The analysis demands one fact per returned value, counted from the
/// `return`: a wrong count would fail the analysis with an arity mismatch.
#[test]
fn every_returned_value_is_demanded() {
    let (db, stage) = database(
        "stage @test fn @main(i64, i64) -> i64;
specialize @test fn @main(i64, i64) -> i64 cfg {
  ^entry(%x: i64, %y: i64) {
    %a = neg %x -> i64;
    %b = neg %y -> i64;
    ret %a, %b;
  }
}
",
    );
    let demanded = db.get::<StageDemand<L>>(&stage).expect("the analysis runs");
    let [x, y, a, b] = values(&db, stage, "main")[0][..] else {
        panic!("two arguments and two results")
    };
    assert!([x, y, a, b].into_iter().all(|v| demanded.is_demanded(v)));
}

/// A `return` with no values is zero outputs, so nothing it does not use
/// is demanded.
#[test]
fn a_function_returning_nothing_demands_nothing() {
    let (db, stage) = database(
        "stage @test fn @main(i64) -> i64;
specialize @test fn @main(i64) -> i64 cfg {
  ^entry(%x: i64) {
    %a = neg %x -> i64;
    ret;
  }
}
",
    );
    let demanded = db.get::<StageDemand<L>>(&stage).expect("the analysis runs");
    let [x, a] = values(&db, stage, "main")[0][..] else {
        panic!("one argument and one result")
    };
    assert!(!demanded.is_demanded(x));
    assert!(!demanded.is_demanded(a));
}

/// Every function is a root, so a function nothing calls still has its
/// returned value demanded.
#[test]
fn every_function_is_a_root() {
    let (db, stage) = database(
        "stage @test fn @main(i64) -> i64;
stage @test fn @other(i64) -> i64;
specialize @test fn @main(i64) -> i64 cfg {
  ^entry(%x: i64) {
    ret %x;
  }
}
specialize @test fn @other(i64) -> i64 cfg {
  ^entry(%y: i64) {
    %z = neg %y -> i64;
    ret %z;
  }
}
",
    );
    let demanded = db.get::<StageDemand<L>>(&stage).expect("the analysis runs");
    let [y, z] = values(&db, stage, "other")[0][..] else {
        panic!("one argument and one result")
    };
    assert!(demanded.is_demanded(y));
    assert!(demanded.is_demanded(z));
}

/// The only returns are in the arms of an `scf.if`, so the count comes from
/// a nested return: `ret %a` returns one value, and demands `%a`.
#[test]
fn a_return_nested_in_a_body_gives_the_count() {
    let mut program: Program<StageInfo<ScfFunctionLanguage>> = Program::new();
    ParseProgramText::parse(
        &mut program,
        "stage @test fn @main(i64, i64) -> i64;
specialize @test fn @main(i64, i64) -> i64 cfg {
  ^entry(%x: i64, %c: i64) {
    if %c then block ^then() {
      %a = neg %x -> i64;
      ret %a;
    } else block ^else() {
      ret %x;
    };
  }
}
",
    )
    .expect("the program parses");
    let stage = program.stage_by_name("test").expect("stage @test exists");
    // `%a` is the only statement result in the function.
    let a = {
        let info = program.stage(stage).expect("the stage exists");
        let function = info
            .staged_function_arena()
            .iter()
            .next()
            .expect("one function");
        let definition = *function.specializations()[0].definition();
        let mut results = Vec::new();
        PreOrder::walk(info, definition, |info, stmt| {
            let op = stmt.expect_info(info).definition();
            results.extend(op.results().copied().map(SSAValue::from));
            WalkResult::Advance
        });
        let [a] = results[..] else {
            panic!("one result")
        };
        a
    };
    let mut db = Database::new(program);
    db.register::<StageDemand<ScfFunctionLanguage>>();
    let demanded = db
        .get::<StageDemand<ScfFunctionLanguage>>(&stage)
        .expect("the analysis runs");
    assert!(demanded.is_demanded(a));
}
