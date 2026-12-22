//! The stage-wide demand analysis, run through the analysis database.

use kirin::ir::{HasCallableBody, HasResults};
use kirin::prelude::{CompileStage, GetInfo, ParseProgramText, Program, SSAValue, StageInfo};
use kirin_database::Database;
use kirin_demand::StageDemand;
use kirin_interpreter::{Body, Callee, CrossStageLinker, Linker, SameStageLinker};
use kirin_ir::Rewriter;
use kirin_test_languages::{ArithFunctionLanguage as L, GraphFunctionLanguage};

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
/// signature: a wrong count would fail the analysis with an arity mismatch.
#[test]
fn every_returned_value_is_demanded() {
    let (db, stage) = database(
        "stage @test fn @main(i64, i64) -> i64, i64;
specialize @test fn @main(i64, i64) -> i64, i64 cfg {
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

/// A function returning nothing has zero outputs, so nothing it does not
/// use is demanded.
#[test]
fn a_function_returning_nothing_demands_nothing() {
    let (db, stage) = database(
        "stage @test fn @main(i64);
specialize @test fn @main(i64) cfg {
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

/// The output count comes from the signature, so a live specialization whose
/// definition is gone fails the analysis instead of being skipped, which
/// would leave its body's values undemanded. Here `@g`'s definition is a
/// `fn` nested in `@main`'s body, so a rewrite can erase it.
#[test]
fn a_specialization_without_a_definition_fails_the_analysis() {
    let mut program: Program<StageInfo<L>> = Program::new();
    ParseProgramText::parse(
        &mut program,
        "stage @test fn @main(i64) -> i64;
stage @test fn @g(i64) -> i64;
specialize @test fn @main(i64) -> i64 cfg {
  ^entry(%x: i64) {
    fn @g(i64) -> i64 cfg {
      ^entry(%y: i64) {
        ret %y;
      }
    };
    ret %x;
  }
}
",
    )
    .expect("the program parses");
    let stage = program.stage_by_name("test").expect("stage @test exists");
    let info = program.stage_mut(stage).expect("the stage exists");
    let g = info
        .staged_function_arena()
        .iter()
        .find(|function| function.specializations().is_empty())
        .expect("@g has no specialization yet")
        .id();
    let main = *info
        .staged_function_arena()
        .iter()
        .find(|function| function.id() != g)
        .expect("@main exists")
        .specializations()[0]
        .definition();
    let Some(Body::CFG(cfg)) = main.expect_info(info).definition().callable_body() else {
        panic!("@main has a CFG body")
    };
    let entry = cfg.blocks(info).next().expect("@main has an entry block");
    let nested = entry
        .statements(info)
        .next()
        .expect("the nested fn is the first statement");
    info.with_builder(|builder| {
        builder
            .specialize()
            .staged_func(g)
            .definition(nested)
            .new()
            .expect("the nested fn defines @g")
    })
    .expect("the stage finalizes");
    Rewriter::new(info)
        .erase_statement(nested)
        .expect("the nested fn is erased");

    let mut db = Database::new(program);
    db.register::<StageDemand<L>>();
    let error = db
        .get::<StageDemand<L>>(&stage)
        .expect_err("a specialization without a signature fails the analysis");
    assert!(error.to_string().contains("has no signature"), "{error}");
}

/// `@id` is specialized only at `@lowered`, so `@main`'s call reaches it only
/// through a cross-stage linker. With [`CrossStageLinker`], demand crosses
/// the call: `@id` returns its parameter, so `@main`'s argument is demanded.
/// The default [`SameStageLinker`] cannot resolve the call and fails.
#[test]
fn a_cross_stage_linker_follows_calls_into_another_stage() {
    let mut program: Program<StageInfo<G>> = Program::new();
    ParseProgramText::parse(
        &mut program,
        "stage @source fn @main(i64) -> i64;
stage @source fn @id(i64) -> i64;
stage @lowered fn @id(i64) -> i64;
specialize @source fn @main(i64) -> i64 cfg {
  ^entry(%x: i64) {
    %y = call.named @id(%x) -> i64;
    ret %y;
  }
}
specialize @lowered fn @id(i64) -> i64 block ^body(%a: i64) {
  ret %a;
}
",
    )
    .expect("the program parses");
    let source = program
        .stage_by_name("source")
        .expect("stage @source exists");
    let main = program
        .lookup_function_by_name("main")
        .expect("@main exists");
    let target = SameStageLinker
        .resolve(&program, source, &Callee::Function(main))
        .expect("@main has a specialization at @source");
    let Ok(Body::CFG(cfg)) = target.body(&program) else {
        panic!("@main has a CFG body")
    };
    let info = program.stage(source).expect("the stage exists");
    let entry = cfg.blocks(info).next().expect("@main has an entry block");
    let x = SSAValue::from(entry.expect_info(info).arguments()[0]);
    let call = entry.statements(info).next().expect("the call");
    let [y] = call
        .expect_info(info)
        .definition()
        .results()
        .copied()
        .collect::<Vec<_>>()[..]
    else {
        panic!("the call has one result")
    };
    let y = SSAValue::from(y);

    let mut db = Database::new(program);
    db.register::<StageDemand<G>>();
    db.register::<StageDemand<G, CrossStageLinker>>();
    let demanded = db
        .get::<StageDemand<G, CrossStageLinker>>(&source)
        .expect("the analysis runs");
    assert!(demanded.is_demanded(x));
    assert!(demanded.is_demanded(y));
    db.get::<StageDemand<G>>(&source)
        .expect_err("the same-stage linker cannot resolve `@id`");
}

type G = GraphFunctionLanguage;

/// `G`'s program from `input`, with a database running [`StageDemand`].
fn graph_database(input: &str) -> (Database<StageInfo<G>>, CompileStage) {
    let mut program: Program<StageInfo<G>> = Program::new();
    ParseProgramText::parse(&mut program, input).expect("the program parses");
    let stage = program.stage_by_name("test").expect("stage @test exists");
    let mut db = Database::new(program);
    db.register::<StageDemand<G>>();
    (db, stage)
}

/// The values of `function`'s single-block CFG body: the block's arguments,
/// then its statements' results.
fn graph_values(db: &Database<StageInfo<G>>, stage: CompileStage, function: &str) -> Vec<SSAValue> {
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
    let entry = cfg
        .blocks(info)
        .next()
        .expect("the body has an entry block");
    let args = entry
        .expect_info(info)
        .arguments()
        .iter()
        .copied()
        .map(SSAValue::from);
    let results = entry.statements(info).flat_map(|stmt| {
        stmt.expect_info(info)
            .definition()
            .results()
            .copied()
            .map(SSAValue::from)
            .collect::<Vec<_>>()
    });
    args.chain(results).collect()
}

/// `@pick` is a root with both outputs demanded, and `@main` requests only
/// its first. The two requests are different contexts, so `@pick`'s root
/// does not answer `@main`'s call: `%y` feeds only the unused output and
/// stays undemanded, whichever root is solved first.
#[test]
fn a_partial_request_is_not_answered_by_a_full_one() {
    let (db, stage) = graph_database(
        "stage @test fn @pick(i64, i64) -> i64, i64;
stage @test fn @main(i64, i64) -> i64;
specialize @test fn @pick(i64, i64) -> i64, i64 cfg {
  ^entry(%a: i64, %b: i64) {
    ret %a, %b;
  }
}
specialize @test fn @main(i64, i64) -> i64 cfg {
  ^entry(%x: i64, %y: i64) {
    %r0, %r1 = call.named @pick(%x, %y) -> i64, i64;
    ret %r0;
  }
}
",
    );
    let demanded = db.get::<StageDemand<G>>(&stage).expect("the analysis runs");
    let [a, b] = graph_values(&db, stage, "pick")[..] else {
        panic!("two arguments")
    };
    let [x, y, r0, r1] = graph_values(&db, stage, "main")[..] else {
        panic!("two arguments and two results")
    };
    assert!(demanded.is_demanded(a));
    assert!(demanded.is_demanded(b));
    assert!(demanded.is_demanded(x));
    assert!(demanded.is_demanded(r0));
    assert!(!demanded.is_demanded(y));
    assert!(!demanded.is_demanded(r1));
}

/// `@main` uses every output of `@helper`, so solving `@main` also solves
/// `@helper` with every output demanded, its own root's request. That root
/// is then skipped, and `@helper`'s values still count as demanded.
#[test]
fn a_root_solved_as_a_callee_keeps_its_facts() {
    let (db, stage) = graph_database(
        "stage @test fn @main(i64) -> i64;
stage @test fn @helper(i64) -> i64;
specialize @test fn @main(i64) -> i64 cfg {
  ^entry(%x: i64) {
    %r = call.named @helper(%x) -> i64;
    ret %r;
  }
}
specialize @test fn @helper(i64) -> i64 cfg {
  ^entry(%y: i64) {
    %z = neg %y -> i64;
    ret %z;
  }
}
",
    );
    let demanded = db.get::<StageDemand<G>>(&stage).expect("the analysis runs");
    let mut values = graph_values(&db, stage, "main");
    values.extend(graph_values(&db, stage, "helper"));
    assert_eq!(values.len(), 4, "%x, %r, %y and %z");
    assert!(values.into_iter().all(|value| demanded.is_demanded(value)));
}

/// An ungraph-bodied function next to a CFG function does not fail the
/// stage. Everything in the ungraph body is demanded, so is the argument
/// `@main` passes it, and `@main`'s own results are as precise as ever.
#[test]
fn an_ungraph_function_demands_everything_it_holds() {
    let (db, stage) = graph_database(
        "stage @test fn @main(i64, i64) -> i64;
stage @test fn @undirected(i64) -> i64;
specialize @test fn @main(i64, i64) -> i64 cfg {
  ^entry(%x: i64, %unused: i64) {
    %r = call.named @undirected(%x) -> i64;
    ret %r;
  }
}
specialize @test fn @undirected(i64) -> i64 ungraph ^graph(%p: i64) {
  %q = neg %p -> i64;
}
",
    );
    let demanded = db.get::<StageDemand<G>>(&stage).expect("the analysis runs");
    let [x, unused, r] = graph_values(&db, stage, "main")[..] else {
        panic!("two arguments and one result")
    };
    assert!(demanded.is_demanded(x));
    assert!(demanded.is_demanded(r));
    assert!(!demanded.is_demanded(unused));

    let program = db.program();
    let info = program.stage(stage).expect("the stage exists");
    let function = program
        .lookup_function_by_name("undirected")
        .expect("@undirected exists");
    let target = SameStageLinker
        .resolve(program, stage, &Callee::Function(function))
        .expect("@undirected has a specialization");
    let Ok(body @ Body::UnGraph(_)) = target.body(program) else {
        panic!("@undirected has an ungraph body")
    };
    let mut values: Vec<SSAValue> = body.inputs(info).expect("the graph is live").collect();
    values.extend(
        body.statements(info)
            .expect("the graph is live")
            .flat_map(|stmt| {
                stmt.expect_info(info)
                    .definition()
                    .results()
                    .copied()
                    .map(SSAValue::from)
                    .collect::<Vec<_>>()
            }),
    );
    assert_eq!(values.len(), 2, "%p and %q");
    assert!(values.into_iter().all(|value| demanded.is_demanded(value)));
}
