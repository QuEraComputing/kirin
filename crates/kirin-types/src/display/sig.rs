use std::{
    collections::HashSet,
    fmt::{self, Display},
    rc::Rc,
};

use crate::{IndexKind, Kind, StaticTermId, StaticVarId, Statics, TypeSig};

impl<B: IndexKind, C: Display> Statics<B, C> {
    /// Renders `sig` as `∀a0: σ0, …. B̄ ⊃ [T̄] ⇒ ∃ak: ρ0, …. C̄ ∧ [Ū]`.
    /// Empty binders, guards and asserts are left out, and guards and asserts
    /// are separated by commas.
    ///
    /// A block's signature is shown without the statement's quantifiers around
    /// it, so it refers to them as `?0`, `?1`, ….
    pub fn display_sig<'a>(&'a self, sig: &'a TypeSig<B>) -> impl Display + 'a {
        let terms = [&sig.guards, &sig.args, &sig.asserts, &sig.results];
        let terms = terms.into_iter().flatten().copied().collect();
        SigDisplay {
            statics: self,
            sig,
            clashing: Rc::new(self.clashing_hints(terms)),
        }
    }
}

struct SigDisplay<'a, B: IndexKind, C> {
    statics: &'a Statics<B, C>,
    sig: &'a TypeSig<B>,
    /// The free variables of `sig` whose name hint needs their id.
    clashing: Rc<HashSet<StaticVarId>>,
}

impl<B: IndexKind, C: Display> SigDisplay<'_, B, C> {
    /// Writes `terms`, each under `depth` binders, separated by `", "`.
    fn terms(
        &self,
        f: &mut fmt::Formatter<'_>,
        terms: &[StaticTermId],
        depth: usize,
    ) -> fmt::Result {
        for (i, term) in terms.iter().enumerate() {
            if i > 0 {
                f.write_str(", ")?;
            }
            self.statics
                .display_among(*term, depth, &self.clashing)
                .fmt(f)?;
        }
        Ok(())
    }

    /// Writes `quantifier a{first}: σ, a{first + 1}: σ', …. `, if `kinds`
    /// is not empty.
    fn binders(
        f: &mut fmt::Formatter<'_>,
        quantifier: char,
        kinds: &[Kind<B>],
        first: usize,
    ) -> fmt::Result {
        if kinds.is_empty() {
            return Ok(());
        }
        write!(f, "{quantifier}")?;
        for (i, kind) in kinds.iter().enumerate() {
            if i > 0 {
                f.write_str(", ")?;
            }
            write!(f, "a{}: {kind}", first + i)?;
        }
        f.write_str(". ")
    }
}

impl<B: IndexKind, C: Display> Display for SigDisplay<'_, B, C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sig = self.sig;
        let outer = sig.quantifiers.len();
        let inner = outer + sig.existentials.len();

        Self::binders(f, '∀', &sig.quantifiers, 0)?;
        if !sig.guards.is_empty() {
            self.terms(f, &sig.guards, outer)?;
            f.write_str(" ⊃ ")?;
        }
        f.write_str("[")?;
        self.terms(f, &sig.args, outer)?;
        f.write_str("] ⇒ ")?;

        Self::binders(f, '∃', &sig.existentials, outer)?;
        if !sig.asserts.is_empty() {
            self.terms(f, &sig.asserts, inner)?;
            f.write_str(" ∧ ")?;
        }
        f.write_str("[")?;
        self.terms(f, &sig.results, inner)?;
        f.write_str("]")
    }
}
