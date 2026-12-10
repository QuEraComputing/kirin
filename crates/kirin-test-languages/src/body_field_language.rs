//! Test language whose body fields have the `Body` type.
//!
//! One `Function` variant takes a CFG, a Block, a DiGraph or an UnGraph body.
//! The `Region` variant holds a nested `Body` with the default `{body}` syntax.

use kirin_arith::{Arith, ArithType};
use kirin_function::{Call, Return};
use kirin_ir::{Body, Dialect, Signature};

#[derive(
    Debug, Clone, PartialEq, Dialect, kirin_chumsky::HasParser, kirin_derive_chumsky::PrettyPrint,
)]
#[kirin(builders, type = ArithType, crate = kirin_ir)]
#[chumsky(crate = kirin_chumsky)]
#[pretty(crate = kirin_prettyless)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum BodyFieldLanguage {
    /// A function whose body may be of any kind.
    #[chumsky(format = "fn {:name}{sig} {body:callable}")]
    Function {
        #[kirin(callable_body)]
        body: Body,
        sig: Signature<ArithType>,
    },
    /// A statement that owns a nested body of any kind.
    #[chumsky(format = "$region {body}")]
    Region { body: Body },
    #[wraps]
    Arith(Arith<ArithType>),
    #[wraps]
    Call(Call<ArithType>),
    #[wraps]
    Return(Return<ArithType>),
}

// `Function` and `Region` run as no-ops in place. A call enters a `Function`
// body through `callable_body`, so this impl needs no frame for the body.
#[cfg(feature = "interpreter")]
mod interpreter {
    use kirin_arith::{ArithValue, CheckedDiv, CheckedRem, interpreter::DivisionByZero};
    use kirin_interpreter::{
        BranchCondition, ForwardEval, Interpretable, SparseForwardEffect, SparseForwardInterp,
    };

    use super::BodyFieldLanguage;

    impl<I> Interpretable<I, ForwardEval> for BodyFieldLanguage
    where
        I: SparseForwardInterp,
        I::Value: std::ops::Add<Output = I::Value>
            + std::ops::Sub<Output = I::Value>
            + std::ops::Mul<Output = I::Value>
            + std::ops::Neg<Output = I::Value>
            + CheckedDiv
            + CheckedRem
            + BranchCondition
            + TryFrom<ArithValue>,
        I::Error: From<DivisionByZero> + From<<I::Value as TryFrom<ArithValue>>::Error>,
    {
        fn interpret(&self, interp: &mut I) -> Result<I::Effect, I::Error> {
            match self {
                BodyFieldLanguage::Function { .. } | BodyFieldLanguage::Region { .. } => {
                    Ok(SparseForwardEffect::Next)
                }
                BodyFieldLanguage::Arith(op) => op.interpret(interp),
                BodyFieldLanguage::Call(op) => op.interpret(interp),
                BodyFieldLanguage::Return(op) => op.interpret(interp),
            }
        }
    }
}
