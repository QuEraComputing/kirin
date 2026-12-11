use super::Simplified;
use crate::{
    Constraint, FunctionTyping, IndexKind, IndexSort, StaticSig, StaticTerm, StaticTermId,
    StaticVarId, Statics, Theory,
};

/// The equations elimination consumed, with the bindings applied. Each one
/// holds once the bindings are applied, since elimination chose a binding to
/// make it hold. Discharge will skip any equation that matches a consumed
/// equation, rather than asking the theory about it again.
#[derive(Debug, Default)]
pub(super) struct Consumed(Vec<(StaticTermId, StaticTermId)>);

impl Consumed {
    /// Whether `lhs = rhs`, with the bindings applied, matches a consumed
    /// equation, in either orientation.
    pub(super) fn contains<S: IndexSort, C: PartialEq>(
        &self,
        statics: &Statics<S, C>,
        lhs: StaticTermId,
        rhs: StaticTermId,
    ) -> bool {
        self.0.iter().any(|&(l, r)| {
            (statics.term_eq(l, lhs) && statics.term_eq(r, rhs))
                || (statics.term_eq(l, rhs) && statics.term_eq(r, lhs))
        })
    }
}

/// Computes the bindings of a [`Simplified`] from the equations of a
/// [`FunctionTyping`]: its [`Equal`](Constraint::Equal) constraints, and the
/// conjuncts of its [`Prove`](Constraint::Prove) constraints that are
/// equations.
pub(super) struct Eliminator<'t, 's> {
    typing: &'t FunctionTyping,
    /// Where the bindings go. No value mentions a key, so the bindings apply
    /// in one pass.
    simplified: &'s mut Simplified,
    /// The equations consumed so far, kept with the current bindings applied.
    consumed: Consumed,
}

impl<'t, 's> Eliminator<'t, 's> {
    /// Eliminates from the equations of `typing` until a pass over them
    /// binds nothing, filling `simplified`'s bindings. Returns the equations
    /// it consumed, which discharge skips.
    pub(super) fn run<S: IndexSort, C: StaticSig<S>>(
        typing: &'t FunctionTyping,
        simplified: &'s mut Simplified,
        statics: &mut Statics<S, C>,
        theory: &dyn Theory<S, C>,
    ) -> Consumed {
        let mut eliminator = Self {
            typing,
            simplified,
            consumed: Consumed::default(),
        };
        loop {
            let mut progress = false;
            for constraint in &typing.constraints {
                let equations = match *constraint {
                    Constraint::Equal { lhs, rhs, .. } => vec![(lhs, rhs)],
                    // An obligation's equation conjuncts determine like
                    // equations: the body owes them anyway, so binding an
                    // index so that they hold chooses nothing. They may only
                    // bind because the body is a single block, so every
                    // obligation is unconditional. The bindings are applied
                    // first, since they may turn an index into a conjunction,
                    // e.g. a `require`'s proposition.
                    Constraint::Prove { prop, .. } => {
                        let prop = eliminator.simplified.apply(statics, prop);
                        statics
                            .conjuncts(prop)
                            .into_iter()
                            .filter_map(|conjunct| statics.as_equation(conjunct))
                            .collect()
                    }
                    // A hypothesis is tested at run time, not chosen: binding
                    // from it would make the test pass by construction.
                    Constraint::Assume { .. } => continue,
                };
                for (lhs, rhs) in equations {
                    progress |= eliminator.equation(statics, theory, lhs, rhs);
                }
            }
            if !progress {
                return eliminator.consumed;
            }
        }
    }

    /// Prefer binding [`IndexKind::Determine`] index variables over other
    /// kinds, since simplification must bind them.
    /// Return `None` for index variables that are not bindable.
    fn prefer(&self, var: StaticVarId) -> Option<bool> {
        match self.typing.indices.get(&var)?.kind {
            IndexKind::Determine => Some(true),
            IndexKind::Implicit(_) => Some(false),
            IndexKind::Interface | IndexKind::Runtime => None,
        }
    }

