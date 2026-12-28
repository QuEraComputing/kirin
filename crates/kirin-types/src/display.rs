//! Rendering kinds and static terms for diagnostics.

use std::fmt::{self, Display};

use kirin_ir::Id;

use crate::{IndexKind, Kind, KindValue, StaticTerm, StaticTermId, Statics};

const TERM_DISPLAY_LIMIT: usize = 256;

impl<B: IndexKind> Display for Kind<B> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Type => "type",
            Self::Bool => "bool",
            Self::Index(base) => base.name(),
        })
    }
}

impl<V: Display> Display for KindValue<V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bool(value) => value.fmt(f),
            Self::Index(value) => value.fmt(f),
        }
    }
}

impl<B: IndexKind, C: Display> Statics<B, C> {
    /// Renders `term`, which sits under `depth` binders. Bound variables are
    /// named by de Bruijn level, so `a0` is the outermost binder; a free
    /// variable by its name hint, or else `x` followed by its id. Expansion
    /// stops after 256 term occurrences, with `…` for omitted subterms.
    pub fn display(&self, term: StaticTermId, depth: usize) -> impl Display + '_ {
        TermDisplay {
            statics: self,
            term,
            depth,
            nested: false,
        }
    }
}

struct TermDisplay<'a, B: IndexKind, C> {
    statics: &'a Statics<B, C>,
    term: StaticTermId,
    depth: usize,
    /// Parenthesize forms that would otherwise be ambiguous inside another term.
    nested: bool,
}

impl<B: IndexKind, C: Display> TermDisplay<'_, B, C> {
    fn child(&self, term: StaticTermId, depth: usize) -> Self {
        Self {
            statics: self.statics,
            term,
            depth,
            nested: true,
        }
    }

    fn list(
        &self,
        f: &mut fmt::Formatter<'_>,
        terms: &[StaticTermId],
        sep: &str,
        remaining: &mut usize,
    ) -> fmt::Result {
        for (i, term) in terms.iter().enumerate() {
            if i > 0 {
                f.write_str(sep)?;
            }
            if *remaining == 0 {
                return f.write_str("…");
            }
            self.child(*term, self.depth).render(f, remaining)?;
        }
        Ok(())
    }

    fn render(&self, f: &mut fmt::Formatter<'_>, remaining: &mut usize) -> fmt::Result {
        if *remaining == 0 {
            return f.write_str("…");
        }
        *remaining -= 1;

        let term = self.statics.term(self.term);
        let compound = matches!(
            term,
            StaticTerm::Function(..)
                | StaticTerm::Guard(..)
                | StaticTerm::Assert(..)
                | StaticTerm::Forall(..)
                | StaticTerm::Exists(..)
        );
        if self.nested && compound {
            f.write_str("(")?;
        }
        match term {
            StaticTerm::Bound(i) => match self
                .depth
                .checked_sub(1)
                .and_then(|last| last.checked_sub(*i))
            {
                Some(level) => write!(f, "a{level}")?,
                None => write!(f, "?{i}")?,
            },
            StaticTerm::Free(var) => match &self.statics.var(*var).name {
                Some(name) => f.write_str(name)?,
                None => write!(f, "x{}", Id::from(*var).raw())?,
            },
            StaticTerm::Lit(value) => write!(f, "{value}")?,
            StaticTerm::Constructor(constructor, args) if args.is_empty() => {
                write!(f, "{constructor}")?
            }
            StaticTerm::Constructor(constructor, args) => {
                write!(f, "{constructor}(")?;
                self.list(f, args, ", ", remaining)?;
                f.write_str(")")?;
            }
            StaticTerm::Product(components) => {
                f.write_str("(")?;
                self.list(f, components, " * ", remaining)?;
                f.write_str(")")?;
            }
            StaticTerm::Function(args, result) => {
                f.write_str("(")?;
                self.list(f, args, ", ", remaining)?;
                f.write_str(") → ")?;
                self.child(*result, self.depth).render(f, remaining)?;
            }
            StaticTerm::Guard(prop, ty) | StaticTerm::Assert(prop, ty) => {
                let connective = if matches!(term, StaticTerm::Guard(..)) {
                    " ⊃ "
                } else {
                    " ∧ "
                };
                self.child(*prop, self.depth).render(f, remaining)?;
                f.write_str(connective)?;
                self.child(*ty, self.depth).render(f, remaining)?;
            }
            StaticTerm::Forall(kind, body) | StaticTerm::Exists(kind, body) => {
                let quantifier = if matches!(term, StaticTerm::Forall(..)) {
                    '∀'
                } else {
                    '∃'
                };
                write!(f, "{quantifier}a{}: {kind}. ", self.depth)?;
                self.child(*body, self.depth.saturating_add(1))
                    .render(f, remaining)?;
            }
        }
        if self.nested && compound {
            f.write_str(")")?;
        }
        Ok(())
    }
}

impl<B: IndexKind, C: Display> Display for TermDisplay<'_, B, C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut remaining = TERM_DISPLAY_LIMIT;
        self.render(f, &mut remaining)
    }
}
