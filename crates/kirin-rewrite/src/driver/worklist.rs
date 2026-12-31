use std::collections::{HashSet, VecDeque};

use kirin_ir::walk::WalkOrder;
use kirin_ir::{
    BlockParent, Dialect, GetInfo, MutationEvent, PortParent, SSAKind, SSAValue, StageInfo,
    Statement, StatementParent, Use,
};

use crate::rule::producer;

/// The statements a driver sweep still has to visit, in order.
///
/// Only statements counted as under the sweep's root are ever added: those
/// of the walk it starts from, and those created or placed under one of
/// them. One moved out of the root since can still be added; the sweep
/// skips it when it comes up. A statement is in the queue at most once:
/// pushing one already in it does nothing, so it keeps its place. Once
/// popped, it can be pushed again.
///
/// One worklist serves every sweep of a run, and every root of
/// [`RewriteDriver::run`](super::RewriteDriver::run): each statement's
/// status is kept at its arena index in one vector, which grows with the
/// arena and is never reallocated per sweep, and seeding a sweep resets
/// only the statuses the previous sweep set.
#[derive(Default)]
pub(super) struct Worklist {
    /// The walk the sweep starts from, in order.
    snapshot: Vec<Statement>,
    /// The index in `snapshot` of the next statement to visit.
    next: usize,
    /// The statements added since the sweep began, after the rest of
    /// `snapshot`.
    queue: VecDeque<Statement>,
    /// The statements [`Self::adopt`] counted under the root during the
    /// sweep: those created or placed there, and the owners counted with
    /// them.
    adopted: Vec<Statement>,
    /// The statements found not under the root by [`Self::adopt`] in the
    /// current [`Self::push_affected`] call. Valid only for that call: a
    /// later edit may attach them.
    outside: HashSet<Statement>,
    /// Scratch space for [`Self::adopt`]'s walk, kept so the walk does not
    /// allocate each time.
    route: Vec<Statement>,
    /// Each statement's status.
    status: Statuses,
    /// The sweep's root.
    root: Option<Statement>,
    /// Whether the sweep tries native rules, which may read anything around
    /// a statement, so an edit also adds owners and producers.
    native_rules_present: bool,
    /// Whether an edit since the sweep began moved statements somewhere not
    /// under the root, so a queued statement may have left the root's tree.
    move_occurred: bool,
}

/// Where a statement stands in the worklist.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Status {
    /// Not counted as under the root: not in the walk the sweep started
    /// from, and not adopted since. A statement a `CFG` splice moves under
    /// the root keeps this status.
    #[default]
    OutsideRoot,
    /// In the queue, to be visited.
    InQueue,
    /// Visited already, and not in the queue. A statement moved out of the
    /// root since keeps this status.
    Visited,
    /// Counted as under the root by [`Worklist::adopt`], on the walk up from
    /// a created or placed statement, and not added to the queue yet. A
    /// statement moved out of the root since keeps this status.
    Adopted,
}

impl Status {
    /// Whether the statement is counted as under the root: in the queue,
    /// visited or adopted. Only such statements are ever queued.
    fn is_under_root(self) -> bool {
        matches!(self, Self::InQueue | Self::Visited | Self::Adopted)
    }
}

/// Each statement's [`Status`], at its arena index. A statement past the
/// end is [`Status::OutsideRoot`].
#[derive(Default)]
struct Statuses(Vec<Status>);

impl Statuses {
    fn get(&self, stmt: Statement) -> Status {
        self.0.get(stmt.id().raw()).copied().unwrap_or_default()
    }

    /// Set `stmt`'s status, growing the vector if `stmt` is past its end.
    fn set(&mut self, stmt: Statement, status: Status) {
        let index = stmt.id().raw();
        if self.0.len() <= index {
            self.0.resize(index + 1, Status::OutsideRoot);
        }
        self.0[index] = status;
    }
}

