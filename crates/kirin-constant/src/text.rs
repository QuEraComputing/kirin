use kirin::parsers::ast;
use kirin::parsers::chumsky::prelude::*;
use kirin::parsers::{Bodies, HasDialectEmitIR, HasParserEmitIR, HasRegions, OpenBody};
use kirin::prelude::{
    BoxedParser, ChumskyError, CompileTimeValue, Dialect, EmitContext, EmitError, EmitIR,
    HasDialectParser, HasParser, ParseEmit, PrettyPrint, Statement, Token, TokenInput, Typeof,
    parse_ast, ssa_name,
};

use crate::Constant;

#[derive(Debug, Clone, PartialEq)]
#[doc(hidden)]
pub struct ConstantAst<'t, ValueOutput, Ty> {
    value: ValueOutput,
    result: ast::ResultValue<'t, Ty>,
}

impl<ValueOutput, Ty> HasRegions for ConstantAst<'_, ValueOutput, Ty> {
    fn regions(&self, _regions: &mut Vec<ast::Region>) {}
}

impl<'t, T, Ty> Constant<T, Ty>
where
    T: CompileTimeValue + Typeof<Ty> + PrettyPrint + HasParser<'t> + 't,
    Ty: CompileTimeValue + HasParser<'t, Output = Ty> + 't,
{
    fn text_parser<I: TokenInput<'t>>(
        namespace: &[&'static str],
    ) -> BoxedParser<'t, I, ConstantAst<'t, T::Output, Ty>> {
        let mut keyword = just(Token::Identifier("constant")).ignored().boxed();
        for &part in namespace.iter().rev() {
            keyword = just(Token::Identifier(part))
                .ignore_then(just(Token::Dot))
                .ignore_then(keyword)
                .boxed();
        }
        ssa_name()
            .then_ignore(just(Token::Equal))
            .then_ignore(keyword)
            .then(T::parser())
            .then(just(Token::Arrow).ignore_then(Ty::parser()).or_not())
            .map(|((name, value), ty)| ConstantAst {
                value,
                result: ast::ResultValue {
                    name,
                    ty,
                    result_index: 0,
                },
            })
            .boxed()
    }

    fn emit_constant<L: Dialect<Type = Ty>>(
        output: &ConstantAst<'t, T::Output, Ty>,
        ctx: &mut EmitContext<'_, L>,
    ) -> Result<Self, EmitError>
    where
        T::Output: EmitIR<L, Output = T>,
        Ty: EmitIR<L, Output = Ty>,
    {
        let value = output.value.emit(ctx)?;
        let (value, ty) = if let Some(annotation) = &output.result.ty {
            let annotation = annotation.emit(ctx)?;
            match value.resolve_annotation(&annotation) {
                Ok(resolved) => (resolved, annotation),
                Err(value) => {
                    return Err(EmitError::Custom(format!(
                        "constant %{} has type {}, incompatible with annotation {}",
                        output.result.name.value,
                        value.type_of(),
                        annotation,
                    )));
                }
            }
        } else {
            let ty = value.type_of();
            (value, ty)
        };
        let result = output.result.emit_with_type(ctx, Some(ty))?;
        Ok(Self {
            value,
            result,
            marker: std::marker::PhantomData,
        })
    }
}

impl<'t, T, Ty> HasDialectParser<'t> for Constant<T, Ty>
where
    T: CompileTimeValue + Typeof<Ty> + PrettyPrint + HasParser<'t> + 't,
    Ty: CompileTimeValue + HasParser<'t, Output = Ty> + 't,
{
    type Output = ConstantAst<'t, T::Output, Ty>;

    fn namespaced_parser<I: TokenInput<'t>>(
        namespace: &[&'static str],
    ) -> BoxedParser<'t, I, Self::Output> {
        Self::text_parser(namespace)
    }
}

impl<'t, T, Ty, L> HasDialectEmitIR<'t, L> for Constant<T, Ty>
where
    T: CompileTimeValue + Typeof<Ty> + PrettyPrint + HasParser<'t> + 't,
    Ty: CompileTimeValue + HasParser<'t, Output = Ty> + EmitIR<L, Output = Ty> + 't,
    T::Output: EmitIR<L, Output = T>,
    L: Dialect<Type = Ty>,
{
    fn open_body(
        _output: &Self::Output,
        _index: usize,
        _ctx: &mut EmitContext<'_, L>,
    ) -> Result<Option<OpenBody<L>>, EmitError> {
        Ok(None)
    }

    fn emit_output(
        output: &Self::Output,
        ctx: &mut EmitContext<'_, L>,
        _bodies: &mut Bodies,
    ) -> Result<Self, EmitError> {
        Self::emit_constant(output, ctx)
    }
}

impl<'t, T, Ty> HasParser<'t> for Constant<T, Ty>
where
    T: CompileTimeValue + Typeof<Ty> + PrettyPrint + HasParser<'t> + 't,
    Ty: CompileTimeValue + HasParser<'t, Output = Ty> + 't,
{
    type Output = ConstantAst<'t, T::Output, Ty>;

    fn parser<I: TokenInput<'t>>() -> BoxedParser<'t, I, Self::Output> {
        Self::text_parser(&[])
    }
}

impl<'t, T, Ty> HasParserEmitIR<'t> for Constant<T, Ty>
where
    T: CompileTimeValue + Typeof<Ty> + PrettyPrint + HasParser<'t> + 't,
    Ty: CompileTimeValue + HasParser<'t, Output = Ty> + EmitIR<Self, Output = Ty> + 't,
    T::Output: EmitIR<Self, Output = T>,
{
    fn open_body(
        _output: &Self::Output,
        _index: usize,
        _ctx: &mut EmitContext<'_, Self>,
    ) -> Result<Option<OpenBody<Self>>, EmitError> {
        Ok(None)
    }

    fn emit_statement(
        output: &Self::Output,
        ctx: &mut EmitContext<'_, Self>,
        _bodies: &mut Bodies,
    ) -> Result<Statement, EmitError> {
        let definition = Self::emit_constant(output, ctx)?;
        Ok(ctx.stage.statement().definition(definition).new())
    }
}

impl<T, Ty> ParseEmit for Constant<T, Ty>
where
    T: CompileTimeValue + Typeof<Ty> + PrettyPrint,
    Ty: CompileTimeValue,
    for<'t> Self: HasParserEmitIR<'t>,
{
    fn parse_and_emit(
        input: &str,
        ctx: &mut EmitContext<'_, Self>,
    ) -> Result<Statement, ChumskyError> {
        let output = parse_ast::<Self>(input)?;
        Self::emit_parsed(&output, ctx).map_err(Into::into)
    }
}