    /// Returns if `this` is a bindable index variable that `other` does
    /// not mention.
    fn lone_index<S: IndexSort, C>(
        &self,
        statics: &Statics<S, C>,
        this: StaticTermId,
        other: StaticTermId,
    ) -> Option<(StaticVarId, bool)> {
        let &StaticTerm::Free(var) = &*statics.terms[this] else {
            return None;
        };
        if statics.mentions(other, var) {
            return None;
        }
        Some((var, self.prefer(var)?))
    }

    /// Tries to consume `lhs = rhs` after applying the current bindings,
    /// unless it was consumed already:
    ///  1. if the two sides are structurally equal, it holds already;
    ///  2. if one side is a lone index we declare a new binding
    ///  3. if the theory can solve for one of the index vars in `lhs`/`rhs`
    ///     then create a new binding with the solution
    ///
    /// Returns whether it bound an index.
    fn equation<S: IndexSort, C: StaticSig<S>>(
        &mut self,
        statics: &mut Statics<S, C>,
        theory: &dyn Theory<S, C>,
        lhs: StaticTermId,
        rhs: StaticTermId,
    ) -> bool {
        // Substitute the terms with the bindings and check for structural equality
        let lhs = self.simplified.apply(statics, lhs);
        let rhs = self.simplified.apply(statics, rhs);
        if self.consumed.contains(statics, lhs, rhs) {
            return false;
        }
        if statics.term_eq(lhs, rhs) {
            self.consumed.0.push((lhs, rhs));
            return false;
        }

        // An index variable standing alone on one side, which the other side
        // does not mention: `v = t` binds `v := t`.
        let binding = match (
            self.lone_index(statics, lhs, rhs),
            self.lone_index(statics, rhs, lhs),
        ) {
            // prefer binding rhs when it is a `Determine` index and lhs is not
            (Some((_, false)), Some((right, true))) => Some((right, lhs)),
            // otherwise bind the lhs index
            (Some((left, _)), _) => Some((left, rhs)),
            (None, Some((right, _))) => Some((right, lhs)),
            (None, None) => None,
        };
        if let Some((var, term)) = binding {
            self.bind(statics, (lhs, rhs), var, term);
            return true;
        }

        // Otherwise ask the theory to solve for one of the bindable
        // indices: the `Determine` ones first, then the `Implicit` ones, each in
        // order of occurrence.
        let mut free = statics.free_vars(lhs);
        free.extend(statics.free_vars(rhs));
        for determine in [true, false] {
            for &var in &free {
                if self.prefer(var) != Some(determine) {
                    continue;
                }
                // Solve for `var` but check that the solution does not mention `var`
                if let Some(term) = theory.solve_for_var(statics, var, lhs, rhs)
                    && !statics.mentions(term, var)
                {
                    self.bind(statics, (lhs, rhs), var, term);
                    return true;
                }
            }
        }
        false
    }

    /// Consumes `equation` by adding `var := term` to `bindings`, keeping
    /// them idempotent: `term` is substituted for the index variable `var` in
    /// the existing values, and in the consumed equations, which keeps them
    /// up to date with the bindings.
    fn bind<S: IndexSort, C: StaticSig<S>>(
        &mut self,
        statics: &mut Statics<S, C>,
        equation: (StaticTermId, StaticTermId),
        var: StaticVarId,
        term: StaticTermId,
    ) {
        self.consumed.0.push(equation);
        let replace = |x| (x == var).then_some(term);
        for value in self.simplified.bindings.values_mut() {
            if statics.mentions(*value, var) {
                *value = statics.substitute(*value, &replace);
            }
        }
        for (lhs, rhs) in &mut self.consumed.0 {
            *lhs = statics.substitute(*lhs, &replace);
            *rhs = statics.substitute(*rhs, &replace);
        }
        self.simplified.bindings.insert(var, term);
    }
}
