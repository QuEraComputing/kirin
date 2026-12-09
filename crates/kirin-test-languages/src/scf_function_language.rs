use kirin_arith::{Arith, ArithType};
use kirin_cf::ControlFlow;
use kirin_function::Return;
use kirin_ir::{CFG, Dialect, Signature};
use kirin_scf::StructuredControlFlow;

/// Test language: Function + Arith + ControlFlow + StructuredControlFlow +
/// Return. Used where a statement nested in a function body owns blocks of
/// its own, such as `scf.if`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect)]
#[cfg_attr(feature = "parser", derive(kirin_chumsky::HasParser))]
#[cfg_attr(feature = "pretty", derive(kirin_derive_chumsky::PrettyPrint))]
#[kirin(builders, type = ArithType, crate = kirin_ir)]
#[cfg_attr(feature = "parser", chumsky(crate = kirin_chumsky))]
#[cfg_attr(feature = "pretty", pretty(crate = kirin_prettyless))]
pub enum ScfFunctionLanguage {
    #[cfg_attr(
        any(feature = "parser", feature = "pretty"),
        chumsky(format = "fn {:name}{sig} {body:callable}")
    )]
    Function {
        #[kirin(callable_body)]
        body: CFG,
        sig: Signature<ArithType>,
    },
    #[wraps]
    Arith(Arith<ArithType>),
    #[wraps]
    ControlFlow(ControlFlow<ArithType>),
    #[wraps]
    Scf(StructuredControlFlow<ArithType>),
    #[wraps]
    Return(Return<ArithType>),
}

/// How analyses and passes recognize this language's calls and returns.
impl kirin_function::inline::FunctionOps<ArithType> for ScfFunctionLanguage {
    /// Always `None`: this language has no call statement.
    fn as_call(&self) -> Option<&kirin_function::Call<ArithType>> {
        None
    }

    fn as_return(&self) -> Option<&Return<ArithType>> {
        match self {
            ScfFunctionLanguage::Return(ret) => Some(ret),
            _ => None,
        }
    }
}

// Manual interpreter impl: the inline `Function` variant keeps this enum off
// the `#[derive(Interpretable)]` wraps-delegation path, so the delegation is
// written out by hand.
#[cfg(feature = "interpreter")]
mod interpreter {
    use kirin_interpreter::dialect::{
        DemandInterp, Interpretable, SparseBackwardEffect, StrongDemand,
    };
    use kirin_ir::HasBottom;

    use super::ScfFunctionLanguage;

    /// Backward demand: `Function` defines a body and is inert for demand;
    /// the wrapped dialects delegate to their own backward rules.
    impl<I> Interpretable<I, StrongDemand> for ScfFunctionLanguage
    where
        I: DemandInterp,
        I::Value: HasBottom + PartialEq,
    {
        fn interpret(&self, interp: &mut I) -> Result<I::Effect, I::Error> {
            match self {
                ScfFunctionLanguage::Function { .. } => Ok(SparseBackwardEffect::Next),
                ScfFunctionLanguage::Arith(op) => op.interpret(interp),
                ScfFunctionLanguage::ControlFlow(op) => op.interpret(interp),
                ScfFunctionLanguage::Scf(op) => op.interpret(interp),
                ScfFunctionLanguage::Return(op) => op.interpret(interp),
            }
        }
    }
}
