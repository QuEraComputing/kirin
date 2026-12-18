//! The stage encoding, shared by both reverse-use layouts. Each SSA record
//! carries its reverse uses, so the wire shape and use order do not depend on
//! the `dense-uses` feature. Slots are streamed borrowed, so serialization
//! never clones the use lists. A standalone [`SSAInfo`] encodes no uses.
use serde::{Deserialize, Serialize, Serializer};
use std::marker::PhantomData;

use super::arenas::Arenas;
use super::reverse::List;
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

/// Rebuild a stage from decoded records. In dense mode the liveness bitmap
/// is derived from the decoded SSA arena.
pub(super) fn into_stage<L: Dialect>(
    nodes: Arenas<L>,
    stored: StoredValues<L::Type>,
) -> StageInfo<L> {
    let mut lists = Vec::with_capacity(stored.len());
    let ssas = stored.map(|record| {
        let Some(record) = record else {
            lists.push(List::new());
            return None;
        };
        lists.push(record.uses);
        Some(SSAInfo::new(record.id, record.name, record.ty, record.kind))
    });
    let mut stage = StageInfo::from_parts(nodes, ssas, Default::default());
    stage.install_uses(0, lists);
    stage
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
                uses: stage.stored_uses(raw),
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
