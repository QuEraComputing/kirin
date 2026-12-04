use crate::arena::Arena;
use crate::stage::arenas::Arenas;
use crate::{Dialect, SSAInfo, SSAValue, StageInfo, StatementParent};

// Module-symbol indexes are derived from authoritative statement names and
// parents, never trusted from serialized maps.
impl<'de, L> serde::Deserialize<'de> for StageInfo<L>
where
    L: Dialect + serde::Deserialize<'de>,
    L::Type: serde::Deserialize<'de>,
{
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(serde::Deserialize)]
        #[serde(rename = "StageInfo")]
        #[serde(bound(
            deserialize = "L: serde::Deserialize<'de>, L::Type: serde::Deserialize<'de>"
        ))]
        struct Stored<L: Dialect> {
            nodes: Arenas<L>,
            ssas: Arena<SSAValue, Option<SSAInfo<L>>>,
        }
        let Stored { mut nodes, ssas } = Stored::<L>::deserialize(deserializer)?;
        for module in nodes.modules.arena().iter() {
            if let Some(name) = module.name()
                && nodes.symbols.resolve(name).is_none()
            {
                return Err(serde::de::Error::custom("unknown module name symbol"));
            }
        }
        for (raw, info) in nodes.statements.items.iter().enumerate() {
            if info.deleted() {
                continue;
            }
            if let (Some(StatementParent::Module(module)), Some(name)) =
                (info.parent, info.definition.module_symbol())
            {
                if nodes.symbols.resolve(name).is_none() {
                    return Err(serde::de::Error::custom("unknown module member symbol"));
                }
                nodes
                    .modules
                    .insert_symbol(module, name, crate::Statement::from(crate::Id(raw)))
                    .map_err(serde::de::Error::custom)?;
            }
        }
        Ok(Self { nodes, ssas })
    }
}
