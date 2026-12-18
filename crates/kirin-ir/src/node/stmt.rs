use crate::arena::{GetInfo, GetInfoMut, Id, Item};
use crate::identifier;
use crate::{Dialect, node::linked_list::LinkedListNode};

use super::block::Block;
use super::digraph::DiGraph;
use super::module::Module;
use super::ungraph::UnGraph;

identifier! {
    /// An Id reference to statement in arena.
    struct Statement
}

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum StatementParent {
    Block(Block),
    DiGraph(DiGraph),
    UnGraph(UnGraph),
    Module(Module),
}

/// Produces Block(id) instead of Block(Block(id))
impl std::fmt::Debug for StatementParent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StatementParent::Block(block) => write!(f, "{block:?}"),
            StatementParent::DiGraph(digraph) => write!(f, "{digraph:?}"),
            StatementParent::UnGraph(ungraph) => write!(f, "{ungraph:?}"),
            StatementParent::Module(module) => write!(f, "{module:?}"),
        }
    }
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(
    feature = "serde",
    serde(bound(
        serialize = "L: serde::Serialize, L::Type: serde::Serialize",
        deserialize = "L: serde::Deserialize<'de>, L::Type: serde::Deserialize<'de>"
    ))
)]
pub struct StatementInfo<L: Dialect> {
    pub(crate) node: LinkedListNode<Statement>,
    pub(crate) parent: Option<StatementParent>,
    pub(crate) definition: L,
}

impl<L: Dialect> StatementInfo<L> {
    pub fn definition(&self) -> &L {
        &self.definition
    }
}

impl<'a, L: Dialect> From<&'a StatementInfo<L>> for &'a LinkedListNode<Statement> {
    fn from(info: &'a StatementInfo<L>) -> Self {
        &info.node
    }
}

impl Statement {
    pub fn id(&self) -> Id {
        self.0
    }
}

impl Statement {
    pub fn results<'a, L: Dialect>(
        &self,
        stage: &'a crate::StageInfo<L>,
    ) -> <L as crate::HasResults<'a>>::Iter {
        self.expect_info(stage).definition.results()
    }

    pub fn arguments<'a, L: Dialect>(
        &self,
        stage: &'a crate::StageInfo<L>,
    ) -> <L as crate::HasArguments<'a>>::Iter {
        self.expect_info(stage).definition.arguments()
    }

    pub fn cfgs<'a, L: Dialect>(
        &self,
        stage: &'a crate::StageInfo<L>,
    ) -> <L as crate::HasCFG<'a>>::Iter {
        self.expect_info(stage).definition.cfgs()
    }

    pub fn blocks<'a, L: Dialect>(
        &self,
        stage: &'a crate::StageInfo<L>,
    ) -> <L as crate::HasBlocks<'a>>::Iter {
        self.expect_info(stage).definition.blocks()
    }

    pub fn successors<'a, L: Dialect>(
        &self,
        stage: &'a crate::StageInfo<L>,
    ) -> <L as crate::HasSuccessors<'a>>::Iter {
        self.expect_info(stage).definition.successors()
    }

    pub fn parent<'a, L: Dialect>(
        &self,
        stage: &'a crate::StageInfo<L>,
    ) -> &'a Option<StatementParent> {
        &self.expect_info(stage).parent
    }

    /// The statement owning the body this statement is in, or `None` for a
    /// top-level or dead statement.
    pub fn owner<L: Dialect>(&self, stage: &crate::StageInfo<L>) -> Option<Statement> {
        match self.get_info(stage)?.parent? {
            StatementParent::Block(block) => match block.get_info(stage)?.parent()? {
                crate::BlockParent::CFG(cfg) => cfg.get_info(stage)?.parent,
                crate::BlockParent::Statement(owner) => Some(owner),
            },
            StatementParent::DiGraph(graph) => graph.get_info(stage)?.parent(),
            StatementParent::UnGraph(graph) => graph.get_info(stage)?.parent(),
            StatementParent::Module(_) => None,
        }
    }

    /// The module containing this statement, directly or through its owners.
    /// Returns `None` for a dead statement or one outside any module.
    pub fn enclosing_module<L: Dialect>(&self, stage: &crate::StageInfo<L>) -> Option<Module> {
        let mut statement = *self;
        loop {
            if let StatementParent::Module(module) = statement.get_info(stage)?.parent? {
                return Some(module);
            }
            statement = statement.owner(stage)?;
        }
    }

    /// Whether this statement is `ancestor` or nested in one of its bodies,
    /// at any depth.
    pub fn is_within<L: Dialect>(&self, stage: &crate::StageInfo<L>, ancestor: Statement) -> bool {
        let mut current = Some(*self);
        while let Some(stmt) = current {
            if stmt == ancestor {
                return true;
            }
            current = stmt.owner(stage);
        }
        false
    }

    /// The next link in the parent block's non-terminator chain.
    ///
    /// `None` after the last non-terminator, even when a terminator follows.
    /// For similar behavior including the terminator, use
    /// [`Block::next_statement`](crate::Block::next_statement).
    pub fn next<'a, L: Dialect>(&self, stage: &'a crate::StageInfo<L>) -> &'a Option<Statement> {
        &self.expect_info(stage).node.next
    }

    /// The previous link in the parent block's non-terminator chain.
    ///
    /// Always `None` on the terminator. For similar behavior including the
    /// terminator, use
    /// [`Block::previous_statement`](crate::Block::previous_statement).
    pub fn prev<'a, L: Dialect>(&self, stage: &'a crate::StageInfo<L>) -> &'a Option<Statement> {
        &self.expect_info(stage).node.prev
    }

    pub fn definition<'a, L: Dialect>(&self, stage: &'a crate::StageInfo<L>) -> &'a L {
        &self.expect_info(stage).definition
    }
}

impl<L: Dialect> GetInfo<L> for Statement {
    type Info = Item<StatementInfo<L>>;

    fn get_info<'a>(&self, stage: &'a crate::StageInfo<L>) -> Option<&'a Self::Info> {
        stage.statements.get(*self)
    }

    fn expect_info<'a>(&self, stage: &'a crate::StageInfo<L>) -> &'a Self::Info {
        self.get_info(stage)
            .unwrap_or_else(|| crate::arena::missing_info(*self))
    }
}

impl<L: Dialect> GetInfoMut<L> for Statement {
    fn get_info_mut<'a>(&self, stage: &'a mut crate::StageInfo<L>) -> Option<&'a mut Self::Info> {
        stage.statements.get_mut(*self)
    }
}
