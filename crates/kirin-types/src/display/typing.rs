use std::fmt::{self, Display};

use crate::{Constraint, FunctionTyping, IndexKind, IndexSort, StaticTermId, Statics};

impl FunctionTyping {
    /// Renders the typing with its terms from `statics`, one item per
    /// line:
    ///
    /// ```text
    /// params: [int(a)]
    /// indices:
    ///   a: interface
    ///   %u.0: implicit int(%u.0)
    ///   %s.0: determine
    /// constraints:
    ///   a = %u.0
    ///   assume ≥(a, %u.0)
    ///   prove ≥(%u.0, 1)
    /// returns: [int(%u.0)]
    /// ```
    ///
    /// Indices and constraints keep the order elaboration introduced them in.
    pub fn display<'a, S: IndexSort, C: Display>(
        &'a self,
        statics: &'a Statics<S, C>,
    ) -> impl Display + 'a {
        TypingDisplay {
            typing: self,
            statics,
        }
    }
}

struct TypingDisplay<'a, S: IndexSort, C> {
    typing: &'a FunctionTyping,
    statics: &'a Statics<S, C>,
}

impl<S: IndexSort, C: Display> TypingDisplay<'_, S, C> {
    /// Writes `[t1, t2, …]`.
    fn types(&self, f: &mut fmt::Formatter<'_>, terms: &[StaticTermId]) -> fmt::Result {
        f.write_str("[")?;
        for (i, term) in terms.iter().enumerate() {
            if i > 0 {
                f.write_str(", ")?;
            }
            self.statics.display(*term, 0).fmt(f)?;
        }
        f.write_str("]")
    }
}

impl<S: IndexSort, C: Display> Display for TypingDisplay<'_, S, C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (typing, statics) = (self.typing, self.statics);

        f.write_str("params: ")?;
        self.types(f, &typing.params)?;

        f.write_str("\nindices:")?;
        for (var, index) in &typing.indices {
            f.write_str("\n  ")?;
            statics.write_var(f, *var)?;
            match index.kind {
                IndexKind::Interface => f.write_str(": interface")?,
                IndexKind::Runtime => f.write_str(": runtime")?,
                IndexKind::Determine => f.write_str(": determine")?,
                IndexKind::Implicit(ty) => write!(f, ": implicit {}", statics.display(ty, 0))?,
            }
        }

        f.write_str("\nconstraints:")?;
        for constraint in &typing.constraints {
            match *constraint {
                Constraint::Assume { prop, .. } => {
                    write!(f, "\n  assume {}", statics.display(prop, 0))?
                }
                Constraint::Equal { lhs, rhs, .. } => write!(
                    f,
                    "\n  {} = {}",
                    statics.display(lhs, 0),
                    statics.display(rhs, 0)
                )?,
                Constraint::Prove { prop, .. } => {
                    write!(f, "\n  prove {}", statics.display(prop, 0))?
                }
            }
        }

        f.write_str("\nreturns: ")?;
        self.types(f, &typing.returns)
    }
}
