//! Parsing and elaborating functions of the test dialect `InferLanguage`,
//! shared by the tests of elaboration, simplification, generalization and
//! inference.

use std::collections::HashMap;

use kirin_chumsky::ParseProgramText;
use kirin_ir::{Function, GetInfo, Program, StageInfo, Symbol};
use kirin_test_languages::{InferCon, InferLanguage, InferTypeCon};
use kirin_types::{
    FunctionSig, FunctionTyping, InferError, IntSort, SigContext, StaticTerm, StaticTermId, Statics,
};

pub type InferProgram = Program<StageInfo<InferLanguage>>;
pub type InferStatics = Statics<IntSort, InferCon>;

/// The functions whose signatures a test supplies, by name.
pub type Known = Vec<(&'static str, FunctionSig<IntSort>)>;

/// Parses `source`, a program whose one stage is `@source`.
pub fn parse(source: &str) -> InferProgram {
    let mut program = InferProgram::new();
    program.parse(source).expect("program parses");
    program
}

/// Elaborates the function `name` of `source`, given the signatures of the
/// functions it calls, with its parameters' indices `Runtime` if `runtime`.
pub fn elaborate(
    source: &str,
    name: &str,
    statics: &mut InferStatics,
    known: Known,
    runtime: bool,
) -> Result<FunctionTyping, InferError<IntSort>> {
    let program = parse(source);
    let stage_id = program.stage_by_name("source").expect("one stage");
    let stage = program.stage(stage_id).expect("stage info");

    let lookup = |name: &str| -> Function {
        program
            .lookup_function_by_name(name)
            .expect("function exists")
    };
    let signatures: HashMap<_, _> = known
        .into_iter()
        .map(|(name, sig)| (lookup(name), sig))
        .collect();
    let resolve = |symbol: Symbol| program.resolve_function(stage, symbol);

    let specialization = program
        .unique_live_specialization::<InferLanguage>(lookup(name), stage_id)
        .expect("one live specialization");
    let function = *specialization.expect_info(stage).definition();
    FunctionTyping::elaborate(
        &mut SigContext::new(statics, &signatures, &resolve),
        stage,
        function,
        runtime,
    )
}

/// The type `con(args)`.
pub fn ty_con(
    statics: &mut InferStatics,
    con: InferTypeCon,
    args: Vec<StaticTermId>,
) -> StaticTermId {
    statics.alloc(StaticTerm::Constructor(con.into(), args))
}
