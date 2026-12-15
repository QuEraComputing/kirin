//! Preserve the original stage encoding with reverse uses inside each SSA
//! record. Stream borrowed slots so serialization never clones the use lists.
//! The liveness bitmap is always rebuilt from the decoded SSA arena.
use serde::{Deserialize, Serialize, Serializer};
use std::marker::PhantomData;

use super::reverse::{List, Reverse};
use crate::arena::{Arena, Item};
use crate::{Dialect, SSAInfo, SSAKind, SSAValue, StageInfo, Symbol};

#[derive(Serialize, Deserialize)]
#[serde(rename = "SSAInfo")]
pub(super) struct Record<T, U> {
    id: SSAValue,
    name: Option<Symbol>,
    ty: T,
    kind: SSAKind,
    uses: U,
}

pub(super) type StoredValues<T> = Arena<SSAValue, Option<Record<T, List>>>;
type Values<L> = Arena<SSAValue, Option<SSAInfo<L>>>;

pub(super) fn split<L: Dialect>(stored: StoredValues<L::Type>) -> (Values<L>, Reverse) {
    let mut lists = Vec::with_capacity(stored.len());
    let mut ssas = stored.map(|record| {
        let Some(record) = record else {
            lists.push(List::new());
            return None;
        };
        lists.push(record.uses);
        Some(SSAInfo::new(record.id, record.name, record.ty, record.kind))
    });
    let reverse = Reverse::new(&mut ssas, lists);
    (ssas, reverse)
}

struct Slots<'a, L: Dialect>(&'a StageInfo<L>);

impl<L: Dialect> Serialize for Slots<'_, L>
where
    L::Type: Serialize,
{
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let stage = self.0;
        serializer.collect_seq(stage.ssas.items.iter().enumerate().map(|(raw, item)| Item {
            deleted: item.deleted(),
            data: item.as_ref().map(|info| Record {
                id: info.id,
                name: info.name,
                ty: &info.ty,
                kind: info.kind,
                uses: &stage.reverse.lists[raw],
            }),
        }))
    }
}

impl<L: Dialect + Serialize> Serialize for StageInfo<L>
where
    L::Type: Serialize,
{
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        #[serde(rename = "StageInfo")]
        struct StageView<N, A> {
            nodes: N,
            ssas: A,
        }
        #[derive(Serialize)]
        #[serde(rename = "Arena")]
        struct ArenaView<I> {
            items: I,
            marker: PhantomData<SSAValue>,
        }
        StageView {
            nodes: &self.nodes,
            ssas: ArenaView {
                items: Slots(self),
                marker: PhantomData,
            },
        }
        .serialize(serializer)
    }
}
