use std::fmt::{self, Display};

use crate::{FunctionSig, Implicit, IndexSort, Sort, StaticTermId, Statics, TypeSig};

impl<B: IndexSort, C: Display> Statics<B, C> {
    /// Renders `sig` as `∀a0: σ0, …. B̄ ⊃ [T̄] ⇒ ∃ak: ρ0, …. C̄ ∧ [Ū]`.
    /// Empty binders, guards and asserts are left out, and guards and asserts
    /// are separated by commas.
    pub fn display_sig<'a>(&'a self, sig: &'a TypeSig<B>) -> impl Display + 'a {
        SigDisplay {
            statics: self,
            sig,
            implicit: &[],
        }
    }

    /// Renders `sig` as [`display_sig`](Self::display_sig) does, with the
    /// types of the implicit parameters after a `;` in the arguments:
    /// `∀a0: int. [; int(a0)] ⇒ [int(a0)]` for a function whose only
    /// parameter is implicit.
    pub fn display_function_sig<'a>(&'a self, sig: &'a FunctionSig<B>) -> impl Display + 'a {
        SigDisplay {
            statics: self,
            sig: &sig.sig,
            implicit: &sig.implicit,
        }
    }
}

struct SigDisplay<'a, B: IndexSort, C> {
    statics: &'a Statics<B, C>,
    sig: &'a TypeSig<B>,
    /// The implicit parameters, written after the arguments.
    implicit: &'a [Implicit],
}

impl<B: IndexSort, C: Display> SigDisplay<'_, B, C> {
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
            self.statics.display(*term, depth).fmt(f)?;
        }
        Ok(())
    }

    /// Writes `quantifier a{first}: σ, a{first + 1}: σ', …. `, if `sorts`
    /// is not empty.
    fn binders(
        f: &mut fmt::Formatter<'_>,
        quantifier: char,
        sorts: &[Sort<B>],
        first: usize,
    ) -> fmt::Result {
        if sorts.is_empty() {
            return Ok(());
        }
        write!(f, "{quantifier}")?;
        for (i, sort) in sorts.iter().enumerate() {
            if i > 0 {
                f.write_str(", ")?;
            }
            write!(f, "a{}: {sort}", first + i)?;
        }
        f.write_str(". ")
    }
}

impl<B: IndexSort, C: Display> Display for SigDisplay<'_, B, C> {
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
        if !self.implicit.is_empty() {
            f.write_str("; ")?;
            let tys: Vec<StaticTermId> = self.implicit.iter().map(|i| i.ty).collect();
            self.terms(f, &tys, outer)?;
        }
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
