//! The `Discharger`: walks the constraints with the bindings applied,
//! deciding each one with the theory and routing the residue into guards
//! and checks.

use kirin_ir::Statement;

use super::eliminate::Consumed;
use super::{Residue, Simplified};
use crate::{
    BoolStaticCon, Constraint, FunctionTyping, Goal, IndexKind, IndexSort, InferError, Sequent,
    Sort, StaticSig, StaticTerm, StaticTermId, Statics, Theory, Verdict,
};

/// Walks the constraints of a [`FunctionTyping`] in order, after elimination
/// and classification, such that every index variable is interface, open or
/// runtime.
pub(super) struct Discharger<'t> {
    typing: &'t FunctionTyping,
    /// Everything known at this point of the walk, passed to the theory:
    /// 1. the propositions of the [`Constraint::Assume`]s so far;
    /// 2. the residue so far: each [`Constraint::Equal`] or
    ///    [`Constraint::Prove`] the theory left open, which became a guard or a
    ///    check. Guards hold throughout the body, since the caller must prove
    ///    it, and checks once they run, just before their statement.
    hypotheses: Vec<StaticTermId>,
    /// The conjunction `h₁ ∧ … ∧ hₖ` of the `Assume`s so far that mention no
    /// runtime index: the premise of a guard `(h₁ ∧ … ∧ hₖ) ⇒ prop`.
    premise: Option<StaticTermId>,
}

impl<'t> Discharger<'t> {
    /// Discharges the constraints of `typing`, except the equations in
    /// `consumed`, pushing the residue onto `simplified`'s guards and checks.
    pub(super) fn run<S, C>(
        typing: &'t FunctionTyping,
        simplified: &mut Simplified,
        consumed: &Consumed,
        statics: &mut Statics<S, C>,
        theory: &dyn Theory<S, C>,
    ) -> Result<(), InferError<S>>
    where
        S: IndexSort,
        C: StaticSig<S> + From<BoolStaticCon<S>>,
    {
        let mut discharger = Self {
            typing,
            hypotheses: Vec::new(),
            premise: None,
        };
        for constraint in &typing.constraints {
            match *constraint {
                Constraint::Assume { prop, .. } => {
                    let prop = simplified.apply(statics, prop);
                    if !discharger.mentions_runtime(statics, prop) {
                        // Add `Assume` constraints into the `And` chain of the premise
                        discharger.premise = Some(match discharger.premise {
                            None => prop,
                            Some(premise) => statics.alloc(StaticTerm::Constructor(
                                BoolStaticCon::And.into(),
                                vec![premise, prop],
                            )),
                        });
                    }
                    discharger.hypotheses.push(prop);
                }
                Constraint::Equal { lhs, rhs, origin } => {
                    let lhs = simplified.apply(statics, lhs);
                    let rhs = simplified.apply(statics, rhs);
                    if !consumed.contains(statics, lhs, rhs) {
                        let goal = Goal::Equal(lhs, rhs);
                        discharger.goal(statics, theory, simplified, goal, origin)?;
                    }
                }
                // Each conjunct of an obligation is discharged on its own, so
                // that a consumed equation drops out and an objective is
                // routed, wherever they sit in the conjunction.
                Constraint::Prove { prop, origin } => {
                    let prop = simplified.apply(statics, prop);
                    // Each conjunct of the constraint is hanbdled on its own
                    for conjunct in statics.conjuncts(prop) {
                        // Objectives are pushed to the function guards
                        if is_objective(statics, conjunct) {
                            discharger.objective(statics, simplified, conjunct, origin)?;
                            continue;
                        }
                        // Equations that were already discharged are skipped
                        if let Some((lhs, rhs)) = statics.as_equation(conjunct)
                            && consumed.contains(statics, lhs, rhs)
                        {
                            continue;
                        }
                        // The rest are evaluated by the theory and handled
                        // accordinly
                        let goal = Goal::Prove(conjunct);
                        discharger.goal(statics, theory, simplified, goal, origin)?;
                    }
                }
            }
        }
        Ok(())
    }

