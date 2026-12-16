use kirin_ir::{Dialect, Statement};

use super::{Bodies, EmitContext, EmitError, HasParser, OpenBody};
use crate::ast::Parsed;

/// Emits IR from a language's parsed statements.
///
/// Public statement and program parsing APIs use this nominal witness trait
/// instead of requiring `for<'t> <L as HasParser<'t>>::Output: EmitIR<L>`.
/// A language describes one statement at a time; [`emit_parsed`] walks the
/// nesting with an explicit stack.
///
/// [`emit_parsed`]: HasParserEmitIR::emit_parsed
pub trait HasParserEmitIR<'t>: Dialect + HasParser<'t> {
    /// Emit the header of the `index`-th body of `output`, or return `None`
    /// once every body is open.
    fn open_body(
        output: &Self::Output,
        index: usize,
        ctx: &mut EmitContext<'_, Self>,
    ) -> Result<Option<OpenBody<Self>>, EmitError>;

    /// Emit `output` itself from its operands and finished bodies.
    fn emit_statement(
        output: &Self::Output,
        ctx: &mut EmitContext<'_, Self>,
        bodies: &mut Bodies,
    ) -> Result<Statement, EmitError>;

    /// Emit a parsed statement and everything nested in it.
    fn emit_parsed(
        parsed: &Parsed<'t, Self::Output>,
        ctx: &mut EmitContext<'_, Self>,
    ) -> Result<Statement, EmitError> {
        super::emit_parsed::emit_parsed::<Self>(parsed, ctx)
    }
}
