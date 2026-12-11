use kirin_arith::{Arith, ArithType};
use kirin_cf::ControlFlow;
use kirin_function::Return;
use kirin_ir::{CFG, Dialect, Signature};

/// Test language: Function + Arith + ControlFlow + Return.
/// Used for arith program roundtrips and as bare (no-namespace) language.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect)]
#[cfg_attr(feature = "parser", derive(kirin_chumsky::HasParser))]
#[cfg_attr(feature = "pretty", derive(kirin_derive_chumsky::PrettyPrint))]
#[kirin(builders, type = ArithType, crate = kirin_ir)]
#[cfg_attr(feature = "parser", chumsky(crate = kirin_chumsky))]
#[cfg_attr(feature = "pretty", pretty(crate = kirin_prettyless))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ArithFunctionLanguage {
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
    Return(Return<ArithType>),
}

/// How analyses and passes recognize this language's calls and returns.
impl kirin_function::inline::FunctionOps<ArithType> for ArithFunctionLanguage {
    /// Always `None`: this language has no call statement.
    fn as_call(&self) -> Option<&kirin_function::Call<ArithType>> {
        None
    }

    fn as_return(&self) -> Option<&Return<ArithType>> {
        match self {
            ArithFunctionLanguage::Return(ret) => Some(ret),
            _ => None,
        }
    }
}

// Manual interpreter impls: the inline `Function` variant keeps this enum off
// the `#[derive(Interpretable)]` wraps-delegation path, so the delegation is
// written out by hand.
#[cfg(feature = "interpreter")]
mod interpreter {
    use kirin_interpreter::dialect::{
        ClassicLiveness, ClassicLivenessInterp, DemandInterp, DenseBackwardEffect, Interpretable,
        SparseBackwardEffect, StrongDemand,
    };
    use kirin_ir::HasBottom;

    use super::ArithFunctionLanguage;

    /// Backward demand: `Function` defines a body and is inert for demand;
    /// the wrapped dialects delegate to their own backward rules.
    impl<I> Interpretable<I, StrongDemand> for ArithFunctionLanguage
    where
        I: DemandInterp,
        I::Value: HasBottom + PartialEq,
    {
        fn interpret(&self, interp: &mut I) -> Result<I::Effect, I::Error> {
            match self {
                ArithFunctionLanguage::Function { .. } => Ok(SparseBackwardEffect::Next),
                ArithFunctionLanguage::Arith(op) => op.interpret(interp),
                ArithFunctionLanguage::ControlFlow(op) => op.interpret(interp),
                ArithFunctionLanguage::Return(op) => op.interpret(interp),
            }
        }
    }

    /// Classic per-point liveness: `Function` has no SSA operands (inert);
    /// the wrapped dialects delegate to their own dense rules.
    impl<I> Interpretable<I, ClassicLiveness> for ArithFunctionLanguage
    where
        I: ClassicLivenessInterp,
    {
        fn interpret(&self, interp: &mut I) -> Result<I::Effect, I::Error> {
            match self {
                ArithFunctionLanguage::Function { .. } => Ok(DenseBackwardEffect::Next),
                ArithFunctionLanguage::Arith(op) => op.interpret(interp),
                ArithFunctionLanguage::ControlFlow(op) => op.interpret(interp),
                ArithFunctionLanguage::Return(op) => op.interpret(interp),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kirin_ir::{Block, BranchOp, Id, SSAValue, Successor, TestSSAValue};

    /// The derive-generated `BranchOp` forwards a `#[wraps]` variant to the
    /// wrapped dialect's hand-written implementation.
    #[test]
    fn branch_op_forwards_through_wrapped_control_flow() {
        let args: Vec<SSAValue> = vec![TestSSAValue(1).into(), TestSSAValue(2).into()];
        let mut op = ArithFunctionLanguage::ControlFlow(ControlFlow::Branch {
            target: Successor::from_block(Block::from(Id::from(TestSSAValue(10)))),
            args: args.clone(),
        });
        assert_eq!(op.successor_operands(0), Some(args.as_slice()));
        assert_eq!(op.successor_operands(1), None);

        op.successor_operands_mut(0).unwrap().pop();
        assert_eq!(op.successor_operands(0), Some(&args[..1]));
    }
}
