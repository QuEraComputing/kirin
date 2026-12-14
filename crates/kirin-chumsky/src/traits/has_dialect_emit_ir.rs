use super::{EmitContext, EmitError, HasDialectParser, HasParser};

/// Emit a dialect's parsed statement in its enclosing language.
///
/// Keep dialect-specific bounds on this implementation. In particular a
/// wrapped operation may require type or attribute emission in L. Passing
/// recursion as a callback avoids asking the trait solver to prove that
/// the recursive output implements EmitIR at every nesting level.
pub trait HasDialectEmitIR<'t, L>: HasDialectParser<'t> + kirin_ir::Dialect
where
    L: kirin_ir::Dialect + HasParser<'t> + 't,
{
    fn emit_output<F>(
        output: &<Self as HasDialectParser<'t>>::Output<L>,
        ctx: &mut EmitContext<'_, L>,
        emit_language_output: &F,
    ) -> Result<Self, EmitError>
    where
        F: for<'ctx> Fn(
            &L::Output,
            &mut EmitContext<'ctx, L>,
        ) -> Result<kirin_ir::Statement, EmitError>;
}
