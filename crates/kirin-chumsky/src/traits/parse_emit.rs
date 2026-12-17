use kirin_ir::{Dialect, Statement};

use super::{EmitContext, EmitError, EmitIR, HasParser, ParseError, parse_ast};

/// Error type for combined parse-and-emit operations.
///
/// Distinguishes between errors that occurred during parsing (chumsky-level
/// syntax errors) and errors that occurred during IR emission (e.g., undefined
/// SSA values or blocks).
#[derive(Debug, Clone)]
#[must_use]
pub enum ChumskyError {
    /// One or more syntax errors from the chumsky parser.
    Parse(Vec<ParseError>),
    /// An error during IR emission from a successfully parsed AST.
    Emit(EmitError),
}

impl std::fmt::Display for ChumskyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ChumskyError::Parse(errors) => {
                for (i, e) in errors.iter().enumerate() {
                    if i > 0 {
                        write!(f, "; ")?;
                    }
                    write!(f, "{e}")?;
                }
                Ok(())
            }
            ChumskyError::Emit(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for ChumskyError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ChumskyError::Emit(e) => Some(e),
            ChumskyError::Parse(_) => None,
        }
    }
}

impl From<Vec<ParseError>> for ChumskyError {
    fn from(errors: Vec<ParseError>) -> Self {
        ChumskyError::Parse(errors)
    }
}

impl From<EmitError> for ChumskyError {
    fn from(error: EmitError) -> Self {
        ChumskyError::Emit(error)
    }
}

impl From<kirin_ir::FinalizeError> for ChumskyError {
    fn from(error: kirin_ir::FinalizeError) -> Self {
        ChumskyError::Emit(error.into())
    }
}

/// A dialect that can parse text and emit IR in one step.
///
/// This replaces the old `HasParserEmitIR` + `HasDialectEmitIR` witness traits.
/// Downstream developers implement this trait to plug into `ParseStatementText`
/// and `ParseProgramText` without needing `#[derive(HasParser)]`.
///
/// # Three implementation paths
///
/// 1. **Derive**: `#[derive(HasParser)]` generates this automatically.
/// 2. **Marker**: Implement `SimpleParseEmit` for non-recursive dialects
///    (no `Block`/`CFG` fields) to get a blanket impl for free.
/// 3. **Manual**: Implement directly for full control over parse+emit.
///
/// # Decision table
///
/// | Dialect characteristics                  | Recommended path          |
/// |------------------------------------------|--------------------------|
/// | Has `Block`, `CFG`, or `DiGraph` fields | `#[derive(HasParser)]`  |
/// | No `Block`/`CFG`/`DiGraph`, no recursion | `impl SimpleParseEmit` |
/// | Custom parse logic or non-standard emit  | `impl ParseEmit` manually |
pub trait ParseEmit<L: Dialect = Self>: Dialect {
    /// Parse input text and emit a single IR statement.
    fn parse_and_emit(input: &str, ctx: &mut EmitContext<'_, L>)
    -> Result<Statement, ChumskyError>;

    /// Parse a statement the program reader already lexed with the rest of
    /// the program, and emit it. The derive and the [`SimpleParseEmit`]
    /// blanket impl reuse those tokens. This default lexes the statement's
    /// text again with [`parse_and_emit`](Self::parse_and_emit), so a manual
    /// implementation keeps working unchanged.
    #[doc(hidden)]
    fn parse_and_emit_lexed(
        input: crate::__private::LexedInput<'_>,
        ctx: &mut EmitContext<'_, L>,
    ) -> Result<Statement, ChumskyError> {
        Self::parse_and_emit(input.text(), ctx)
    }
}

/// Marker trait for dialects whose `HasParser::Output` directly implements `EmitIR`.
///
/// Provides a blanket `ParseEmit` impl. Works for dialects that satisfy the
/// `for<'t> <L as HasParser<'t>>::Output: EmitIR<L>` bound. For dialects
/// using `#[derive(HasParser)]`, prefer the derive-generated `ParseEmit` impl
/// (path 1) which handles this automatically.
pub trait SimpleParseEmit: Dialect {}

impl<L> ParseEmit<L> for L
where
    L: SimpleParseEmit,
    for<'t> L: HasParser<'t>,
    for<'t> <L as HasParser<'t>>::Output: EmitIR<L, Output = Statement>,
{
    fn parse_and_emit(
        input: &str,
        ctx: &mut EmitContext<'_, L>,
    ) -> Result<Statement, ChumskyError> {
        let ast = parse_ast::<L>(input)?;
        ast.emit(ctx).map_err(ChumskyError::Emit)
    }

    fn parse_and_emit_lexed(
        input: crate::__private::LexedInput<'_>,
        ctx: &mut EmitContext<'_, L>,
    ) -> Result<Statement, ChumskyError> {
        let ast = input.parse_ast::<L>()?;
        ast.emit(ctx).map_err(ChumskyError::Emit)
    }
}
