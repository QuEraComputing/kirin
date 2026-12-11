//! `Simplified`, `Residue`, and `FunctionTyping::simplify`, which
//! eliminates, classifies the index variables, then discharges.

use indexmap::IndexMap;
use kirin_ir::Statement;

use super::{discharge::Discharger, eliminate::Eliminator};
use crate::{
    BoolStaticCon, FunctionTyping, IndexKind, IndexSort, InferError, StaticSig, StaticTermId,
    StaticVarId, Statics, Theory,
};

/// What simplifying a [`FunctionTyping`](crate::FunctionTyping) finds:
/// what its constraints determine, and what they leave open. Nothing in it
/// is chosen; choosing is left to a resolve at a bracketed call.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Simplified {
    /// Each determined index variable with the term it equals, in binding
    /// order.
    pub bindings: IndexMap<StaticVarId, StaticTermId>,
    /// The unbound `Implicit` index variables, in `indices` order. Each becomes
    /// an implicit quantifier of the function's signature.
    pub open: Vec<StaticVarId>,
    /// The residue the caller must fulfill: propositions over the parameters'
    /// static indices or open `Implicit` indices, in program order.
    pub guards: Vec<Residue>,
    /// The residue to check at run time: propositions over runtime indices,
    /// in program order.
    pub checks: Vec<Residue>,
}

/// One leftover proposition, of sort `bool`, with the statement it comes
/// from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Residue {
    pub prop: StaticTermId,
    pub origin: Statement,
}

impl Simplified {
    /// `term` with the bindings applied.
    pub fn apply<S: IndexSort, C: Clone>(
        &self,
        statics: &mut Statics<S, C>,
        term: StaticTermId,
    ) -> StaticTermId {
        statics.substitute(term, &|var| self.bindings.get(&var).copied())
    }
}

impl FunctionTyping {
    /// Simplifies the typing's constraints with `theory`, in three steps:
    /// eliminate, classify, discharge.
    pub fn simplify<S, C>(
        &self,
        statics: &mut Statics<S, C>,
        theory: &dyn Theory<S, C>,
    ) -> Result<Simplified, InferError<S>>
    where
        S: IndexSort,
        C: StaticSig<S> + From<BoolStaticCon<S>>,
    {
        let mut simplified = Simplified::default();
        let consumed = Eliminator::run(self, &mut simplified, statics, theory);
        self.classify(&mut simplified, statics)?;
        Discharger::run(self, &mut simplified, &consumed, statics, theory)?;
        Ok(simplified)
    }

    /// Classifies the index variables after elimination, pushing the open
    /// ones onto `simplified.open` in `indices` order:
    /// - a bound index variable is *determined*;
    /// - an unbound `Determine` index is an `Undetermined` error;
    /// - an unbound `Implicit` index is *open*: it becomes an implicit
    ///   parameter of the function. In the entry function it is an
    ///   `EntryOpen` error instead, since no caller can choose it;
    /// - `Interface` and `Runtime` indices are never bound, and stay names.
    fn classify<S: IndexSort, C>(
        &self,
        simplified: &mut Simplified,
        statics: &Statics<S, C>,
    ) -> Result<(), InferError<S>> {
        for (&var, index) in &self.indices {
            if simplified.bindings.contains_key(&var) {
                continue;
            }
            match index.kind {
                IndexKind::Determine => {
                    return Err(InferError::Undetermined {
                        statement: index.origin,
                        shown: statics.var_name(var),
                    });
                }
                IndexKind::Implicit(_) if self.runtime => {
                    return Err(InferError::EntryOpen {
                        statement: index.origin,
                        shown: statics.var_name(var),
                    });
                }
                IndexKind::Implicit(_) => simplified.open.push(var),
                IndexKind::Interface | IndexKind::Runtime => {}
            }
        }
        Ok(())
    }
}
