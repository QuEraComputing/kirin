use smallvec::SmallVec;

use crate::arena::Id;
use crate::node::ssa::Use;
use crate::{DiGraph, Dialect, SSAValue, StageInfo, Statement};

use crate::derived::compare::multiset_eq;
use crate::derived::error::{Finding, Mismatch};
use crate::derived::{Since, SlotMap};

/// The expected contents of every [`SSAInfo::uses`](crate::SSAInfo) list
/// derivation covers.
pub(in crate::derived) struct UseMap {
    /// The full lists of the values derivation covers.
    lists: SlotMap<SSAValue, SmallVec<[Use; 2]>>,
    /// Uses of older values, in derivation order. Every other use of such a
    /// value is older too, so its installed list already holds it.
    older: Vec<(SSAValue, Use)>,
}

/// Compute the uses map from authoritative IR operations' operand and yield
/// slots, scanning the statements and graphs from `since` on.
pub(in crate::derived) fn derive<L: Dialect>(
    stage: &StageInfo<L>,
    since: Since,
    findings: &mut Vec<Finding>,
) -> UseMap {
    let mut table = UseMap {
        lists: SlotMap::since(&stage.ssas, since.ssas),
        older: Vec::new(),
    };

    // Collect the statement arguments as uses
    let statements = stage.nodes.statements.items.iter().enumerate();
    for (raw, item) in statements.skip(since.statements) {
        if item.deleted() {
            continue;
        }

        let stmt = Statement::from(Id::from_raw(raw));
        for (arg_index, &value) in item.definition.arguments().enumerate() {
            let used = Use::StatementOperand {
                stmt,
                index: arg_index,
            };
            if !table.record(stage, value, used) {
                findings.push(Finding::DanglingOperand {
                    stmt,
                    index: arg_index,
                    value,
                });
            }
        }
    }

    // Collect the digraph yields as uses
    let digraphs = stage.nodes.digraphs.items.iter().enumerate();
    for (raw, item) in digraphs.skip(since.digraphs) {
        if item.deleted() {
            continue;
        }

        let digraph = DiGraph::from(Id::from_raw(raw));
        for (yield_index, &value) in item.yields().iter().enumerate() {
            let used = Use::DiGraphYield {
                graph: digraph,
                index: yield_index,
            };
            if !table.record(stage, value, used) {
                findings.push(Finding::DanglingYield {
                    graph: digraph,
                    index: yield_index,
                    value,
                });
            }
        }
    }

    table
}

impl UseMap {
    /// Record that `used` reads `value`. Returns `false` if `value` is not a
    /// live SSA value.
    fn record<L: Dialect>(&mut self, stage: &StageInfo<L>, value: SSAValue, used: Use) -> bool {
        if stage
            .ssas
            .get(value)
            .and_then(|item| item.data.as_ref())
            .is_none()
        {
            return false;
        }
        match self.lists.get_mut(value) {
            Some(uses) => uses.push(used),
            None => self.older.push((value, used)),
        }
        true
    }

    /// Write the derived index into the stage. Finalization only.
    ///
    /// A full derivation lists a value's statement uses before its graph
    /// yields, each in arena order. New statements and graphs come after the
    /// older ones, so an older value's new statement uses go after its
    /// statement uses, and its new yields at the end.
    pub(in crate::derived) fn install<L: Dialect>(self, stage: &mut StageInfo<L>) {
        let Self { lists, older } = self;
        let items = &mut stage.ssas.items;
        assert!(lists.base() + lists.len() == items.len());
        for (item, uses) in items.iter_mut().skip(lists.base()).zip(lists.into_iter()) {
            if let Some(info) = item.data.as_mut() {
                *info.uses_mut() = uses;
            }
        }
        // Splice each older value's new uses in once, so a session adding m
        // readers of a value costs O(m + k) for its k older uses, not O(m·k).
        // The sort is stable: a value's uses keep their derivation order.
        let mut older = older;
        older.sort_by_key(|&(value, _)| Id::from(value).raw());
        for group in older.chunk_by(|(a, _), (b, _)| a == b) {
            let uses = items[Id::from(group[0].0).raw()]
                .data
                .as_mut()
                .expect("a recorded value is live")
                .uses_mut();
            let is_yield = |u: &Use| matches!(u, Use::DiGraphYield { .. });
            let (yields, statements): (Vec<Use>, Vec<Use>) =
                group.iter().map(|&(_, used)| used).partition(is_yield);
            // New yields go last, so a session adding only yields appends
            // them without looking at the older list.
            if !statements.is_empty() {
                // A derived list ends in its yields; search from the back so
                // the cost is the older yields, not the whole list.
                let at = uses.len() - uses.iter().rev().take_while(|u| is_yield(u)).count();
                uses.insert_many(at, statements);
            }
            uses.extend(yields);
        }
    }

    /// Compare the installed lists with this derivation, appending one
    /// [`Mismatch`] per disagreeing value. Never writes to the stage.
    pub(in crate::derived) fn verify<L: Dialect>(
        &self,
        stage: &StageInfo<L>,
        out: &mut Vec<Mismatch>,
    ) {
        for (raw, item) in stage.ssas.items.iter().enumerate() {
            // A tombstoned slot keeps whatever use list it had when it was
            // deleted; that payload is unreachable, so it is not compared.
            if item.deleted() {
                continue;
            }
            let Some(info) = item.data.as_ref() else {
                continue;
            };
            let value = SSAValue::from(Id::from_raw(raw));
            let derived: &[Use] = self.lists.get(value).map_or(&[], |uses| uses.as_slice());
            stage.positions.verify(value, info.uses(), out);
            if !multiset_eq(info.uses(), derived) {
                out.push(Mismatch::Uses {
                    value,
                    installed: info.uses().to_vec(),
                    derived: derived.to_vec(),
                });
            }
        }
    }
}
