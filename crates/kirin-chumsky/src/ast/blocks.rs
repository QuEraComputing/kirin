use kirin_ir::{Dialect, Id};

use super::{Region, Spanned};
use crate::traits::{EmitContext, EmitError, EmitIR, OpenBody};

/// A block label.
///
/// Represents syntax like: `^bb0`
#[derive(Debug, Clone, PartialEq)]
pub struct BlockLabel<'src> {
    /// The name of the block (without the `^` prefix).
    pub name: Spanned<&'src str>,
}

/// A block argument.
///
/// Represents syntax like: `%arg: i32`
///
/// The `TypeOutput` parameter is the parsed type representation, typically
/// `<L::Type as HasParser<'t>>::Output`.
#[derive(Debug, Clone, PartialEq)]
pub struct BlockArgument<'src, TypeOutput> {
    /// The name of the argument (without the `%` prefix).
    pub name: Spanned<&'src str>,
    /// The type of the argument.
    pub ty: Spanned<TypeOutput>,
}

/// A block header containing the label and arguments.
///
/// Represents syntax like: `^bb0(%arg0: i32, %arg1: f64)`
///
/// The `TypeOutput` parameter is the parsed type representation, typically
/// `<L::Type as HasParser<'t>>::Output`.
#[derive(Debug, Clone, PartialEq)]
pub struct BlockHeader<'src, TypeOutput> {
    /// The block label.
    pub label: BlockLabel<'src>,
    /// The block arguments.
    pub arguments: Vec<Spanned<BlockArgument<'src, TypeOutput>>>,
}

/// A basic block: a label, arguments, and its statements as a [`Region`].
///
/// Represents the untagged block syntax:
/// ```ignore
/// ^bb0(%arg: i32) {
///     %x = add %arg, %arg;
///     return %x;
/// }
/// ```
///
/// This covers both roles the untagged form plays: a CFG's member block,
/// where the enclosing `cfg { .. }` supplies the discriminator, and a
/// standalone `Block` body, which the parser and printer tag with `block`.
///
/// Fields are flat so a format can project the pieces to different places.
#[derive(Debug, Clone, PartialEq)]
pub struct Block<'src, TypeOutput> {
    /// The block label name (without `^` prefix). `None` in projection mode.
    pub label: Option<Spanned<&'src str>>,
    /// The block arguments.
    pub arguments: Vec<Spanned<BlockArgument<'src, TypeOutput>>>,
    /// The block's statements, parsed after the statement that owns it.
    pub body: Region,
}

/// A CFG containing multiple blocks.
///
/// Represents syntax like:
/// ```ignore
/// cfg {
///     ^entry(%arg: i32) { ... };
///     ^bb1() { ... };
/// }
/// ```
///
/// The `cfg` discriminator belongs to the whole container; the member blocks
/// stay untagged. Block headers are parsed with the CFG; each block's
/// statements are a [`Region`].
#[derive(Debug, Clone, PartialEq)]
pub struct CFG<'src, TypeOutput> {
    /// The blocks in the CFG.
    pub blocks: Vec<Spanned<Block<'src, TypeOutput>>>,
}

/// Implementation of EmitIR for BlockLabel AST nodes.
///
/// This looks up the block by name and returns it as a Successor.
/// The block must have been previously registered in the emit context.
impl<'src, IR> EmitIR<IR> for BlockLabel<'src>
where
    IR: Dialect,
{
    type Output = kirin_ir::Successor;

    fn emit(&self, ctx: &mut EmitContext<'_, IR>) -> Result<Self::Output, EmitError> {
        let block = ctx
            .lookup_block(self.name.value)
            .ok_or_else(|| EmitError::UndefinedBlock(self.name.value.to_string()))?;
        Ok(kirin_ir::Successor::from_block(block))
    }
}

impl<'src, TypeOutput> Block<'src, TypeOutput> {
    fn label_name(&self) -> String {
        self.label
            .map(|l| l.value.to_string())
            .unwrap_or_else(|| "projected".to_string())
    }

    /// Emit the argument types, in order.
    fn arguments<IR>(
        &self,
        ctx: &mut EmitContext<'_, IR>,
    ) -> Result<Vec<(String, IR::Type)>, EmitError>
    where
        IR: Dialect,
        TypeOutput: EmitIR<IR, Output = IR::Type>,
    {
        self.arguments
            .iter()
            .map(|arg| {
                Ok((
                    arg.value.name.value.to_string(),
                    arg.value.ty.value.emit(ctx)?,
                ))
            })
            .collect()
    }

    /// Emit a standalone block's header in a scope of its own. Its
    /// statements see its arguments and the names defined before it.
    pub fn open<IR>(&self, ctx: &mut EmitContext<'_, IR>) -> Result<OpenBody<IR>, EmitError>
    where
        IR: Dialect,
        TypeOutput: EmitIR<IR, Output = IR::Type>,
    {
        let arguments = self.arguments(ctx)?;
        ctx.push_scope();
        let block = open_block(ctx, self.label_name(), &arguments)?;
        if let Some(label) = self.label {
            ctx.register_block(label.value.to_string(), block)?;
        }
        Ok(OpenBody::block(block, self.body))
    }
}

/// Create a block with its arguments and bind their names. The statements
/// are attached when the block closes.
pub(crate) fn open_block<IR: Dialect>(
    ctx: &mut EmitContext<'_, IR>,
    name: String,
    arguments: &[(String, IR::Type)],
) -> Result<kirin_ir::Block, EmitError> {
    let mut builder = ctx.stage.block().name(name);
    for (name, ty) in arguments {
        builder = builder.argument(ty.clone()).arg_name(name.clone());
    }
    let block = builder.new();
    let values: Vec<kirin_ir::SSAValue> = ctx
        .stage
        .block_arena()
        .get(block)
        .expect("block should exist")
        .arguments()
        .iter()
        .map(|arg| kirin_ir::SSAValue::from(Id::from(*arg)))
        .collect();
    for ((name, _), value) in arguments.iter().zip(values) {
        ctx.register_ssa(name.as_str(), value)?;
    }
    Ok(block)
}

impl<'src, TypeOutput> CFG<'src, TypeOutput> {
    /// Emit every block header. Blocks are registered first so a branch may
    /// name a later block; the CFG's blocks share one scope.
    pub fn open<IR>(&self, ctx: &mut EmitContext<'_, IR>) -> Result<OpenBody<IR>, EmitError>
    where
        IR: Dialect,
        TypeOutput: EmitIR<IR, Output = IR::Type>,
    {
        let members = self
            .blocks
            .iter()
            .map(|block| {
                Ok((
                    block.value.label_name(),
                    block.value.arguments(ctx)?,
                    block.value.body,
                ))
            })
            .collect::<Result<Vec<_>, EmitError>>()?;
        ctx.push_scope();
        let mut stubs = Vec::with_capacity(members.len());
        for (name, _, _) in &members {
            let stub = ctx.stage.block().name(name.clone()).new();
            ctx.register_block(name.clone(), stub)?;
            stubs.push(stub);
        }
        Ok(OpenBody::cfg(stubs, members))
    }
}
