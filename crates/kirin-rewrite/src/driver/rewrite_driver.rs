use std::marker::PhantomData;

use kirin_ir::walk::{PreOrder, WalkOrder, WalkResult};
use kirin_ir::{
    Block, BlockParent, Dialect, GetInfo, Rewriter, StageInfo, Statement, StatementEquivalence,
};

use super::{DriverError, Match, Worklist};
use crate::rule::{NativeRule, Recipe, Rule};
use kirin_database::AnalysisCache;

use crate::{BlockRule, CheckedRule, RuleSet, StatementRule};

/// What a driver run did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RewriteSummary {
    /// Sweeps, each starting from every statement under the root, including
    /// the last one, which changed nothing.
    pub sweeps: usize,
    /// Rule applications that edited the IR.
    pub applied: usize,
    /// Statements erased by the dead-code cleanup after each sweep.
    pub erased: usize,
}

impl std::ops::AddAssign for RewriteSummary {
    fn add_assign(&mut self, other: Self) {
        self.sweeps += other.sweeps;
        self.applied += other.applied;
        self.erased += other.erased;
    }
}

/// Applies a [`RuleSet`] to IR until nothing changes.
///
/// A run is a fixpoint of sweeps. A sweep fills a worklist with the
/// statements under a root, in the walk order `O`:
/// [`PreOrder`](kirin_ir::walk::PreOrder) unless set with
/// [`walk_order`](Self::walk_order). The walk is a snapshot taken before any
/// rule runs. The sweep pops the statements one at a time, trying every rule
/// in order at each and applying each that matches.
///
/// After each statement, the edits its rules recorded as
/// [`MutationEvent`](kirin_ir::MutationEvent)s add to the worklist the
/// statements they may have given a new match: for each statement changed,
/// replaced, created or newly placed under the root, the statement itself and
/// the users of its results; for each value whose type changed, its defining
/// statement and its users. If the rule set has a [`StatementRule`] or
/// [`BlockRule`], which may read anything around a statement, also its owner,
/// unless that is the root, and the producers of its operands; a pattern rule
/// cannot gain a match there.
/// A run never hands a rule a statement outside the root's tree. If an edit
/// moves a queued statement out of that tree, the statement is not visited. If
/// a rule moves the statement it is visiting out of the tree, the rules after
/// it are not tried there. A statement still in the queue keeps its place, so
/// it is visited once, after the edit; one already visited goes to the back.
/// A created statement counts as under the root whatever order the edits
/// recorded it and its owners in, so the statements of a body filled before
/// its owner was created, such as the blocks a `create![..]` builds, are
/// added with it. Code built during one visit and attached during a later one
/// is added when it is attached, but the statements in its bodies are visited
/// from the next sweep.
/// Other edits, such as erasing a statement or changing a `CFG`, add
/// nothing: the next sweep, which starts from every statement again, sees
/// them.
///
/// When the worklist is empty, the sweep erases the dead code under the
/// root. The run ends after the first sweep that records no
/// [`MutationEvent`](kirin_ir::MutationEvent); a rule that matches but records
/// no event does not count as a change. Creating code counts even if nothing
/// places it, such as a clone the rule abandons.
///
/// Symbol attributes, the ones [`HasSymbols`](kirin_ir::HasSymbols) lists,
/// match by name through the pattern and program symbol tables, never by
/// their stage-local ids.
///
/// A rule's rewrite body may end in a walk result (see [`kirin_wildcard`]).
/// `interrupt` ends the sweep there, leaving the rest of the worklist
/// unvisited. `skip` has no effect: the sweep's walk is a snapshot, so it
/// cannot leave a statement's nested statements out. In an ordinary walk
/// (see [`kirin_ir::walk`]) it does.
///
/// An interrupted sweep counts like any other: if the run changed nothing,
/// it ends, without visiting the statements after the interrupt again. So a
/// rule should only `interrupt` after an application that edited the IR;
/// otherwise the run reports convergence although no rule in the set has
/// been tried on those statements. The driver does not check this.
///
/// Any rule may erase the statement being visited, including a pattern rule
/// erasing its root. The rules after it are not tried there.
///
/// A [`StatementRule`] is tried at every statement the sweep visits, in its
/// place in the rule list; added with [`RuleSet::add_statement_rule_for`], only
/// at statements of its kinds. It counts as applied when it edits the IR. Each
/// sweep, the driver builds a fresh copy of the rule with the recipe it was
/// added with. The copy may be handed a statement more than once in a sweep,
/// when an edit adds it to the worklist again after its visit.
///
/// A [`BlockRule`] runs, in its place in the rule list, on each block the
/// visited statement owns: its `Block`s, then the blocks of its `CFG`s. Added
/// with [`RuleSet::add_block_rule_for`], it runs only on the blocks of
/// statements of its kinds. Graph bodies are not handed to it. The blocks are
/// listed when its turn comes, so it sees the edits of the rules before it at
/// that statement. A statement visited again, such as the owner of a block
/// whose statements an edit changed, hands its blocks to the rule again. A
/// listed block an earlier copy erased or moved out of the statement is
/// skipped, and a copy erasing the statement or moving it out of the root's
/// tree leaves the remaining blocks unrun. For every block, the driver builds a
/// fresh copy of the rule with the recipe it was added with, and each block
/// whose run edits the IR counts as one application. An `interrupt` ends the
/// sweep at once, leaving the remaining blocks unrun.
///
/// Rules that keep undoing each other never reach a fixpoint. As safety
/// nets, a run still changing after [`max_sweeps`](Self::max_sweeps) sweeps
/// ([`DEFAULT_MAX_SWEEPS`](Self::DEFAULT_MAX_SWEEPS) unless set) fails with
/// [`DriverError::BudgetExhausted`], and a sweep making more than
/// [`max_rewrites_per_sweep`](Self::max_rewrites_per_sweep) rewrites
/// ([`DEFAULT_MAX_REWRITES_PER_SWEEP`](Self::DEFAULT_MAX_REWRITES_PER_SWEEP)
/// unless set) fails with [`DriverError::RewritesExhausted`], instead of
/// hanging. The limits are meant to be far above what a terminating rule
/// set needs, never a way to stop a run early.
///
/// Native rules' recipes build them from the analysis results given with
/// [`with_cache`](Self::with_cache), or from an empty cache if none was
/// given. Before its first sweep, a run checks that the cache holds every
/// result a rule [declared](crate::NativeRule::requires), and fails with
/// [`DriverError::MissingAnalysis`] otherwise.
///
/// The driver edits through the [`Rewriter`] a pass is given, so it runs
/// inside [`Program::run_pass`](kirin_ir::Program::run_pass), or inside
/// [`Database::run_pass`](kirin_database::Database::run_pass), which also hands the
/// pass the analysis results its rules require:
///
/// ```ignore
/// program.run_pass(stage, |rewriter| driver.run(rewriter))?;
/// db.run_pass(stage, rules.required(), |rewriter, cache| {
///     RewriteDriver::new(&rules).with_cache(cache).run(rewriter)
/// })?;
/// ```
pub struct RewriteDriver<'r, L: StatementEquivalence, O: WalkOrder = PreOrder> {
    rules: &'r RuleSet<L>,
    cache: &'r AnalysisCache,
    max_sweeps: usize,
    max_rewrites_per_sweep: usize,
    order: PhantomData<O>,
}

