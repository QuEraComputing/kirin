use chumsky::span::SimpleSpan;
use kirin_ir::Dialect;

use super::Spanned;
use crate::traits::{EmitContext, EmitError, EmitIR};

/// An SSA value reference with optional type annotation.
///
/// Represents syntax like:
/// - `%value` (without type)
/// - `%value: type` (with type)
///
/// The `TypeOutput` parameter is the parsed type representation, typically
/// `<L::Type as HasParser<'t>>::Output`.
#[derive(Debug, Clone, PartialEq)]
pub struct SSAValue<'src, TypeOutput> {
    /// The name of the SSA value (without the `%` prefix).
    pub name: Spanned<&'src str>,
    /// The optional type annotation.
    pub ty: Option<TypeOutput>,
}

/// A result value (left-hand side of an SSA assignment).
///
/// Represents syntax like: `%result` in `%result = add %a, %b`
///
/// The `TypeOutput` parameter is the parsed type representation, typically
/// `<L::Type as HasParser<'t>>::Output`.
#[derive(Debug, Clone, PartialEq)]
pub struct ResultValue<'src, TypeOutput> {
    /// The name of the result value (without the `%` prefix).
    pub name: Spanned<&'src str>,
    /// The optional type annotation (often inferred).
    pub ty: Option<TypeOutput>,
}

/// The type portion of an SSA value annotation.
///
/// Used when the type is specified separately from the SSA value name,
/// for example in `add %a, %b -> bool` where `bool` is the result type.
///
/// The `TypeOutput` parameter is the parsed type representation, typically
/// `<L::Type as HasParser<'t>>::Output`.
#[derive(Debug, Clone, PartialEq)]
pub struct TypeofSSAValue<TypeOutput> {
    /// The type value.
    pub ty: TypeOutput,
    /// The span of the type in the source.
    pub span: SimpleSpan,
}

/// The name portion of an SSA value.
///
/// Used when only the name is needed, not the full SSA value with type.
#[derive(Debug, Clone, PartialEq)]
pub struct NameofSSAValue<'src> {
    /// The name of the SSA value (without the `%` prefix).
    pub name: &'src str,
    /// The span of the name in the source.
    pub span: SimpleSpan,
}

/// Implementation of EmitIR for SSAValue AST nodes.
///
/// Looks up the SSA value by name. In relaxed dominance mode (graph bodies),
/// creates a forward-reference placeholder if the name is not yet defined.
impl<'src, TypeOutput, IR> EmitIR<IR> for SSAValue<'src, TypeOutput>
where
    IR: Dialect,
{
    type Output = kirin_ir::SSAValue;

    fn emit(&self, ctx: &mut EmitContext<'_, IR>) -> Result<Self::Output, EmitError> {
        ctx.resolve_ssa(self.name.value)
    }
}

/// Implementation of EmitIR for ResultValue AST nodes.
///
/// If a pending forward-reference placeholder exists for this name (created by
/// `SSAValue::emit` in relaxed dominance mode), claims it — updating its type
/// in place. Otherwise creates a new SSA value; a name already defined in the
/// current scope, including an earlier result of the same statement, is an
/// [`EmitError::DuplicateSSA`].
///
/// The SSA is a [`statement_result`](kirin_ir::BuilderStageInfo::statement_result)
/// placeholder, bound to its statement when the statement builder runs.
impl<'src, TypeOutput, IR> EmitIR<IR> for ResultValue<'src, TypeOutput>
where
    IR: Dialect,
    TypeOutput: EmitIR<IR, Output = IR::Type>,
{
    type Output = kirin_ir::ResultValue;

    fn emit(&self, ctx: &mut EmitContext<'_, IR>) -> Result<Self::Output, EmitError> {
        // Convert the parsed type to Dialect::Type via EmitIR, or None if no type annotation
        let ty: Option<IR::Type> = self.ty.as_ref().map(|t| t.emit(ctx)).transpose()?;
        self.emit_with_type(ctx, ty)
    }
}

impl<TypeOutput> ResultValue<'_, TypeOutput> {
    /// Bind this result with a type already resolved by the operation.
    pub fn emit_with_type<IR: Dialect>(
        &self,
        ctx: &mut EmitContext<'_, IR>,
        ty: Option<IR::Type>,
    ) -> Result<kirin_ir::ResultValue, EmitError> {
        // A forward reference recorded in this scope is defined here. Any
        // other existing value (an earlier result of this statement, or an
        // outer definition) is not reused: registering the name below reports
        // a duplicate in the same scope. The forward reference is a value
        // this session created, so it may hold the placeholder kind.
        if let Some(existing) = ctx.take_forward_reference(self.name.value) {
            if let Some(ty) = ty
                && let Some(info) = ctx.stage.new_ssa_mut(existing)
            {
                info.set_ty(ty);
            }
            return Ok(existing.into());
        }

        // Create a new result with the parsed name and type. Without a type
        // annotation the type stays unset (resolved later or caught by finalize).
        let ssa: kirin_ir::SSAValue = ctx
            .stage
            .statement_result()
            .name(self.name.value)
            .maybe_ty(ty)
            .new()
            .into();

        // Register the SSA in the symbol table for later reference
        ctx.register_ssa(self.name.value.to_string(), ssa)?;

        Ok(ssa.into())
    }
}
