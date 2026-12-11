//! Rendering a `Simplified` for diagnostics and tests.

use std::fmt::{self, Display};

use crate::{IndexSort, Residue, Simplified, Statics};

impl Simplified {
    /// Renders the simplification with its terms from `statics`, one item
    /// per line. Every heading is always printed:
    ///
    /// ```text
    /// bindings:
    ///   %s.0 := a
    ///   %t.0 := add(a, 1)
    /// open: [%u.0]
    /// guards:
    ///   ge(a, 1)
    /// checks:
    /// ```
    ///
    /// Each list keeps the order simplification produced it in.
    pub fn display<'a, S: IndexSort, C: Display>(
        &'a self,
        statics: &'a Statics<S, C>,
    ) -> impl Display + 'a {
        SimplifiedDisplay {
            simplified: self,
            statics,
        }
    }
}

struct SimplifiedDisplay<'a, S: IndexSort, C> {
    simplified: &'a Simplified,
    statics: &'a Statics<S, C>,
}

impl<S: IndexSort, C: Display> SimplifiedDisplay<'_, S, C> {
    /// Writes each residue's proposition on its own indented line.
    fn residues(&self, f: &mut fmt::Formatter<'_>, residues: &[Residue]) -> fmt::Result {
        for residue in residues {
            write!(f, "\n  {}", self.statics.display(residue.prop, 0))?;
        }
        Ok(())
    }
}

impl<S: IndexSort, C: Display> Display for SimplifiedDisplay<'_, S, C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (simplified, statics) = (self.simplified, self.statics);

        f.write_str("bindings:")?;
        for (&var, &term) in &simplified.bindings {
            f.write_str("\n  ")?;
            statics.write_var(f, var)?;
            write!(f, " := {}", statics.display(term, 0))?;
        }

        f.write_str("\nopen: [")?;
        for (i, &var) in simplified.open.iter().enumerate() {
            if i > 0 {
                f.write_str(", ")?;
            }
            statics.write_var(f, var)?;
        }
        f.write_str("]")?;

        f.write_str("\nguards:")?;
        self.residues(f, &simplified.guards)?;
        f.write_str("\nchecks:")?;
        self.residues(f, &simplified.checks)
    }
}