impl<'r, L: StatementEquivalence> RewriteDriver<'r, L> {
    /// A driver applying `rules` in [`PreOrder`], with the default limits.
    pub fn new(rules: &'r RuleSet<L>) -> Self {
        Self {
            rules,
            cache: AnalysisCache::empty(),
            max_sweeps: Self::DEFAULT_MAX_SWEEPS,
            max_rewrites_per_sweep: Self::DEFAULT_MAX_REWRITES_PER_SWEEP,
            order: PhantomData,
        }
    }
}

impl<'r, L: StatementEquivalence, O: WalkOrder> RewriteDriver<'r, L, O> {
    /// The sweep limit of a new driver.
    pub const DEFAULT_MAX_SWEEPS: usize = 10_000;

    /// The limit on rewrites in one sweep of a new driver.
    pub const DEFAULT_MAX_REWRITES_PER_SWEEP: usize = 100_000;

    /// Fill each sweep's worklist in the walk order `P` instead.
    pub fn walk_order<P: WalkOrder>(self) -> RewriteDriver<'r, L, P> {
        RewriteDriver {
            rules: self.rules,
            cache: self.cache,
            max_sweeps: self.max_sweeps,
            max_rewrites_per_sweep: self.max_rewrites_per_sweep,
            order: PhantomData,
        }
    }

    /// Build native rules from the analysis results in `cache`, such as the
    /// cache [`Database::run_pass`](kirin_database::Database::run_pass) hands a pass.
    pub fn with_cache(mut self, cache: &'r AnalysisCache) -> Self {
        self.cache = cache;
        self
    }

    /// Fail a run on a root still changing after `max_sweeps` sweeps.
    pub fn max_sweeps(mut self, max_sweeps: usize) -> Self {
        self.max_sweeps = max_sweeps;
        self
    }

    /// Fail a run whose sweep makes more than `max_rewrites_per_sweep`
    /// rewrites.
    pub fn max_rewrites_per_sweep(mut self, max_rewrites_per_sweep: usize) -> Self {
        self.max_rewrites_per_sweep = max_rewrites_per_sweep;
        self
    }

    /// Run on every function in the stage: the definition of each live
    /// specialization, each to its own fixpoint, in turn.
    pub fn run(&self, rewriter: &mut Rewriter<'_, L>) -> Result<RewriteSummary, DriverError> {
        let roots: Vec<Statement> = rewriter
            .stage()
            .staged_function_arena()
            .iter()
            .flat_map(|function| function.specializations())
            .filter(|specialization| !specialization.is_invalidated())
            .map(|specialization| *specialization.definition())
            .collect();
        let cache = self.checked_cache()?;
        let mut summary = RewriteSummary::default();
        let mut worklist = Worklist::default();
        for root in roots {
            summary += self.run_with(rewriter, root, &mut worklist, cache)?;
        }
        Ok(summary)
    }

    /// Run on the tree under `root` until a sweep changes nothing.
    pub fn run_at(
        &self,
        rewriter: &mut Rewriter<'_, L>,
        root: Statement,
    ) -> Result<RewriteSummary, DriverError> {
        let cache = self.checked_cache()?;
        self.run_with(rewriter, root, &mut Worklist::default(), cache)
    }

    /// The cache native rules are built from, once every rule's declared
    /// results are checked to be in it.
    fn checked_cache(&self) -> Result<&'r AnalysisCache, DriverError> {
        let cache = self.cache;
        for rule in self.rules.rules() {
            if let Some(missing) = rule
                .requirements()
                .iter()
                .find(|requirement| !requirement.is_cached_in(cache))
            {
                return Err(DriverError::MissingAnalysis {
                    rule: rule.name().to_string(),
                    analysis: missing.name(),
                });
            }
        }
        Ok(cache)
    }

    /// [`run_at`](Self::run_at), sweeping from `worklist`, which may come
    /// from an earlier run, and building native rules from `cache`.
    fn run_with(
        &self,
        rewriter: &mut Rewriter<'_, L>,
        root: Statement,
        worklist: &mut Worklist,
        cache: &AnalysisCache,
    ) -> Result<RewriteSummary, DriverError> {
        let mut summary = RewriteSummary::default();
        while summary.sweeps < self.max_sweeps {
            let applied = self.sweep(rewriter, root, worklist, cache)?;
            let erased = Self::clean_up_dead_code(rewriter, root)?;
            summary += RewriteSummary {
                sweeps: 1,
                applied,
                erased,
            };
            if applied == 0 && erased == 0 {
                return Ok(summary);
            }
        }
        Err(DriverError::BudgetExhausted {
            root,
            sweeps: summary.sweeps,
        })
    }

    /// Visit the statements under `root` from `worklist` until it is empty,
    /// applying the rules for each statement's kind, and adding
    /// what each visit's edits may affect. Returns how many applications
    /// edited the IR.
    ///
    /// An `interrupt` ends the sweep; a `skip` has no effect.
    fn sweep(
        &self,
        rewriter: &mut Rewriter<'_, L>,
        root: Statement,
        worklist: &mut Worklist,
        cache: &AnalysisCache,
    ) -> Result<usize, DriverError> {
        let mut applied = 0;
        worklist.seed::<O, L>(rewriter.stage(), root, self.rules.has_native_rules());
        let mut sweep_rules: Vec<SweepRule<'_, L>> = self
            .rules
            .rules()
            .iter()
            .map(|rule| SweepRule::new(rule, cache))
            .collect();
        while let Some(stmt) = worklist.pop() {
            // An earlier visit erased it, or moved it out of the root's tree.
            // Without a move, every queued statement is still under the root.
            if stmt.get_info(rewriter.stage()).is_none()
                || (worklist.move_occurred() && !stmt.is_within(rewriter.stage(), root))
            {
                continue;
            }
            let num_prior_events = rewriter.events().len();
            let walk_result = self.visit(
                &mut sweep_rules,
                cache,
                rewriter,
                worklist,
                stmt,
                &mut applied,
            )?;
            if applied > self.max_rewrites_per_sweep {
                return Err(DriverError::RewritesExhausted {
                    root,
                    rewrites: applied,
                });
            }
            if walk_result == WalkResult::Interrupt {
                break;
            }
            worklist.push_affected(rewriter.stage(), &rewriter.events()[num_prior_events..]);
        }
        Ok(applied)
    }

    /// Try the rules of `sweep_rules` for `stmt`'s kind (see
    /// [`RuleSet::rules_for`]) at `stmt`, in order, adding to `applied` each
    /// application that edited the IR, and return how the walk goes on.
    ///
    /// A rule replacing `stmt`'s definition with one of another kind moves the
    /// visit on to the rules of the new kind that come after it in the set;
    /// pattern rules of the old kind are no longer tried, nor earlier ones of
    /// the new kind. Going back could loop without end within one visit, as two
    /// rules turning a statement into each other's root kind would. After a
    /// `skip`, the remaining rules still run at `stmt`, and the result is
    /// `Skip`. An `interrupt` stops trying rules at once. A rule erasing
    /// `stmt`, or moving it or an ancestor out of the root's tree, ends the
    /// visit, since the later rules must not see it.
    fn visit(
        &self,
        sweep_rules: &mut [SweepRule<'r, L>],
        cache: &AnalysisCache,
        rewriter: &mut Rewriter<'_, L>,
        worklist: &Worklist,
        stmt: Statement,
        applied: &mut usize,
    ) -> Result<WalkResult, DriverError> {
        let kind_of =
            |rewriter: &Rewriter<'_, L>| stmt.expect_info(rewriter.stage()).definition().kind();
        let mut kind = kind_of(rewriter);
        let mut order = self.rules.rules_for(kind);
        // The index in `order` of the next rule to try.
        let mut next = 0;
        let mut walk_result = WalkResult::Advance;
        while let Some(&position) = order.get(next) {
            next += 1;
            let num_prior_events = rewriter.events().len();
            let rule = &mut sweep_rules[position];
            match rule.apply(self.rules, cache, rewriter, worklist, stmt, applied)? {
                WalkResult::Advance => {}
                WalkResult::Skip => walk_result = WalkResult::Skip,
                WalkResult::Interrupt => return Ok(WalkResult::Interrupt),
            }
            // Stop if the rule erased `stmt`, or moved `stmt` or one of its
            // ancestors out of the root's tree.
            if worklist.left_root(
                rewriter.stage(),
                stmt,
                &rewriter.events()[num_prior_events..],
            ) {
                break;
            }
            // A rule may have replaced `stmt`'s definition with one of
            // another kind: go on with that kind's rules after this one. The
            // lists are in set order, so a binary search finds the place.
            if rewriter.events().len() != num_prior_events {
                let new_kind = kind_of(rewriter);
                if new_kind != kind {
                    kind = new_kind;
                    order = self.rules.rules_for(kind);
                    next = order.partition_point(|&p| p <= position);
                }
            }
        }
        Ok(walk_result)
    }
}