impl Worklist {
    /// Start a sweep from the statements of the walk under `root`, `root`
    /// included, in `O`'s order, trying native rules if
    /// `native_rules_present`. The walk is a snapshot: nothing is edited
    /// while it is taken. The statuses the previous sweep set go back to
    /// [`Status::OutsideRoot`], and the statements it left in the queue, after
    /// an `interrupt`, are dropped.
    pub(super) fn seed<O: WalkOrder, L: Dialect>(
        &mut self,
        stage: &StageInfo<L>,
        root: Statement,
        native_rules_present: bool,
    ) {
        for &stmt in self.snapshot.iter().chain(&self.adopted) {
            self.status.set(stmt, Status::OutsideRoot);
        }
        self.snapshot = O::schedule(stage, root);
        self.next = 0;
        self.queue.clear();
        self.adopted.clear();
        for &stmt in &self.snapshot {
            self.status.set(stmt, Status::InQueue);
        }
        self.root = Some(root);
        self.native_rules_present = native_rules_present;
        self.move_occurred = false;
    }

    /// Whether an edit since the sweep began moved statements somewhere not
    /// under the root, so a queued statement may no longer be under it.
    pub(super) fn move_occurred(&self) -> bool {
        self.move_occurred
    }

    /// Whether `stmt` was erased, or is no longer under the root, after an
    /// edit that recorded `events`.
    pub(super) fn left_root<L: Dialect>(
        &self,
        stage: &StageInfo<L>,
        stmt: Statement,
        events: &[MutationEvent],
    ) -> bool {
        if stmt.get_info(stage).is_none() {
            return true;
        }
        // Existing code moves only by placing statements or splicing a `CFG`;
        // a replacement adopts only bodies its `Rewriter` created.
        let may_have_left = events.iter().any(|event| match *event {
            // Of the statements placed, only `stmt` itself or one with a
            // body, which may hold `stmt`, can take `stmt` with it.
            MutationEvent::PlacedStatement { stmt: placed } => {
                placed == stmt || Self::has_body(stage, placed)
            }
            MutationEvent::SplicedCfg { .. } => true,
            _ => false,
        });
        // Walk up from `stmt` only after an edit that may have moved it.
        may_have_left && self.root.is_some_and(|root| !stmt.is_within(stage, root))
    }

    /// Whether `stmt` is live and owns a body, so other statements may be
    /// nested in it.
    fn has_body<L: Dialect>(stage: &StageInfo<L>, stmt: Statement) -> bool {
        stmt.get_info(stage).is_some_and(|info| {
            let definition = info.definition();
            definition.blocks().next().is_some()
                || definition.cfgs().next().is_some()
                || definition.digraphs().next().is_some()
                || definition.ungraphs().next().is_some()
        })
    }

    /// The next statement to visit, or `None` once the worklist is empty.
    pub(super) fn pop(&mut self) -> Option<Statement> {
        let stmt = match self.snapshot.get(self.next) {
            Some(&stmt) => {
                self.next += 1;
                stmt
            }
            None => self.queue.pop_front()?,
        };
        self.status.set(stmt, Status::Visited);
        Some(stmt)
    }

    /// Add `stmt` at the back of the queue, unless it is already in it or was
    /// not counted as under the root.
    pub(super) fn push(&mut self, stmt: Statement) {
        if matches!(self.status.get(stmt), Status::Visited | Status::Adopted) {
            self.status.set(stmt, Status::InQueue);
            self.queue.push_back(stmt);
        }
    }

