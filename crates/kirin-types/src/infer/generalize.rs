//! `FunctionTyping::generalize`: the function's signature, from its typing
//! and what simplification found.

use crate::{
    FunctionSig, FunctionTyping, Implicit, IndexKind, IndexRole, InferError, Simplified, StaticSig,
    StaticTermId, StaticVarId, Statics, TypeSig,
};

impl FunctionTyping {
    /// The function's signature: its parameters' and results' types and its
    /// guards, closed over its quantifiers. The quantifiers are, in order:
    /// - the index variables the parameters name, in the order they first
    ///   name them;
    /// - the open index variables, in statement order. These are
    ///   implicit quantifiers.
    ///
    /// Callers and [`FunctionSig::realized_args`] rely on this order to line
    /// up the implicit arguments.
    pub fn generalize<S, C>(
        &self,
        simplified: &Simplified,
        statics: &mut Statics<S, C>,
    ) -> Result<FunctionSig<S>, InferError<S>>
    where
        S: IndexKind,
        C: StaticSig<S>,
    {
        // elaboration enters the parameters' index variables first, so they
        // come first in `indices`, in the order the parameters name them
        let mut vars: Vec<StaticVarId> = Vec::new();
        for (&var, index) in &self.indices {
            if matches!(index.role, IndexRole::Interface | IndexRole::Runtime) {
                vars.push(var);
            }
        }
        let first_open = vars.len();
        vars.extend(&simplified.open);

        // Every index variable is now bound or a quantifier, so a closed
        // term has no free variables left;
        let close = |statics: &mut Statics<S, C>, term: StaticTermId| {
            let closed = statics.close(term, &vars);
            debug_assert!(
                statics.free_vars(closed).is_empty(),
                "a generalized signature mentions a free index variable"
            );
            closed
        };

        // Close the parameters, results and guards under the quantifiers
        let mut args = Vec::new();
        for &param in &self.params {
            args.push(close(statics, param));
        }
        let mut results = Vec::new();
        for &ret in &self.returns {
            let ret = simplified.apply(statics, ret);
            results.push(close(statics, ret));
        }
        let mut guards = Vec::new();
        for guard in &simplified.guards {
            guards.push(close(statics, guard.prop));
        }

        // The open index variables now become implicit in the function signature
        let mut implicit = Vec::new();
        for (i, var) in simplified.open.iter().enumerate() {
            let IndexRole::Implicit(ty) = self.indices[var].role else {
                unreachable!("classification leaves only `Implicit` index variables open");
            };
            let ty = simplified.apply(statics, ty);
            implicit.push(Implicit {
                quantifier: first_open + i,
                ty: close(statics, ty),
            });
        }

        let sig = TypeSig {
            quantifiers: vars.iter().map(|&var| statics.vars[var].kind).collect(),
            guards,
            args,
            existentials: Vec::new(),
            asserts: Vec::new(),
            results,
        };
        statics
            .check_sig(&sig)
            .map_err(|source| InferError::IllFormedSig {
                statement: self.function,
                source,
            })?;
        Ok(FunctionSig { sig, implicit })
    }
}