/// A rule as one sweep holds it. Native rules of both kinds get fresh
/// copies, at different times: a statement rule one per sweep, so the sweep
/// builds it at the start and keeps it; a block rule one per block, so the
/// sweep keeps its recipe and builds a copy at each block.
enum SweepRule<'r, L: StatementEquivalence> {
    Pattern(&'r CheckedRule<L>),
    Statement {
        name: &'r str,
        rule: Box<dyn StatementRule<L>>,
    },
    Block(&'r NativeRule<Recipe<dyn BlockRule<L>>>),
}

impl<'r, L: StatementEquivalence> SweepRule<'r, L> {
    fn new(rule: &'r Rule<L>, cache: &AnalysisCache) -> Self {
        match rule {
            Rule::Pattern(rule) => SweepRule::Pattern(rule),
            Rule::Statement(native) => SweepRule::Statement {
                name: native.name(),
                rule: native.build(cache),
            },
            Rule::Block(native) => SweepRule::Block(native),
        }
    }

    /// Run the rule at `stmt`, adding to `applied` each application that
    /// edited the IR, and return how the walk goes on.
    ///
    /// A block rule runs on each block `stmt` owns, listed when its turn
    /// comes, i.e. after the previous rules ran, and skips a block an earlier
    /// copy erased or moved out of `stmt`. A `skip` from one block still runs
    /// it on `stmt`'s remaining sibling blocks; an `interrupt` stops at once,
    /// and so does a copy erasing `stmt` or moving it out of the root's tree.
    fn apply(
        &mut self,
        rules: &RuleSet<L>,
        cache: &AnalysisCache,
        rewriter: &mut Rewriter<'_, L>,
        worklist: &Worklist,
        stmt: Statement,
        applied: &mut usize,
    ) -> Result<WalkResult, DriverError> {
        let failed = |name: &str, error| DriverError::Rewrite {
            rule: name.to_string(),
            stmt,
            error,
        };
        let before = rewriter.events().len();
        let walk_result = match self {
            SweepRule::Pattern(rule) => {
                let Some(found) = Match::find(rules, rule, rewriter.stage(), stmt)? else {
                    return Ok(WalkResult::Advance);
                };
                found.apply(rules, rule, rewriter, stmt)?
            }
            SweepRule::Statement { name, rule } => rule
                .apply(rewriter, stmt)
                .map_err(|error| failed(name, error))?,
            SweepRule::Block(native) => {
                let mut walk_result = WalkResult::Advance;
                for block in owned_blocks(rewriter.stage(), stmt) {
                    // Skip a block an earlier copy erased or moved out of
                    // `stmt`. `stmt` owns a block directly, or through one of
                    // its `CFG`s.
                    let stage = rewriter.stage();
                    let owned_by_stmt = match block.get_info(stage).and_then(|info| info.parent()) {
                        Some(BlockParent::Statement(owner)) => owner == stmt,
                        Some(BlockParent::CFG(cfg)) => {
                            cfg.get_info(stage).and_then(|info| info.parent()) == Some(stmt)
                        }
                        None => false,
                    };
                    if !owned_by_stmt {
                        continue;
                    }
                    let before = rewriter.events().len();
                    let result = native
                        .build(cache)
                        .apply(rewriter, block)
                        .map_err(|error| failed(native.name(), error))?;
                    if rewriter.events().len() > before {
                        *applied += 1;
                    }
                    match result {
                        WalkResult::Advance => {}
                        WalkResult::Skip => walk_result = WalkResult::Skip,
                        WalkResult::Interrupt => return Ok(WalkResult::Interrupt),
                    }
                    // The copy erased `stmt` or moved it out of the root's
                    // tree, so the later blocks are out of reach too.
                    if worklist.left_root(rewriter.stage(), stmt, &rewriter.events()[before..]) {
                        break;
                    }
                }
                return Ok(walk_result);
            }
        };
        if rewriter.events().len() > before {
            *applied += 1;
        }
        Ok(walk_result)
    }
}

/// The blocks `stmt` owns: its `Block`s, then the blocks of its `CFG`s in
/// layout order. Empty if `stmt` is not live.
pub(super) fn owned_blocks<L: Dialect>(stage: &StageInfo<L>, stmt: Statement) -> Vec<Block> {
    let Some(info) = stmt.get_info(stage) else {
        return Vec::new();
    };
    let definition = info.definition();
    definition
        .blocks()
        .copied()
        .chain(definition.cfgs().flat_map(|cfg| cfg.blocks(stage)))
        .collect()
}