    /// Add the statements `events` may have given a new match: for each
    /// statement an event names as changed, replaced, created or newly
    /// placed, the statement itself and the users of its results, and with
    /// native rules also its owner and the producers of its operands, those
    /// of them counted as under the root. A
    /// [`MutationEvent::PlacedStatement`] for a statement whose status is
    /// [`Status::OutsideRoot`] (a detached statement `insert` placed, one
    /// moved in from outside the root, or one a `CFG` splice brought under
    /// it) or [`Status::Adopted`] (counted on the walk up from another
    /// statement, but never queued) counts as newly placed, as a created one
    /// does; for any other it is a move. A move or splice adds nothing. A
    /// [`MutationEvent::ChangedType`] adds the statements that read the
    /// value's type: its defining statement and its users, and with native
    /// rules the owners of the bodies that declare or yield it.
    /// It is recorded (see [`move_occurred`](Self::move_occurred)) only if it
    /// took statements out of the root's tree, and so is the placement of a
    /// newly placed statement with a body that lands outside the root: a
    /// `CFG` splice leaves the statements it brings under the root with
    /// status `OutsideRoot`, and one of them may since hold queued
    /// statements. Each destination is checked once: a splice, split or
    /// merge costs one walk up from the block it moved statements into, not
    /// one per statement. Other events add nothing; the next sweep visits
    /// what they changed.
    pub(super) fn push_affected<L: Dialect>(
        &mut self,
        stage: &StageInfo<L>,
        events: &[MutationEvent],
    ) {
        // Move destinations found to stay under the root, so there is one
        // ancestor walk per destination. An entry never goes stale: a
        // destination can only leave the root if an ancestor moves out, and
        // that move's own check sets `move_occurred`.
        let mut inside_root: HashSet<StatementParent> = HashSet::new();
        self.outside.clear();
        for event in events {
            match *event {
                MutationEvent::CreatedStatement { stmt } => {
                    self.adopt(stage, stmt);
                    self.push_neighbors(stage, stmt);
                }
                MutationEvent::ChangedOperands { stmt }
                | MutationEvent::ReplacedStatement { stmt } => self.push_neighbors(stage, stmt),
                MutationEvent::ChangedType { value } => self.push_retyped(stage, value),
                MutationEvent::PlacedStatement { stmt } => {
                    let newly_placed =
                        matches!(self.status.get(stmt), Status::OutsideRoot | Status::Adopted);
                    if newly_placed {
                        self.adopt(stage, stmt);
                        self.push_neighbors(stage, stmt);
                    }
                    // A newly placed statement without a body holds nothing
                    // queued. One with a body may: a `CFG` splice brings
                    // statements under the root without adopting them, and a
                    // queued statement may have been moved into one since.
                    if newly_placed && !Self::has_body(stage, stmt) {
                        continue;
                    }
                    // Already set: the sweep checks each statement it takes off the
                    // worklist against the root.
                    if self.move_occurred {
                        continue;
                    }
                    // Erased since it moved: the sweep skips it when it comes up.
                    if stmt.get_info(stage).is_none() {
                        continue;
                    }
                    // The root moving takes nothing out of its own tree.
                    if Some(stmt) == self.root {
                        continue;
                    }
                    // The block or graph it was moved into.
                    let Some(dest) = *stmt.parent(stage) else {
                        continue;
                    };
                    // Checked already in this call, and is under the root.
                    if inside_root.contains(&dest) {
                        continue;
                    }
                    // One ancestor walk: remember the destination if it is under
                    // the root, otherwise statements may have left the root.
                    if self.root.is_some_and(|root| stmt.is_within(stage, root)) {
                        inside_root.insert(dest);
                    } else {
                        self.move_occurred = true;
                    }
                }
                MutationEvent::SplicedCfg { dest, .. } => {
                    let owner = dest.get_info(stage).and_then(|info| info.parent());
                    let inside = owner
                        .zip(self.root)
                        .is_some_and(|(owner, root)| owner.is_within(stage, root));
                    if !inside {
                        self.move_occurred = true;
                    }
                }
                _ => {}
            }
        }
    }

    /// Count the created or placed `stmt` as under the root, if it lies
    /// there. The owners above it that are not counted yet, such as that of
    /// a body filled before its owner was created, are counted with it.
    /// Each is [`Status::Adopted`] until it is queued: the caller queues
    /// `stmt`, and an owner is queued by its own creation or placement,
    /// whether that event comes later in this visit or in a later one.
    fn adopt<L: Dialect>(&mut self, stage: &StageInfo<L>, stmt: Statement) {
        // Walk up through the owners until the answer is known: at a
        // statement counted under the root, at one found outside it in this
        // call, or at the top of detached or unrelated code.
        self.route.clear();
        let mut current = stmt;
        let under_root = loop {
            if self.status.get(current).is_under_root() {
                break true;
            }
            if self.outside.contains(&current) {
                break false;
            }
            self.route.push(current);
            match current.owner(stage) {
                Some(owner) => current = owner,
                None => break false,
            }
        };
        // Give every statement on the route the answer, so no later walk in
        // this call passes it again.
        if under_root {
            for &stmt in &self.route {
                self.status.set(stmt, Status::Adopted);
                self.adopted.push(stmt);
            }
        } else {
            self.outside.extend(&self.route);
        }
    }

