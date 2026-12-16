use super::{Bodies, EmitContext, EmitError, HasDialectParser, OpenBody};

/// Emit a dialect's parsed statement in an enclosing language `L`.
///
/// `#[derive(HasParser)]` generates this implementation automatically. A dialect
/// with a handwritten parser implements it to compose inside `#[wraps]`.
///
/// Keep dialect-specific bounds on the implementation; a wrapped operation
/// may require type or attribute emission in `L`. A statement's bodies are
/// emitted by the caller between [`open_body`](Self::open_body) and
/// [`emit_output`](Self::emit_output), so no implementation recurses.
pub trait HasDialectEmitIR<'t, L: kirin_ir::Dialect>:
    HasDialectParser<'t> + kirin_ir::Dialect
{
    /// Emit the header of the `index`-th body of `output`, or return `None`
    /// once every body is open.
    fn open_body(
        output: &Self::Output,
        index: usize,
        ctx: &mut EmitContext<'_, L>,
    ) -> Result<Option<OpenBody<L>>, EmitError>;

    /// Build the statement from its operands and its finished bodies, in
    /// the order they were opened.
    fn emit_output(
        output: &Self::Output,
        ctx: &mut EmitContext<'_, L>,
        bodies: &mut Bodies,
    ) -> Result<Self, EmitError>;
}
