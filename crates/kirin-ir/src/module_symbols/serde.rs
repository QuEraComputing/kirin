use crate::arena::Arena;
use crate::stage::arenas::Arenas;
use crate::{Dialect, Id, Module, SSAInfo, SSAValue, StageInfo, Statement, StatementParent};
use rustc_hash::FxHashSet;

// Module-symbol indexes are rebuilt from attached statements and their names.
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
        let mut attached = FxHashSet::default();
        for (raw, module) in nodes.modules.arena().items.iter().enumerate() {
            if module.deleted() {
                continue;
            }
            let module_id = Module::from(Id(raw));
            if module.id() != module_id {
                return Err(serde::de::Error::custom(
                    "module ID does not match its arena slot",
                ));
            }
            if let Some(name) = module.name()
                && nodes.symbols.resolve(name).is_none()
            {
                return Err(serde::de::Error::custom("unknown module name symbol"));
            }

            // Follow the same forward chain and length as module member
            // iteration, with checked accesses because the input is serialized.
            let members = module.members();
            let mut next = members.head().copied();
            for _ in 0..members.len() {
                let member = next.ok_or_else(|| {
                    serde::de::Error::custom("module member list is shorter than its length")
                })?;
                let info = nodes.statements.get(member).ok_or_else(|| {
                    serde::de::Error::custom("module member is missing or deleted")
                })?;
                if info.parent != Some(StatementParent::Module(module_id)) {
                    return Err(serde::de::Error::custom(
                        "module member has the wrong parent",
                    ));
                }
                if !attached.insert(member) {
                    return Err(serde::de::Error::custom(
                        "repeated statement in a module member list",
                    ));
                }
                next = info.node.next;
            }
            if next.is_some() {
                return Err(serde::de::Error::custom(
                    "module member list exceeds its length",
                ));
            }
        }
        for (raw, info) in nodes.statements.items.iter().enumerate() {
            if info.deleted() {
                continue;
            }
            if let (Some(StatementParent::Module(module)), Some(name)) =
                (info.parent, info.definition.module_symbol())
            {
                let statement = Statement::from(Id(raw));
                if !attached.contains(&statement) {
                    return Err(serde::de::Error::custom(
                        "named statement is not in its module's member list",
                    ));
                }
                if nodes.symbols.resolve(name).is_none() {
                    return Err(serde::de::Error::custom("unknown module member symbol"));
                }
                nodes
                    .modules
                    .insert_symbol(module, name, statement)
                    .map_err(serde::de::Error::custom)?;
            }
        }
        Ok(Self { nodes, ssas })
    }
}
