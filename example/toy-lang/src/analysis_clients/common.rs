//! Test helpers shared by the analysis clients.

use kirin::prelude::*;
use kirin_database::Database;
use kirin_interpreter::{Body, Callee, Linker, SameStageLinker};
use rustc_hash::FxHashMap;

use crate::language::LowLevel;
use crate::stage::Stage;

/// Every live specialization of a stage, with its number of parameters.
pub(super) fn roots<L: Dialect + HasSignature<L>>(
    info: &StageInfo<L>,
) -> Vec<(SpecializedFunction, usize)> {
    info.staged_function_arena()
        .iter()
        .flat_map(|function| function.specializations())
        .filter(|specialization| !specialization.is_invalidated())
        .map(|specialization| {
            let signature = specialization
                .signature(info)
                .expect("a live test specialization declares a signature");
            (specialization.id(), signature.params().len())
        })
        .collect()
}

pub(super) fn parse(input: &str) -> Program<Stage> {
    let mut program: Program<Stage> = Program::new();
    ParseProgramText::parse(&mut program, input).expect("the program parses");
    program
}

/// A database over `input`, with no analysis registered, and its `lowered`
/// stage.
pub(super) fn new_database(input: &str) -> (Database<Stage>, CompileStage) {
    let program = parse(input);
    let stage = program.stage_by_name("lowered").expect("the stage exists");
    (Database::new(program), stage)
}

pub(super) fn printed(input: &str) -> String {
    parse(input).sprint()
}

/// `text` with each unnamed SSA value (`%` followed by digits only) renamed to
/// `%?0`, `%?1`, ... in order of first appearance. The printer shows an
/// unnamed value as its arena id, which depends on how many values were
/// allocated before it; comparing renumbered text ignores that. `?` cannot
/// start a name, so the new names never clash with named values.
// TODO(#941): remove once the printer numbers unnamed values by print order.
pub(super) fn renumbered(text: &str) -> String {
    let mut numbers: FxHashMap<&str, usize> = FxHashMap::default();
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(percent) = rest.find('%') {
        out.push_str(&rest[..=percent]);
        rest = &rest[percent + 1..];
        let end = rest
            .find(|c: char| !(c.is_alphanumeric() || c == '_'))
            .unwrap_or(rest.len());
        let token = &rest[..end];
        if !token.is_empty() && token.bytes().all(|b| b.is_ascii_digit()) {
            let next = numbers.len();
            let number = *numbers.entry(token).or_insert(next);
            out.push_str(&format!("?{number}"));
        } else {
            out.push_str(token);
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// `%z`, the result of `helper`'s `add`.
pub(super) fn helper_result(program: &Program<Stage>, stage: CompileStage) -> SSAValue {
    let helper = Callee::Function(program.lookup_function_by_name("helper").unwrap());
    let target = SameStageLinker.resolve(program, stage, &helper).unwrap();
    let Body::CFG(cfg) = target.body(program).unwrap() else {
        panic!("helper has a CFG body")
    };
    let Stage::Lowered(info) = program.stage(stage).unwrap() else {
        panic!("the lowered stage holds the lowered language")
    };
    let entry = cfg.blocks(info).next().unwrap();
    let add = entry
        .statements(info)
        .find(|stmt| matches!(stmt.expect_info(info).definition(), LowLevel::Arith(_)))
        .unwrap();
    SSAValue::from(*add.definition(info).results().next().unwrap())
}
