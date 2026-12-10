use crate::{
    Goal, IndexSort, Sequent, SortError, StaticSig, StaticTerm, StaticTermId, Statics, Theory,
    Verdict,
};

/// Decides by reducing the goal and hypotheses structurally to literal terms.
/// The reduced terms are compared structurally for equality.
#[derive(Clone, Copy, Debug, Default)]
pub struct BaseTheory;

impl<S: IndexSort, C: StaticSig<S>> Theory<S, C> for BaseTheory {
    fn decide(
        &self,
        statics: &mut Statics<S, C>,
        sequent: &Sequent<'_>,
    ) -> Result<Verdict, SortError<S>> {
        // If any hypothesis evaluates to false, the sequent is valid:
        //   A ⇒ B ≡ ¬A ∨ B
        //   false ⇒ B ≡ true ∨ B ≡ true
        // Everything after a false assertion is unreachable, so it can't fail
        // and the goal is valid.
        // TODO: Flag this as a warning
        let hypotheses = sequent
            .hypotheses
            .iter()
            .map(|&hyp| statics.reduce(hyp))
            .collect::<Result<Vec<_>, _>>()?;
        if hypotheses
            .iter()
            .any(|&hyp| as_bool_lit(statics, hyp) == Some(false))
        {
            return Ok(Verdict::Valid);
        }

        let reduced_goal = match sequent.goal {
            Goal::Prove(prop) => Goal::Prove(statics.reduce(prop)?),
            Goal::Equal(lhs, rhs) => Goal::Equal(statics.reduce(lhs)?, statics.reduce(rhs)?),
        };

        match reduced_goal {
            Goal::Prove(p) => {
                // If the goal is reduced to a true literal
                if as_bool_lit(statics, p) == Some(true) {
                    return Ok(Verdict::Valid);
                }

                // If the goal is structurally equal to a hypothesis
                if hypotheses.iter().any(|&hyp| statics.term_eq(hyp, p)) {
                    return Ok(Verdict::Valid);
                }
            }
            Goal::Equal(lhs, rhs) => {
                // If the goal is reduced to two structurally equal terms
                if statics.term_eq(lhs, rhs) {
                    return Ok(Verdict::Valid);
                }
            }
        }

        // If all hypotheses are reduced to true literals...
        if hypotheses
            .iter()
            .all(|&hyp| as_bool_lit(statics, hyp) == Some(true))
        {
            // ...and the goal is false, then the sequent is unsatisfiable.
            match reduced_goal {
                Goal::Prove(p) => {
                    if as_bool_lit(statics, p) == Some(false) {
                        return Ok(Verdict::Unsat);
                    }
                }
                // Two literals that are not equal is an unsatisfied goal.
                // Equal ones were found valid above, so two literals here
                // differ.
                Goal::Equal(lhs, rhs) => {
                    let is_lit = |term| matches!(&*statics.terms[term], StaticTerm::Lit(_));
                    if is_lit(lhs) && is_lit(rhs) {
                        return Ok(Verdict::Unsat);
                    }
                }
            }
        }

        Ok(Verdict::Open)
    }
}

/// The boolean `term` is, if it is a literal.
fn as_bool_lit<S: IndexSort, C>(statics: &Statics<S, C>, term: StaticTermId) -> Option<bool> {
    match &*statics.terms[term] {
        StaticTerm::Lit(value) => value.as_bool(),
        _ => None,
    }
}
