use smallvec::SmallVec;

use crate::{
    Dialect, Symbol,
    arena::{GetInfo, GetInfoMut, Id, Item},
    identifier,
};

use super::{
    cfg::CFG,
    linked_list::{LinkedList, LinkedListNode},
    ssa::BlockArgument,
    stmt::Statement,
};

identifier! {
    /// A unique identifier for a block, used in statement declarations
    /// means the statement owns a block.
    struct Block
}

identifier! {
    /// A unique identifier for a successor block, if used in statement
    /// declarations means the statement may transfer control to the
    /// successor block.
    struct Successor
}

impl Successor {
    /// Extracts the underlying block this successor targets.
    pub fn target(self) -> Block {
        Block(self.0)
    }

    /// Creates a successor from a block identifier.
    pub fn from_block(block: Block) -> Self {
        Successor(block.0)
    }
}

impl std::fmt::Display for Block {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "^{}", self.0.raw())
    }
}

impl std::fmt::Display for Successor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "^{}", self.0.raw())
    }
}

/// The immediate structural owner of a block.
#[derive(Clone, Copy, Hash, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum BlockParent {
    /// The block belongs to a block-list control-flow body.
    CFG(CFG),
    /// The block is a single-block body owned directly by a statement.
    Statement(Statement),
}

/// Produces CFG(id) instead of CFG(CFG(id))
impl std::fmt::Debug for BlockParent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BlockParent::CFG(cfg) => write!(f, "{cfg:?}"),
            BlockParent::Statement(stmt) => write!(f, "{stmt:?}"),
        }
    }
}

/// The arena record for a [`Block`].
///
/// A block's body is its non-terminator statements followed by at most one
/// terminator. Every one of them has this block as its `parent`, but only the
/// non-terminators are linked through `prev`/`next`: `statements` summarizes
/// that chain (`tail` is the last non-terminator, `len` excludes the
/// terminator), and `terminator` points at the terminator, whose own
/// `prev`/`next` are always `None`.
#[derive(Clone, Debug, Hash, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(
    feature = "serde",
    serde(bound(
        serialize = "L::Type: serde::Serialize",
        deserialize = "L::Type: serde::Deserialize<'de>"
    ))
)]
pub struct BlockInfo<L: Dialect> {
    pub(crate) parent: Option<BlockParent>,
    pub(crate) name: Option<Symbol>,
    pub(crate) node: LinkedListNode<Block>,
    pub(crate) arguments: Vec<BlockArgument>,
    /// Reverse control-flow index: blocks whose terminators may transfer
    /// control to this block.
    ///
    /// Inline capacity 4: a straight-line block has one predecessor, an
    /// if-merge or loop header has two, and a small switch join or a loop
    /// with a couple of `break`s stays under four. Wider joins spill to the
    /// heap rather than making every block pay for the worst case.
    pub(crate) predecessors: SmallVec<[Block; 4]>,
    /// Head/tail/length summary of the non-terminator chain. Never includes
    /// `terminator`.
    pub(crate) statements: LinkedList<Statement>,
    /// The block's terminator, if any. Not linked into `statements`.
    pub(crate) terminator: Option<Statement>,
    _marker: std::marker::PhantomData<L>,
}

#[bon::bon]
impl<L: Dialect> BlockInfo<L> {
    #[builder(finish_fn = new)]
    pub(crate) fn new(
        /// The immediate CFG or statement parent of this block.
        parent: Option<BlockParent>,
        /// The name of this block.
        name: Option<Symbol>,
        /// The linked list node for this block.
        node: LinkedListNode<Block>,
        /// The arguments of this block.
        arguments: Vec<BlockArgument>,
        /// The predecessor blocks in the reverse control-flow index.
        predecessors: SmallVec<[Block; 4]>,
        /// The summary of this block's non-terminator statement chain.
        statements: Option<LinkedList<Statement>>,
        /// The terminator statement of this block, if any; not part of `statements`.
        terminator: Option<Statement>,
    ) -> Self {
        Self {
            parent,
            name,
            node,
            arguments,
            predecessors,
            statements: statements.unwrap_or_default(),
            terminator,
            _marker: std::marker::PhantomData,
        }
    }

    /// Returns the name of this block, if any.
    pub fn name(&self) -> Option<Symbol> {
        self.name
    }

    /// The CFG or statement that structurally owns this block.
    pub fn parent(&self) -> Option<BlockParent> {
        self.parent
    }

    /// This block's position among its siblings.
    pub fn node(&self) -> &LinkedListNode<Block> {
        &self.node
    }

    /// The values this block takes on entry.
    pub fn arguments(&self) -> &[BlockArgument] {
        &self.arguments
    }

    /// The blocks whose terminators may transfer control here.
    ///
    /// A derived mirror of those terminators' successor operands, so it is
    /// readable but not writable from outside the crate.
    pub fn predecessors(&self) -> &[Block] {
        &self.predecessors
    }

    /// The predecessor list's storage, for inspecting whether it spilled
    /// out of its inline capacity.
    pub fn predecessor_list(&self) -> &SmallVec<[Block; 4]> {
        &self.predecessors
    }

    /// The head/tail/length summary of this block's non-terminator statements.
    ///
    /// A derived mirror of the `prev`/`next` links on those statements. To walk
    /// the body, prefer [`Block::statements`], which follows the links.
    pub fn statements(&self) -> &LinkedList<Statement> {
        &self.statements
    }