    /// Add the statements that read the type of `value`: the statement
    /// defining it, if it is a result, and the statements using it as an
    /// operand, with native rules also their owners, the statement owning
    /// the block or graph that declares it, if it is a block argument or a
    /// port, and the statement owning each graph that yields it. A pattern
    /// rooted at a definer or user may match on the type; only a native rule
    /// reads a body's arguments, ports or yields. As in
    /// [`push_neighbors`](Self::push_neighbors), the root is never added as
    /// an owner.
    /// Nothing if `value` is not live.
    fn push_retyped<L: Dialect>(&mut self, stage: &StageInfo<L>, value: SSAValue) {
        let Some(info) = value.get_info(stage) else {
            return;
        };
        match *info.kind() {
            SSAKind::Result(stmt, _) => self.push_reader(stage, stmt),
            SSAKind::BlockArgument(block, _) => {
                let owner = block
                    .get_info(stage)
                    .and_then(|b| b.parent())
                    .and_then(|parent| match parent {
                        BlockParent::CFG(cfg) => cfg.get_info(stage).and_then(|c| c.parent()),
                        BlockParent::Statement(owner) => Some(owner),
                    });
                self.push_body_owner(owner);
            }
            SSAKind::Port(PortParent::DiGraph(graph), _) => {
                self.push_body_owner(graph.get_info(stage).and_then(|g| g.parent()));
            }
            SSAKind::Port(PortParent::UnGraph(graph), _) => {
                self.push_body_owner(graph.get_info(stage).and_then(|g| g.parent()));
            }
        }
        for site in info.uses() {
            match *site {
                Use::StatementOperand { stmt, .. } => self.push_reader(stage, stmt),
                Use::DiGraphYield { graph, .. } => {
                    self.push_body_owner(graph.get_info(stage).and_then(|g| g.parent()));
                }
            }
        }
    }

    /// Add `stmt`, which reads a retyped value, and with native rules its
    /// owner unless that is the root.
    fn push_reader<L: Dialect>(&mut self, stage: &StageInfo<L>, stmt: Statement) {
        if self.native_rules_present
            && let Some(owner) = stmt.owner(stage)
            && Some(owner) != self.root
        {
            self.push(owner);
        }
        self.push(stmt);
    }

    /// With native rules, add `owner`, the statement owning a body that
    /// declares or yields a retyped value, unless it is the root.
    fn push_body_owner(&mut self, owner: Option<Statement>) {
        if self.native_rules_present
            && let Some(owner) = owner
            && Some(owner) != self.root
        {
            self.push(owner);
        }
    }

    /// Add `stmt`'s owner, the producers of its operands, `stmt` itself and
    /// the users of its results, top-down, as the walk visits them. Nothing
    /// if `stmt` is not live.
    ///
    /// The owner and the producers are added only if native rules are
    /// present. A pattern matches down from its root into producers, never
    /// into users or bodies, so an edit gives neither a new pattern match.
    /// The owner is never added if it is the root: visiting the root again
    /// would run its block rules over its whole body again, and the next
    /// sweep starts at the root anyway.
    fn push_neighbors<L: Dialect>(&mut self, stage: &StageInfo<L>, stmt: Statement) {
        let Some(info) = stmt.get_info(stage) else {
            return;
        };
        let definition = info.definition();
        if self.native_rules_present {
            if let Some(owner) = stmt.owner(stage)
                && Some(owner) != self.root
            {
                self.push(owner);
            }
            for &operand in definition.arguments() {
                if let Some(producer) = producer(stage, operand) {
                    self.push(producer);
                }
            }
        }
        self.push(stmt);
        for &result in definition.results() {
            let Some(value) = SSAValue::from(result).get_info(stage) else {
                continue;
            };
            for site in value.uses() {
                if let Use::StatementOperand { stmt: user, .. } = *site {
                    self.push(user);
                }
            }
        }
    }
}