    /// Asks the theory about `goal`, given the hypotheses so far. A valid
    /// goal is dropped and an unsat one is an error. An open one is residue:
    /// a check if it mentions a runtime index, otherwise a guard, or in the
    /// entry function an error, since it has no caller to owe it.
    fn goal<S, C>(
        &mut self,
        statics: &mut Statics<S, C>,
        theory: &dyn Theory<S, C>,
        simplified: &mut Simplified,
        goal: Goal,
        origin: Statement,
    ) -> Result<(), InferError<S>>
    where
        S: IndexSort,
        C: StaticSig<S> + From<BoolStaticCon<S>>,
    {
        let sequent = Sequent {
            hypotheses: &self.hypotheses,
            goal,
        };
        let verdict =
            theory
                .decide(statics, &sequent)
                .map_err(|source| InferError::IllFormedSig {
                    statement: origin,
                    source,
                })?;
        match verdict {
            Verdict::Valid => return Ok(()),
            Verdict::Unsat => {
                return Err(InferError::Unsat {
                    statement: origin,
                    shown: show(statics, goal),
                });
            }
            Verdict::Open => {}
        }

        // An open constraint shall become a guard in the function signature
        // or a runtime check if it mentions a runtime index variable
        let prop = proposition(statics, goal, origin)?;
        if self.mentions_runtime(statics, prop) {
            simplified.checks.push(Residue { prop, origin });
        } else if self.typing.runtime {
            return Err(InferError::EntryOpen {
                statement: origin,
                shown: show(statics, goal),
            });
        } else {
            let guard = self.guard(statics, prop);
            simplified.guards.push(Residue {
                prop: guard,
                origin,
            });
        }
        // past its constraint the residue holds: a guard throughout the
        // body, a check once it has run
        self.hypotheses.push(prop);
        Ok(())
    }

    /// Pushes an objective (e.g. `minimize(n)`) to the function's guards.
    fn objective<S, C>(
        &self,
        statics: &Statics<S, C>,
        simplified: &mut Simplified,
        prop: StaticTermId,
        origin: Statement,
    ) -> Result<(), InferError<S>>
    where
        S: IndexSort,
        C: StaticSig<S>,
    {
        // a ground objective leaves nothing to choose
        if statics.free_vars(prop).is_empty() {
            return Ok(());
        }
        // nothing above the entry function can meet it, and a check cannot
        if self.typing.runtime || self.mentions_runtime(statics, prop) {
            return Err(InferError::EntryOpen {
                statement: origin,
                shown: statics.display(prop, 0).to_string(),
            });
        }
        // without the premise: `H ⇒ minimize(n)` means nothing
        simplified.guards.push(Residue { prop, origin });
        Ok(())
    }

    /// The guard that `prop` gives under the premise so far:
    /// `(h₁ ∧ … ∧ hₖ) ⇒ prop`, or `prop` itself if there is none.
    fn guard<S, C>(&self, statics: &mut Statics<S, C>, prop: StaticTermId) -> StaticTermId
    where
        S: IndexSort,
        C: StaticSig<S> + From<BoolStaticCon<S>>,
    {
        let Some(premise) = self.premise else {
            return prop;
        };
        statics.alloc(StaticTerm::Constructor(
            BoolStaticCon::Implies.into(),
            vec![premise, prop],
        ))
    }

    /// Whether `term` mentions a [`Runtime`](IndexKind::Runtime) index.
    fn mentions_runtime<S: IndexSort, C>(
        &self,
        statics: &Statics<S, C>,
        term: StaticTermId,
    ) -> bool {
        statics.free_vars(term).iter().any(|var| {
            self.typing
                .indices
                .get(var)
                .is_some_and(|index| index.kind == IndexKind::Runtime)
        })
    }
}

/// Whether `prop` is headed by an objective constructor, like `minimize`.
fn is_objective<S: IndexSort, C: StaticSig<S>>(
    statics: &Statics<S, C>,
    prop: StaticTermId,
) -> bool {
    matches!(
        &*statics.terms[prop],
        StaticTerm::Constructor(con, _) if con.is_solver_objective()
    )
}

/// `goal` as a static term proposition: `Prove(p)` is `p`, and
/// `Equal(l, r)` is `l = r`, at the sort of `l`.
fn proposition<S, C>(
    statics: &mut Statics<S, C>,
    goal: Goal,
    origin: Statement,
) -> Result<StaticTermId, InferError<S>>
where
    S: IndexSort,
    C: StaticSig<S> + From<BoolStaticCon<S>>,
{
    let (lhs, rhs) = match goal {
        Goal::Prove(prop) => return Ok(prop),
        Goal::Equal(lhs, rhs) => (lhs, rhs),
    };
    let sort = statics
        .check_sort(lhs)
        .map_err(|source| InferError::IllFormedSig {
            statement: origin,
            source,
        })?;
    let Sort::Base(sort) = sort else {
        return Err(InferError::UnsupportedBody {
            statement: origin,
            reason: "an unsolved equation between lists",
        });
    };
    Ok(statics.alloc(StaticTerm::Constructor(
        BoolStaticCon::Equal(sort).into(),
        vec![lhs, rhs],
    )))
}

/// `goal` rendered for an error message.
fn show<S: IndexSort, C: StaticSig<S>>(statics: &Statics<S, C>, goal: Goal) -> String {
    match goal {
        Goal::Prove(prop) => statics.display(prop, 0).to_string(),
        Goal::Equal(lhs, rhs) => {
            format!("{} = {}", statics.display(lhs, 0), statics.display(rhs, 0))
        }
    }
}
