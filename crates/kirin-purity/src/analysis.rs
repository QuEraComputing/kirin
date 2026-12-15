use std::collections::{HashMap, HashSet};

use kirin_interpreter::{Callee, LinkTarget, Linker, SameStageLinker, StageQuery};
use kirin_ir::{CompileStage, Program, Statement, SupportsStageDispatch};

use crate::scan::{Call, Calls, ReadCall, ScanBody};

/// A stage container whose languages provide the purity rules.
pub trait PurityStage:
    StageQuery
    + SupportsStageDispatch<ScanBody, Option<Calls>, std::convert::Infallible>
    + SupportsStageDispatch<ReadCall, Option<Call>, std::convert::Infallible>
{
}

impl<S> PurityStage for S where
    S: StageQuery
        + SupportsStageDispatch<ScanBody, Option<Calls>, std::convert::Infallible>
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
    summaries: HashMap<LinkTarget, Purity>,
}

impl<'p, S> PurityAnalysis<'p, S> {
    pub fn new(program: &'p Program<S>) -> Self {
        Self {
            program,
            linker: SameStageLinker,
            summaries: HashMap::new(),
        }
    }
}

impl<'p, S, K> PurityAnalysis<'p, S, K> {
    pub fn with_linker<L>(self, linker: L) -> PurityAnalysis<'p, S, L> {
        PurityAnalysis {
            program: self.program,
            linker,
            summaries: HashMap::new(),
        }
    }
}

enum Visit {
    Enter(LinkTarget),
    Finish(LinkTarget, Vec<LinkTarget>),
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
    /// This returns [`Purity::Unproven`] for other kinds of statements.
    pub fn analyze_call(&mut self, caller_stage: CompileStage, call: Statement) -> Purity {
        let description = self
            .program
            .dispatch_stage(caller_stage, &mut ReadCall(call))
            .unwrap()
            .flatten();
        match description {
            Some((callee, stage)) => self.analyze(stage.unwrap_or(caller_stage), callee),
            None => Purity::Unproven,
        }
    }

    /// Query a particular specialization directly.
    pub fn analyze_target(&mut self, root: LinkTarget) -> Purity {
        let mut active = HashSet::new();
        let mut stack = vec![Visit::Enter(root)];
        while let Some(visit) = stack.pop() {
            match visit {
                Visit::Enter(target) => {
                    if self.summaries.contains_key(&target) {
                        continue;
                    }
                    if !active.insert(target) {
                        self.summaries.insert(target, Purity::Unproven);
                        continue;
                    }
                    if let Some(callees) = self.callees(target) {
                        stack.push(Visit::Finish(target, callees.clone()));
                        stack.extend(callees.into_iter().map(Visit::Enter));
                    } else {
                        active.remove(&target);
                        self.summaries.insert(target, Purity::Unproven);
                    }
                }
                Visit::Finish(target, callees) => {
                    active.remove(&target);
                    let purity = if callees
                        .iter()
                        .all(|callee| self.summaries.get(callee) == Some(&Purity::Pure))
                    {
                        Purity::Pure
                    } else {
                        Purity::Unproven
                    };
                    self.summaries.insert(target, purity);
                }
            }
        }
        self.summaries[&root]
    }

    fn callees(&self, target: LinkTarget) -> Option<Vec<LinkTarget>> {
        let body = target.body(self.program).ok()?;
        let calls = self
            .program
            .dispatch_stage(target.stage, &mut ScanBody(body))
            .unwrap()??;
        calls
            .iter()
            .map(|(callee, stage)| {
                self.linker
                    .resolve(self.program, stage.unwrap_or(target.stage), callee)
                    .ok()
            })
            .collect()
    }
}
