//! `Inference`: infers the signatures of a program's functions, callees
//! first.

use std::borrow::Borrow;
use std::collections::HashMap;

use kirin_ir::{
    CompileStage, Dialect, Function, GetInfo, HasCallableBody, HasValueFields, Program, StageInfo,
    Symbol,
};

use crate::{
    BoolStaticCon, FunctionSig, FunctionTyping, HasTypeSig, IndexSort, InferError, Inferred,
    SigContext, SigError, StaticSig, Statics, Theory, TypeExpr,
};

/// Infers the signatures of the functions of one stage of a program. It
/// borrows the program and owns its storage: the [`Statics`] that every type
/// and signature is a term in.
///
/// A function's callees are inferred first, on demand, and every function
/// is inferred once. Recursion is not supported.
pub struct Inference<'p, L: Dialect, S: IndexSort, C, T> {
    program: &'p Program<StageInfo<L>>,
    stage: CompileStage,
    theory: T,
    statics: Statics<S, C>,
    /// The signatures inferred so far, which calls read through
    /// [`SigContext`].
    signatures: HashMap<Function, FunctionSig<S>>,
    inferred: HashMap<Function, Inferred>,
    /// The functions being inferred, outermost first, to report recursion.
    in_progress: Vec<Function>,
}

impl<'p, L, S, C, T> Inference<'p, L, S, C, T>
where
    L: Dialect + HasTypeSig<S, C> + HasValueFields + HasCallableBody,
    L::Type: Borrow<TypeExpr<S, C>>,
    S: IndexSort,
    C: StaticSig<S> + From<BoolStaticCon<S>>,
    T: Theory<S, C>,
{
    /// Inference over the functions of `stage` in `program`, deciding
    /// constraints with `theory`.
    pub fn new(program: &'p Program<StageInfo<L>>, stage: CompileStage, theory: T) -> Self {
        Self {
            program,
            stage,
            theory,
            statics: Statics::default(),
            signatures: HashMap::new(),
            inferred: HashMap::new(),
            in_progress: Vec::new(),
        }
    }

    /// Infers the signature of `function`, a function with callers.
    pub fn infer(&mut self, function: Function) -> Result<&FunctionSig<S>, InferError<S>> {
        self.infer_as(function, false)
    }

    /// Infers the signature of the entry function `function`: its
    /// parameters' indices are `Runtime`, since no caller chooses them, and
    /// anything it leaves open is `EntryOpen`.
    pub fn infer_entry(&mut self, function: Function) -> Result<&FunctionSig<S>, InferError<S>> {
        self.infer_as(function, true)
    }

    /// The signature of `function`, if it was inferred.
    pub fn signature(&self, function: Function) -> Option<&FunctionSig<S>> {
        self.signatures.get(&function)
    }

    /// What inference found for `function`, besides its signature, if it
    /// was inferred.
    pub fn inferred(&self, function: Function) -> Option<&Inferred> {
        self.inferred.get(&function)
    }

    /// The statics that the signatures and typings are terms in.
    pub fn statics(&self) -> &Statics<S, C> {
        &self.statics
    }

    /// Infers `function` unless it was inferred already, by either entry
    /// point.
    fn infer_as(
        &mut self,
        function: Function,
        runtime: bool,
    ) -> Result<&FunctionSig<S>, InferError<S>> {
        if !self.signatures.contains_key(&function) {
            self.in_progress.push(function);
            let inferred = self.infer_new(function, runtime);
            self.in_progress.pop();
            let (sig, inferred) = inferred?;
            self.signatures.insert(function, sig);
            self.inferred.insert(function, inferred);
        }
        Ok(&self.signatures[&function])
    }

    /// Elaborates, simplifies and generalizes `function`, then checks that
    /// it uses its open unknowns.
    fn infer_new(
        &mut self,
        function: Function,
        runtime: bool,
    ) -> Result<(FunctionSig<S>, Inferred), InferError<S>> {
        let program = self.program;
        let specialization = program
            .unique_live_specialization::<L>(function, self.stage)
            .map_err(|source| InferError::Definition { function, source })?;
        let stage = program
            .stage(self.stage)
            .expect("the stage holds the specialization");
        let definition = *specialization.expect_info(stage).definition();
        let resolve = |symbol: Symbol| program.resolve_function(stage, symbol);

        // Elaboration identifies any callee's that haven't yet had their type
        // inferred. Here, we elaborate `definition` until there are no
        // un-inferred callees left.
        let typing = loop {
            let elaborated = FunctionTyping::elaborate(
                &mut SigContext::new(&mut self.statics, &self.signatures, &resolve),
                stage,
                definition,
                runtime,
            );
            // Recursively infer any callee's encountered.
            match elaborated {
                Err(InferError::Signature {
                    source: SigError::MissingCallee(callee),
                    ..
                }) => {
                    if let Some(first) = self.in_progress.iter().position(|&f| f == callee) {
                        return Err(InferError::Recursive {
                            cycle: self.in_progress[first..].to_vec(),
                        });
                    }
                    self.infer(callee)?;
                }
                elaborated => break elaborated?,
            }
        };

        let simplified = typing.simplify(&mut self.statics, &self.theory)?;
        let sig = typing.generalize(&simplified, &mut self.statics)?;
        typing.check_used(stage, &simplified, &mut self.statics)?;
        Ok((sig, Inferred { typing, simplified }))
    }
}
