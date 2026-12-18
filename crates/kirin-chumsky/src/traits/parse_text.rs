use chumsky::span::SimpleSpan;
use kirin_ir::{Builder, BuilderStageInfo, Dialect, Program, StageInfo};

use super::emit_ir::EmitContext;
use super::has_parser::ParseError;
use super::parse_emit::{ChumskyError, ParseEmit};

/// Extension trait for parsing a single statement from text.
///
/// Generic over `L` (the dialect) and `Ctx` (extra context needed to locate
/// the target stage). The default `Ctx = ()` applies to `StageInfo<L>` where
/// the receiver *is* the stage, so callers simply write
/// `stage.parse_statement(input)`. For `Program<S>`, `Ctx` is
/// [`CompileStage`](kirin_ir::CompileStage) and callers write
/// `program.parse_statement::<MyLang>(stage_id, input)`.
///
/// # Examples
///
/// ```ignore
/// use kirin_chumsky::prelude::*;
///
/// // StageInfo — dialect inferred, no extra context:
/// let mut stage: StageInfo<MyLang> = StageInfo::default();
/// let stmt = stage.parse_statement("%res = add %a, %b")?;
///
/// // Program — dialect specified via turbofish, stage ID required:
/// let mut program: Program<StageInfo<MyLang>> = Program::new();
/// let id = program.add_stage().stage(StageInfo::default()).new();
/// let stmt = program.parse_statement::<MyLang>(id, "%res = add %a, %b")?;
/// ```
pub trait ParseStatementText<L: Dialect, Ctx = ()> {
    fn parse_statement(
        &mut self,
        ctx: Ctx,
        input: &str,
    ) -> Result<kirin_ir::Statement, ChumskyError>;
}

/// Blanket convenience: when `Ctx = ()`, allow calling without the unit arg.
///
/// This lets `StageInfo<L>` users write `stage.parse_statement(input)` instead
/// of `stage.parse_statement((), input)`.
pub trait ParseStatementTextExt<L: Dialect>: ParseStatementText<L, ()> {
    fn parse_statement(&mut self, input: &str) -> Result<kirin_ir::Statement, ChumskyError>;
}

impl<T, L> ParseStatementTextExt<L> for T
where
    L: Dialect,
    T: ParseStatementText<L, ()>,
{
    fn parse_statement(&mut self, input: &str) -> Result<kirin_ir::Statement, ChumskyError> {
        <Self as ParseStatementText<L, ()>>::parse_statement(self, (), input)
    }
}

/// Helper: collect pre-existing named SSAs from a stage for emit-context seeding.
fn collect_existing_ssas(
    stage: &BuilderStageInfo<impl Dialect>,
) -> Vec<(String, kirin_ir::SSAValue)> {
    let symbols = stage.symbol_table();
    stage
        .ssa_infos()
        .filter_map(|ssa| {
            let symbol = ssa.name()?;
            let name = symbols.resolve(symbol)?.clone();
            Some((name, ssa.id()))
        })
        .collect()
}

/// Helper: parse text into IR on a [`Builder`].
fn parse_statement_on_builder_stage<L>(
    stage: &mut Builder<'_, L>,
    input: &str,
) -> Result<kirin_ir::Statement, ChumskyError>
where
    L: Dialect + ParseEmit<L>,
{
    let existing_ssas = collect_existing_ssas(stage);
    let mut emit_ctx = EmitContext::new(stage);
    for (name, ssa) in existing_ssas {
        // Pre-existing SSAs are already valid; duplicates cannot occur here
        // because names come from the stage's own symbol table.
        let _ = emit_ctx.register_ssa(name, ssa);
    }
    emit_ctx.parse_and_emit(input)
}

impl<L> ParseStatementText<L> for StageInfo<L>
where
    L: Dialect + ParseEmit<L>,
{
    fn parse_statement(
        &mut self,
        (): (),
        input: &str,
    ) -> Result<kirin_ir::Statement, ChumskyError> {
        self.try_with_builder(|builder| parse_statement_on_builder_stage::<L>(builder, input))
    }
}

impl<L> ParseStatementText<L> for BuilderStageInfo<L>
where
    L: Dialect + ParseEmit<L>,
{
    fn parse_statement(
        &mut self,
        (): (),
        input: &str,
    ) -> Result<kirin_ir::Statement, ChumskyError> {
        parse_statement_on_builder_stage::<L>(&mut self.builder(), input)
    }
}

impl<L> ParseStatementText<L> for Builder<'_, L>
where
    L: Dialect + ParseEmit<L>,
{
    fn parse_statement(
        &mut self,
        (): (),
        input: &str,
    ) -> Result<kirin_ir::Statement, ChumskyError> {
        parse_statement_on_builder_stage::<L>(self, input)
    }
}

impl<L, S> ParseStatementText<L, kirin_ir::CompileStage> for Program<S>
where
    L: Dialect + ParseEmit<L>,
    S: kirin_ir::HasStageInfo<L>,
{
    fn parse_statement(
        &mut self,
        stage_id: kirin_ir::CompileStage,
        input: &str,
    ) -> Result<kirin_ir::Statement, ChumskyError> {
        let status = self.stage_status(stage_id);
        let stage_entry = self.stage_mut(stage_id).ok_or_else(|| {
            let message = match status {
                None | Some(kirin_ir::StageStatus::Present) => {
                    format!("stage {stage_id:?} not found in program")
                }
                Some(kirin_ir::StageStatus::Transferred) => format!(
                    "stage {stage_id:?} is on loan to a rewrite pass that never returned it"
                ),
                Some(kirin_ir::StageStatus::Poisoned) => {
                    format!("stage {stage_id:?} was poisoned by a failed rewrite pass")
                }
            };
            ChumskyError::Parse(vec![ParseError {
                message,
                span: SimpleSpan::from(0..0),
            }])
        })?;
        let stage =
            <S as kirin_ir::HasStageInfo<L>>::try_stage_info_mut(stage_entry).ok_or_else(|| {
                ChumskyError::Parse(vec![ParseError {
                    message: "stage does not contain the requested dialect".to_string(),
                    span: SimpleSpan::from(0..0),
                }])
            })?;
        stage.try_with_builder(|builder| parse_statement_on_builder_stage::<L>(builder, input))
    }
}
