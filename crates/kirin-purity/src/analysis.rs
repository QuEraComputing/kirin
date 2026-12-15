use std::collections::{HashMap, HashSet};

use kirin_interpreter::{Callee, LinkTarget, Linker, SameStageLinker, StageQuery};
use kirin_ir::{CompileStage, Program, Statement, SupportsStageDispatch};

use crate::scan::{Arity, BodySummary, Call, ReadCall, ScanBody};

/// A stage container whose languages provide the purity rules.
pub trait PurityStage:
    StageQuery
    + SupportsStageDispatch<ScanBody, Option<BodySummary>, std::convert::Infallible>
    + SupportsStageDispatch<ReadCall, Option<Call>, std::convert::Infallible>
{
}

impl<S> PurityStage for S where
    S: StageQuery
        + SupportsStageDispatch<ScanBody, Option<BodySummary>, std::convert::Infallible>
        + SupportsStageDispatch<ReadCall, Option<Call>, std::convert::Infallible>
{
}

/// A proof result for a resolved callable.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Purity {
    /// Erasing a call with unused results preserves its observable behavior.
    Pure,
    /// Purity could not be established. The call must be retained for DCE.
    #[default]
    Unproven,
}

/// Reusable purity summaries for an immutable program and a fixed linker.
///
/// Summaries are keyed by stage and specialization. The analysis supports
/// block, CFG, and directed graph callable bodies, including structured
/// operations with explicit purity rules. Cycles in reachable control flow,
/// cyclic directed graphs, recursive calls, and failed call resolution
/// prevent a proof. Undirected graph bodies require custom execution rules
/// and are unproven.
pub struct PurityAnalysis<'p, S, K = SameStageLinker> {
    program: &'p Program<S>,
    linker: K,
    assume_total_arithmetic: bool,
    summaries: HashMap<LinkTarget, Option<Arity>>,
}

impl<'p, S> PurityAnalysis<'p, S> {
    pub fn new(program: &'p Program<S>) -> Self {
        Self {
            program,
            linker: SameStageLinker,
            assume_total_arithmetic: false,
            summaries: HashMap::new(),
        }
    }
}

impl<'p, S, K> PurityAnalysis<'p, S, K> {
    pub fn with_linker<L>(self, linker: L) -> PurityAnalysis<'p, S, L> {
        PurityAnalysis {
            program: self.program,
            linker,
            assume_total_arithmetic: self.assume_total_arithmetic,
            summaries: HashMap::new(),
        }
    }

    /// Treat operations classified as [`crate::PurityRule::Arithmetic`] as pure.
    ///
    /// Enable this only when the execution semantics guarantee that these
    /// operations are total and deterministic for all inputs that can reach
    /// them. This includes overflow, division by zero, and remainder by zero.
    /// The standard checked division and remainder can fail even when native
    /// overflow checks are disabled.
    pub fn assume_total_arithmetic(mut self) -> Self {
        self.assume_total_arithmetic = true;
        self.summaries.clear();
        self
    }
}

enum Visit {
    Enter(LinkTarget),
    Finish {
        target: LinkTarget,
        arity: Arity,
        callees: Vec<(LinkTarget, Arity)>,
    },
}

impl<S, K> PurityAnalysis<'_, S, K>
where
    S: PurityStage,
    K: Linker<S>,
{
    /// Resolve a callee relative to the given lookup stage and prove its purity.
    pub fn analyze(&mut self, lookup_stage: CompileStage, callee: Callee) -> Purity {
        match self.linker.resolve(self.program, lookup_stage, &callee) {
            Ok(target) => self.analyze_target(target),
            Err(_) => Purity::Unproven,
        }
    }

    /// Query a call statement, honoring its explicit stage when present.
    /// Other kinds of statements and arity mismatches are unproven.
    pub fn analyze_call(&mut self, caller_stage: CompileStage, call: Statement) -> Purity {
        let description = self
            .program
            .dispatch_stage(caller_stage, &mut ReadCall(call))
            .unwrap()
            .flatten();
        if let Some(call) = description
            && let Some((target, arity)) = self.resolve_call(caller_stage, call)
            && self.prove_target(target) == Some(arity)
        {
            Purity::Pure
        } else {
            Purity::Unproven
        }
    }

    /// Query a particular specialization directly.
    pub fn analyze_target(&mut self, root: LinkTarget) -> Purity {
        if self.prove_target(root).is_some() {
            Purity::Pure
        } else {
            Purity::Unproven
        }
    }

    fn prove_target(&mut self, root: LinkTarget) -> Option<Arity> {
        let mut active = HashSet::new();
        let mut stack = vec![Visit::Enter(root)];
        while let Some(visit) = stack.pop() {
            match visit {
                Visit::Enter(target) => {
                    if self.summaries.contains_key(&target) {
                        continue;
                    }
                    if !active.insert(target) {
                        self.summaries.insert(target, None);
                        continue;
                    }
                    if let Some((arity, callees)) = self.scan_target(target) {
                        stack.push(Visit::Finish {
                            target,
                            arity,
                            callees: callees.clone(),
                        });
                        stack.extend(callees.into_iter().map(|(callee, _)| Visit::Enter(callee)));
                    } else {
                        active.remove(&target);
                        self.summaries.insert(target, None);
                    }
                }
                Visit::Finish {
                    target,
                    arity,
                    callees,
                } => {
                    active.remove(&target);
                    let proven_arity = callees
                        .iter()
                        .all(|(callee, expected)| self.summaries[callee] == Some(*expected))
                        .then_some(arity);
                    self.summaries.insert(target, proven_arity);
                }
            }
        }
        self.summaries[&root]
    }

    fn scan_target(&self, target: LinkTarget) -> Option<(Arity, Vec<(LinkTarget, Arity)>)> {
        let body = target.body(self.program).ok()?;
        let summary = self
            .program
            .dispatch_stage(
                target.stage,
                &mut ScanBody {
                    body,
                    assume_total_arithmetic: self.assume_total_arithmetic,
                },
            )
            .unwrap()??;
        let callees = summary
            .calls
            .into_iter()
            .map(|call| self.resolve_call(target.stage, call))
            .collect::<Option<_>>()?;
        Some((summary.arity, callees))
    }

    fn resolve_call(&self, caller_stage: CompileStage, call: Call) -> Option<(LinkTarget, Arity)> {
        let target = self
            .linker
            .resolve(
                self.program,
                call.stage.unwrap_or(caller_stage),
                &call.callee,
            )
            .ok()?;
        Some((target, call.arity))
    }
}
