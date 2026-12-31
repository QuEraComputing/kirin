use std::{
    collections::{HashMap, HashSet},
    fmt::{self, Display},
    rc::Rc,
};

use kirin_ir::Id;

use crate::{BaseKind, IndexKind, Kind, KindValue, StaticTerm, StaticTermId, StaticVarId, Statics};

const TERM_DISPLAY_LIMIT: usize = 256;

impl<B: IndexKind> Display for BaseKind<B> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Type => "type",
            Self::Bool => "bool",
            Self::Index(base) => base.name(),
        })
    }
}

impl<B: IndexKind> Display for Kind<B> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Base(base) => base.fmt(f),
            Self::Seq(base) => write!(f, "[{base}]"),
        }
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
    /// variable by its name hint, or else `x` followed by its id. A hint that
    /// another variable could also be shown as gets `#` and the id. Expansion
    /// stops after 256 term occurrences, with `…` for omitted subterms.
    /// A list does not show its element kind, so the empty lists of different
    /// kinds all render as `[]`.
    pub fn display(&self, term: StaticTermId, depth: usize) -> impl Display + '_ {
        self.display_among(term, depth, &Rc::new(self.clashing_hints(vec![term])))
    }

    /// [`display`](Self::display) for a term shown together with others, where
    /// `clashing` are the [`clashing_hints`](Self::clashing_hints) of them all.
    pub(super) fn display_among(
        &self,
        term: StaticTermId,
        depth: usize,
        clashing: &Rc<HashSet<StaticVarId>>,
    ) -> impl Display + '_ + use<'_, B, C> {
        TermDisplay {
            statics: self,
            term,
            depth,
            nested: false,
            clashing: Rc::clone(clashing),
        }
    }

    /// The free variables of `terms` whose name hint is shared with another
    /// one or looks like a generated name.
    pub(super) fn clashing_hints(&self, terms: Vec<StaticTermId>) -> HashSet<StaticVarId> {
        let mut clashing = HashSet::new();
        let mut by_hint = HashMap::new();
        let mut pending = terms;
        let mut visited = HashSet::new();
        while let Some(id) = pending.pop() {
            if !visited.insert(id) {
                continue;
            }
            let term = self.term(id);
            pending.extend(term.children());
            let StaticTerm::Free(var) = term else {
                continue;
            };
            let Some(hint) = self.var(*var).name.as_deref() else {
                continue;
            };
            let generated = hint.contains('#')
                || hint.strip_prefix(['a', 'x', '?']).is_some_and(|id| {
                    !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit())
                });
            if generated {
                clashing.insert(*var);
            }
            if let Some(other) = by_hint.insert(hint, *var)
                && other != *var
            {
                clashing.extend([other, *var]);
            }
        }
        clashing
    }
}

struct TermDisplay<'a, B: IndexKind, C> {
    statics: &'a Statics<B, C>,
    term: StaticTermId,
    depth: usize,
    /// Parenthesize forms that would otherwise be ambiguous inside another term.
    nested: bool,
    /// The free variables whose name hint needs their id to be unambiguous.
    clashing: Rc<HashSet<StaticVarId>>,
}

impl<B: IndexKind, C: Display> TermDisplay<'_, B, C> {
    fn child(&self, term: StaticTermId, depth: usize) -> Self {
        Self {
            statics: self.statics,
            term,
            depth,
            nested: true,
            clashing: Rc::clone(&self.clashing),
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
            StaticTerm::Guard(..)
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
                Some(name) if self.clashing.contains(var) => {
                    write!(f, "{name}#{}", Id::from(*var).raw())?
                }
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
            StaticTerm::Seq(_, items) => {
                f.write_str("[")?;
                self.list(f, items, ", ", remaining)?;
                f.write_str("]")?;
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
