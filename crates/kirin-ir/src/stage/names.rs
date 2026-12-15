//! Indexed lookup of a staged declaration's same-name interfaces.
use super::arenas::Arenas;
use crate::{Dialect, GlobalSymbol, StagedFunction, StagedFunctionInfo};
use rustc_hash::FxHashMap;
use smallvec::SmallVec;

impl<L: Dialect> Arenas<L> {
    pub(crate) fn register_staged(&mut self, info: StagedFunctionInfo<L>) {
        if let (Some(name), Some(names)) = (info.name, &mut self.staged_names) {
            names.entry(name).or_default().push(info.id);
        }
        let _ = self.staged_functions.alloc(info);
    }

    pub(crate) fn named_interfaces(&mut self, name: GlobalSymbol) -> Vec<StagedFunction> {
        if self.staged_functions.is_empty() {
            return Vec::new();
        }
        let names = self.staged_names.get_or_insert_with(|| {
            let mut names = FxHashMap::<_, SmallVec<[_; 1]>>::default();
            for item in self.staged_functions.iter() {
                if let Some(name) = item.name {
                    names.entry(name).or_default().push(item.id);
                }
            }
            names
        });
        names
            .get(&name)
            .into_iter()
            .flatten()
            .copied()
            .filter(|id| {
                self.staged_functions
                    .get(*id)
                    .is_some_and(|f| !f.invalidated)
            })
            .collect()
    }
}
