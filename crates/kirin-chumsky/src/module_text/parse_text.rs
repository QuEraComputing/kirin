use chumsky::span::SimpleSpan;
use kirin_ir::{Builder, CompileStage, Dialect, Module, Program, StageInfo, Statement, Symbol};

use crate::__private::LexedInput;
use crate::{ChumskyError, EmitContext, ParseEmit, ParseError};

use super::syntax::ModuleText;

/// Parse one `mod @name { statement; ... }` into a stage.
///
/// Like [`ParseStatementText`](crate::ParseStatementText), `Ctx` locates the
/// stage: `()` on `StageInfo<L>`, [`CompileStage`] on `Program<S>`.
///
/// The module name is stage-local. Members have independent SSA scopes.
/// Use the function text API for definitions with projected names
/// (`{:name}`): standalone module parsing does not register them or preserve
/// names supplied by the function registry. On error the stage is left as it
/// was: no module is created and no member statement is kept, so the same
/// name can be parsed again.
///
/// In whole-program text the same module is written `stage @A mod @name
/// { ... }` and parsed by `ParseProgramText`.
pub trait ParseModuleText<L: Dialect, Ctx = ()> {
    fn parse_module(&mut self, ctx: Ctx, input: &str) -> Result<Module, ChumskyError>;
}

/// Blanket convenience: when `Ctx = ()`, allow calling without the unit arg.
pub trait ParseModuleTextExt<L: Dialect>: ParseModuleText<L, ()> {
    fn parse_module(&mut self, input: &str) -> Result<Module, ChumskyError>;
}

impl<T, L> ParseModuleTextExt<L> for T
where
    L: Dialect,
    T: ParseModuleText<L, ()>,
{
    fn parse_module(&mut self, input: &str) -> Result<Module, ChumskyError> {
        <Self as ParseModuleText<L, ()>>::parse_module(self, (), input)
    }
}

/// A parsed module whose members are emitted into the stage but which is not
/// created yet.
///
/// Program text holds these until the whole parse succeeds, so a failed parse
/// creates no module. Attach it to the stage it was emitted into.
pub struct PendingModule {
    name: Option<Symbol>,
    members: Vec<Statement>,
    pub(crate) bindings: Vec<(Statement, SimpleSpan)>,
}

impl PendingModule {
    /// Check the name, then emit and check every member, parsing each from
    /// the program's tokens. On error the stage is left as it was: no module
    /// exists and no member statement is kept.
    pub fn emit<L>(stage: &mut StageInfo<L>, input: LexedInput<'_>) -> Result<Self, ChumskyError>
    where
        L: Dialect + ParseEmit<L>,
    {
        stage.try_with_builder(|builder| Self::emit_on(builder, input, true))
    }

    /// Create the module and attach its members.
    ///
    /// # Errors
    ///
    /// The end-of-session check, if the session built malformed IR. The
    /// session is then undone, so the module is not created.
    pub fn attach<L: Dialect>(
        self,
        stage: &mut StageInfo<L>,
    ) -> Result<Module, kirin_ir::FinalizeError> {
        stage.with_builder(|builder| self.attach_on(builder))
    }

    fn emit_on<L>(
        stage: &mut Builder<'_, L>,
        input: LexedInput<'_>,
        program_text: bool,
    ) -> Result<Self, ChumskyError>
    where
        L: Dialect + ParseEmit<L>,
    {
        // The module's braces hold its members, not a body, so they are
        // parsed as written.
        let source = input.source();
        let ast = crate::traits::parse_regions::<ModuleText<'_>>(
            &source,
            input.text().len(),
            false,
            &mut Default::default(),
        )?
        .into_root();
        let name = ast
            .name
            .as_ref()
            .map(|name| stage.symbol_table_mut().intern(name.name.into()));
        if let (Some(name), Some(written)) = (name, &ast.name)
            && stage.module_by_name(name).is_some()
        {
            return Err(ChumskyError::Parse(vec![ParseError {
                message: format!("duplicate module @{}", written.name),
                span: written.span,
            }]));
        }
        let mut members = Vec::with_capacity(ast.members.len());
        let mut spans = Vec::with_capacity(ast.members.len());
        let mut bindings = Vec::new();
        for (specialization, span) in ast.members {
            if !program_text && let Some(name) = &specialization {
                return Err(ChumskyError::Parse(vec![ParseError {
                    message: "nested specializations require program text".into(),
                    span: name.span,
                }]));
            }
            let shift = |error: ChumskyError| match error {
                ChumskyError::Parse(mut errors) => {
                    for error in &mut errors {
                        error.span = SimpleSpan::from(
                            error.span.start + span.start..error.span.end + span.start,
                        );
                    }
                    ChumskyError::Parse(errors)
                }
                error => error,
            };
            let mut ctx = EmitContext::new(stage);
            let member = L::parse_and_emit_lexed(input.slice(span), &mut ctx).map_err(shift)?;
            if let Some(name) = specialization {
                bindings.push((member, name.span));
            }
            members.push(member);
            spans.push(span);
        }
        stage
            .check_module_members(&members)
            .map_err(|(index, message)| {
                ChumskyError::Parse(vec![ParseError {
                    message,
                    span: spans[index],
                }])
            })?;
        Ok(Self {
            name,
            members,
            bindings,
        })
    }

    fn attach_on<L: Dialect>(self, stage: &mut Builder<'_, L>) -> Module {
        stage
            .module()
            .maybe_name(self.name)
            .members(self.members)
            .new()
    }
}

impl<L> ParseModuleText<L> for StageInfo<L>
where
    L: Dialect + ParseEmit<L>,
{
    fn parse_module(&mut self, (): (), input: &str) -> Result<Module, ChumskyError> {
        self.try_with_builder(|builder| {
            let tokens = crate::traits::lex(input);
            let pending = PendingModule::emit_on(builder, LexedInput::new(input, &tokens), false)?;
            Ok(pending.attach_on(builder))
        })
    }
}

impl<L, S> ParseModuleText<L, CompileStage> for Program<S>
where
    L: Dialect + ParseEmit<L>,
    S: kirin_ir::HasStageInfo<L>,
{
    fn parse_module(
        &mut self,
        stage_id: CompileStage,
        input: &str,
    ) -> Result<Module, ChumskyError> {
        let stage = self
            .stage_mut(stage_id)
            .and_then(S::try_stage_info_mut)
            .ok_or_else(|| {
                ChumskyError::Parse(vec![ParseError {
                    message: format!(
                        "stage {stage_id:?} is unavailable or has a different dialect"
                    ),
                    span: SimpleSpan::from(0..0),
                }])
            })?;
        <StageInfo<L> as ParseModuleText<L>>::parse_module(stage, (), input)
    }
}