    /// The cached pointer to this block's terminator.
    ///
    /// A derived mirror of which member statement is a terminator, not a
    /// statement separate from the body.
    pub fn terminator(&self) -> Option<Statement> {
        self.terminator
    }
}

impl<L: Dialect> GetInfo<L> for Block {
    type Info = Item<BlockInfo<L>>;

    fn get_info<'a>(&self, stage: &'a crate::StageInfo<L>) -> Option<&'a Self::Info> {
        stage.blocks.get(*self)
    }
}

impl<L: Dialect> GetInfoMut<L> for Block {
    fn get_info_mut<'a>(&self, stage: &'a mut crate::StageInfo<L>) -> Option<&'a mut Self::Info> {
        stage.blocks.get_mut(*self)
    }
}

impl<L: Dialect> GetInfo<L> for Successor {
    type Info = Item<BlockInfo<L>>;

    fn get_info<'a>(&self, stage: &'a crate::StageInfo<L>) -> Option<&'a Self::Info> {
        stage.blocks.get(self.target())
    }
}

impl<L: Dialect> GetInfoMut<L> for Successor {
    fn get_info_mut<'a>(&self, stage: &'a mut crate::StageInfo<L>) -> Option<&'a mut Self::Info> {
        stage.blocks.get_mut(self.target())
    }
}

impl Block {
    /// Iterates this block's non-terminator statements in order.
    ///
    /// The terminator is never yielded; use [`Block::terminator`] for it, or
    /// [`Block::next_statement`] to step through the whole body.
    pub fn statements<'a, L: Dialect>(
        &self,
        stage: &'a crate::StageInfo<L>,
    ) -> StatementIter<'a, L> {
        let info = self.expect_info(stage);
        StatementIter {
            head: info.statements.head,
            tail: info.statements.tail,
            len: info.statements.len,
            stage,
        }
    }

    /// Returns this block's terminator, if any.
    ///
    /// The terminator is not part of [`Block::statements`].
    pub fn terminator<L: Dialect>(&self, stage: &crate::StageInfo<L>) -> Option<Statement> {
        let info = self.expect_info(stage);
        info.terminator
    }

    /// Returns the first statement in this block.
    ///
    /// This is the head of the statements linked list, or the terminator
    /// if the linked list is empty (i.e. the block contains only a
    /// terminator).
    pub fn first_statement<L: Dialect>(&self, stage: &crate::StageInfo<L>) -> Option<Statement> {
        let info = self.expect_info(stage);
        if let Some(&head) = info.statements.head() {
            Some(head)
        } else {
            info.terminator
        }
    }

    /// Returns the last statement in this block.
    ///
    /// This is the terminator if the block has one, otherwise the last
    /// non-terminator statement (the tail of [`Block::statements`]).
    pub fn last_statement<L: Dialect>(&self, stage: &crate::StageInfo<L>) -> Option<Statement> {
        let info = self.expect_info(stage);
        info.terminator.or_else(|| info.statements.tail().copied())
    }

    /// Returns the statement after `after` in this block's body order,
    /// stepping from the last non-terminator onto the terminator. `None` if
    /// `after` is the last (terminator inclusive) statement in the block.
    pub fn next_statement<L: Dialect>(
        &self,
        stage: &crate::StageInfo<L>,
        after: Statement,
    ) -> Option<Statement> {
        let info = self.expect_info(stage);
        if info.terminator == Some(after) {
            return None;
        }
        after.next(stage).or(info.terminator)
    }

    /// Returns the statement before `before` in this block's body order,
    /// stepping from the terminator back onto the last non-terminator. `None`
    /// when `before` is the first statement in the body.
    pub fn previous_statement<L: Dialect>(
        &self,
        stage: &crate::StageInfo<L>,
        before: Statement,
    ) -> Option<Statement> {
        let info = self.expect_info(stage);
        if info.terminator == Some(before) {
            return info.statements.tail().copied();
        }
        *before.prev(stage)
    }
}

/// Iterator over a block's non-terminator statements; see [`Block::statements`].
pub struct StatementIter<'a, L: Dialect> {
    head: Option<Statement>,
    tail: Option<Statement>,
    len: usize,
    stage: &'a crate::StageInfo<L>,
}

impl<'a, L: Dialect> StatementIter<'a, L> {
    /// Iterate the statements chained in `list`.
    pub(crate) fn over(list: LinkedList<Statement>, stage: &'a crate::StageInfo<L>) -> Self {
        Self {
            head: list.head,
            tail: list.tail,
            len: list.len,
            stage,
        }
    }
}

impl<'a, L: Dialect> Iterator for StatementIter<'a, L> {
    type Item = Statement;

    fn next(&mut self) -> Option<Self::Item> {
        if let Some(head) = self.head {
            let info = head.expect_info(self.stage);
            self.len -= 1;
            if self.len == 0 {
                self.head = None;
                self.tail = None;
            } else {
                self.head = info.node.next;
            }
            Some(head)
        } else {
            None
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.len, Some(self.len))
    }
}

impl<'a, L: Dialect> DoubleEndedIterator for StatementIter<'a, L> {
    fn next_back(&mut self) -> Option<Self::Item> {
        if let Some(tail) = self.tail {
            let info = tail.expect_info(self.stage);
            self.len -= 1;
            if self.len == 0 {
                self.head = None;
                self.tail = None;
            } else {
                self.tail = info.node.prev;
            }
            Some(tail)
        } else {
            None
        }
    }
}

impl<'a, L: Dialect> ExactSizeIterator for StatementIter<'a, L> {
    fn len(&self) -> usize {
        self.len
    }
}
