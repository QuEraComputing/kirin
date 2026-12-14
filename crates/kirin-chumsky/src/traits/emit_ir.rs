use kirin_ir::{BuilderSSAInfo, BuilderSSAKind, BuilderStageInfo, Dialect};
use rustc_hash::FxHashMap;

/// Error type for IR emission from parsed AST nodes.
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum EmitError {
    /// An SSA value was referenced but never defined.
    UndefinedSSA(String),
    /// A block label was referenced but never defined.
    UndefinedBlock(String),
    /// An SSA name was defined more than once in the same scope.
    DuplicateSSA(String),
    /// A block name was defined more than once in the same scope.
    DuplicateBlock(String),
    /// A custom error from dialect-specific emit logic.
    Custom(String),
}

impl std::fmt::Display for EmitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EmitError::UndefinedSSA(name) => write!(f, "undefined SSA value: %{name}"),
            EmitError::UndefinedBlock(name) => write!(f, "undefined block: ^{name}"),
            EmitError::DuplicateSSA(name) => {
                write!(f, "duplicate SSA definition in same scope: %{name}")
            }
            EmitError::DuplicateBlock(name) => {
                write!(f, "duplicate block definition in same scope: ^{name}")
            }
            EmitError::Custom(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for EmitError {}

/// Type-erased function that creates a forward-reference SSA.
/// Stored in `EmitContext` so that `SSAValue::emit` doesn't need a `Placeholder` bound.
type ForwardRefCreator<L> = fn(&mut BuilderStageInfo<L>, &str) -> kirin_ir::SSAValue;

/// Context for emitting IR from parsed AST, tracking name mappings.
///
/// The `stage` field is a `&mut BuilderStageInfo<L>` since emit is a build-time
/// operation that needs access to builder methods (block, cfg, ssa, etc.).
pub struct EmitContext<'a, L: Dialect> {
    pub stage: &'a mut BuilderStageInfo<L>,
    /// Scope stack for SSA name bindings. Inner scopes shadow outer ones.
    /// The stack always has at least one entry (the root scope).
    ssa_scopes: Vec<FxHashMap<String, kirin_ir::SSAValue>>,
    /// Scope stack for block name bindings. Inner scopes shadow outer ones.
    /// The stack always has at least one entry (the root scope).
    block_scopes: Vec<FxHashMap<String, kirin_ir::Block>>,
    /// When set, undefined SSA references use this function to create
    /// forward-reference placeholders. Used for graph bodies with relaxed dominance.
    forward_ref_creator: Option<ForwardRefCreator<L>>,
    /// The scope forward references are recorded in: the scope of the graph
    /// that allows them, so a reference from a nested body survives the
    /// nested body's scope.
    forward_ref_scope: usize,
    /// Forward references not yet defined, with the scope each was
    /// recorded in.
    pending_forward_refs: Vec<(String, kirin_ir::SSAValue, usize)>,
    /// The innermost isolated scope. Lookups do not search below it.
    isolated_from: usize,
    /// The isolated scopes beneath the innermost one, restored as they pop.
    outer_isolation: Vec<usize>,
    /// Function name extracted by `{:name}` context projection during parsing.
    /// The function text parser reads this after `parse_and_emit` completes.
    function_name: Option<String>,
}

impl<'a, L: Dialect> EmitContext<'a, L> {
    pub fn new(stage: &'a mut BuilderStageInfo<L>) -> Self {
        Self {
            stage,
            ssa_scopes: vec![FxHashMap::default()],
            block_scopes: vec![FxHashMap::default()],
            forward_ref_creator: None,
            forward_ref_scope: 0,
            pending_forward_refs: Vec::new(),
            isolated_from: 0,
            outer_isolation: Vec::new(),
            function_name: None,
        }
    }

    /// Push a scope that sees no outer names, for a body that may use only
    /// its own ports and the names it defines.
    pub fn push_isolated_scope(&mut self) {
        self.push_scope();
        self.outer_isolation.push(self.isolated_from);
        self.isolated_from = self.ssa_scopes.len() - 1;
    }

    /// Push a new scope onto both SSA and block scope stacks.
    ///
    /// Names registered after this call go into the new (inner) scope.
    /// Lookups search from innermost scope outward.
    pub fn push_scope(&mut self) {
        self.ssa_scopes.push(FxHashMap::default());
        self.block_scopes.push(FxHashMap::default());
    }

    /// Pop the innermost scope from both SSA and block scope stacks.
    ///
    /// All names registered in the popped scope are discarded, restoring
    /// visibility to any outer names that were shadowed.
    ///
    /// Panics if called when only the root scope remains.
    pub fn pop_scope(&mut self) {
        assert!(self.ssa_scopes.len() > 1, "cannot pop the root SSA scope");
        assert!(
            self.block_scopes.len() > 1,
            "cannot pop the root block scope"
        );
        let popped = self.ssa_scopes.len() - 1;
        self.pending_forward_refs
            .retain(|(_, _, scope)| *scope < popped);
        if self.isolated_from == popped {
            self.isolated_from = self.outer_isolation.pop().unwrap_or(0);
        }
        self.ssa_scopes.pop();
        self.block_scopes.pop();
    }

    /// Look up an SSA value by name, searching from innermost scope outward.
    pub fn lookup_ssa(&self, name: &str) -> Option<kirin_ir::SSAValue> {
        for scope in self.ssa_scopes[self.isolated_from..].iter().rev() {
            if let Some(ssa) = scope.get(name) {
                return Some(*ssa);
            }
        }
        None
    }

    /// Look up an SSA value by name. If not found and a forward-reference
    /// creator is installed (relaxed dominance mode), creates a placeholder SSA
    /// in the current (top) scope.
    ///
    /// No `Placeholder` bound needed — the bound is captured in the creator
    /// function installed by [`set_relaxed_dominance`].
    pub fn resolve_ssa(&mut self, name: &str) -> Result<kirin_ir::SSAValue, EmitError> {
        if let Some(ssa) = self.lookup_ssa(name) {
            return Ok(ssa);
        }
        if let Some(creator) = self.forward_ref_creator {
            let ssa = creator(self.stage, name);
            let scope = self.forward_ref_scope.min(self.ssa_scopes.len() - 1);
            self.ssa_scopes[scope].insert(name.to_string(), ssa);
            self.pending_forward_refs
                .push((name.to_string(), ssa, scope));
            return Ok(ssa);
        }
        Err(EmitError::UndefinedSSA(name.to_string()))
    }

    /// Enable relaxed dominance mode: undefined SSA references create
    /// forward-reference `Unresolved(Result(0))` placeholders with `ty: None`.
    ///
    /// No `Placeholder` bound needed — forward refs use `Option<L::Type>` = `None`.
    pub fn set_relaxed_dominance(&mut self, relaxed: bool) {
        let top = self.ssa_scopes.len() - 1;
        self.set_forward_references(relaxed.then_some(top));
    }

    /// Record forward references in scope `scope`, or reject them.
    pub(crate) fn set_forward_references(&mut self, scope: Option<usize>) {
        self.forward_ref_creator = scope.map(|_| create_forward_ref::<L> as ForwardRefCreator<L>);
        self.forward_ref_scope = scope.unwrap_or(0);
    }

    /// The forward reference to `name` recorded in the current scope, which
    /// a definition here resolves. A definition in a nested body does not:
    /// its name is local to that body.
    pub(crate) fn take_forward_reference(&mut self, name: &str) -> Option<kirin_ir::SSAValue> {
        let top = self.ssa_scopes.len() - 1;
        let index = self
            .pending_forward_refs
            .iter()
            .position(|(pending, _, scope)| pending == name && *scope == top)?;
        Some(self.pending_forward_refs.remove(index).1)
    }

    /// Leave the current scope's forward references to `outer`, the scope
    /// of an enclosing body that allows them, where a later definition may
    /// still resolve them. Without one, the first is undefined.
    pub(crate) fn close_forward_references(
        &mut self,
        outer: Option<usize>,
    ) -> Result<(), EmitError> {
        let top = self.ssa_scopes.len() - 1;
        for (name, ssa, scope) in &mut self.pending_forward_refs {
            if *scope != top {
                continue;
            }
            match outer {
                Some(outer) if outer < top => {
                    self.ssa_scopes[outer].entry(name.clone()).or_insert(*ssa);
                    *scope = outer;
                }
                _ => return Err(EmitError::UndefinedSSA(name.clone())),
            }
        }
        Ok(())
    }

    /// The scope forward references go to, if allowed.
    pub(crate) fn forward_references(&self) -> Option<usize> {
        self.forward_ref_creator.map(|_| self.forward_ref_scope)
    }

    /// Register an SSA name in the current (top) scope.
    ///
    /// Returns an error if the name already exists in the current scope,
    /// enforcing the SSA single-assignment invariant within each scope level.
    pub fn register_ssa(&mut self, name: String, ssa: kirin_ir::SSAValue) -> Result<(), EmitError> {
        let top = self
            .ssa_scopes
            .last_mut()
            .expect("scope stack is never empty");
        if top.contains_key(&name) {
            return Err(EmitError::DuplicateSSA(name));
        }
        top.insert(name, ssa);
        Ok(())
    }

    /// Look up a block by name, searching from innermost scope outward.
    pub fn lookup_block(&self, name: &str) -> Option<kirin_ir::Block> {
        for scope in self.block_scopes[self.isolated_from..].iter().rev() {
            if let Some(block) = scope.get(name) {
                return Some(*block);
            }
        }
        None
    }

    /// Register a block name in the current (top) scope.
    ///
    /// Returns an error if the name already exists in the current scope,
    /// enforcing block name uniqueness within each scope level.
    pub fn register_block(
        &mut self,
        name: String,
        block: kirin_ir::Block,
    ) -> Result<(), EmitError> {
        let top = self
            .block_scopes
            .last_mut()
            .expect("scope stack is never empty");
        if top.contains_key(&name) {
            return Err(EmitError::DuplicateBlock(name));
        }
        top.insert(name, block);
        Ok(())
    }

    /// Set the function name (called by `{:name}` parser codegen during emit).
    pub fn set_function_name(&mut self, name: String) {
        self.function_name = Some(name);
    }

    /// Get the function name that was parsed by `{:name}` during emit.
    /// Returns `None` if the format string doesn't include `{:name}`.
    pub fn function_name(&self) -> Option<&str> {
        self.function_name.as_deref()
    }

    /// Push a new scope and return an RAII guard that pops it on drop.
    ///
    /// The returned [`ScopeGuard`] implements `DerefMut<Target = EmitContext>`,
    /// so callers use it exactly like `&mut EmitContext`. When the guard is
    /// dropped (explicitly via `drop(guard)` or at block end), `pop_scope()`
    /// runs unconditionally — even if an error caused an early return.
    ///
    /// ```ignore
    /// let mut guard = ctx.scoped();
    /// // use `guard` as `&mut EmitContext` ...
    /// drop(guard); // pop_scope() runs here
    /// // `ctx` is usable again
    /// ```
    pub fn scoped(&mut self) -> ScopeGuard<'_, 'a, L> {
        self.push_scope();
        ScopeGuard { ctx: self }
    }

    /// Enter relaxed-dominance mode and return an RAII guard that restores
    /// the previous mode on drop.
    ///
    /// The returned [`RelaxedDominanceGuard`] implements
    /// `DerefMut<Target = EmitContext>`, so callers use it exactly like
    /// `&mut EmitContext`. On drop, `set_relaxed_dominance(false)` runs
    /// unconditionally.
    ///
    /// ```ignore
    /// let mut guard = ctx.relaxed_dominance_scope();
    /// // forward SSA references are allowed ...
    /// drop(guard); // relaxed dominance disabled here
    /// ```
    pub fn relaxed_dominance_scope(&mut self) -> RelaxedDominanceGuard<'_, 'a, L> {
        self.set_relaxed_dominance(true);
        RelaxedDominanceGuard { ctx: self }
    }

    /// Return the current scope depth (number of scopes on the stack).
    ///
    /// The root scope has depth 1. Useful for assertions and tests.
    pub fn scope_depth(&self) -> usize {
        self.ssa_scopes.len()
    }

    /// Return whether relaxed-dominance mode is currently enabled.
    pub fn is_relaxed_dominance(&self) -> bool {
        self.forward_ref_creator.is_some()
    }
}

/// RAII guard that pops a scope from [`EmitContext`] when dropped.
///
/// Created by [`EmitContext::scoped`]. Implements `Deref` and `DerefMut`
/// to `EmitContext` so it can be used transparently as a context reference.
pub struct ScopeGuard<'b, 'a, L: Dialect> {
    ctx: &'b mut EmitContext<'a, L>,
}

impl<'a, L: Dialect> std::ops::Deref for ScopeGuard<'_, 'a, L> {
    type Target = EmitContext<'a, L>;

    fn deref(&self) -> &Self::Target {
        self.ctx
    }
}

impl<'a, L: Dialect> std::ops::DerefMut for ScopeGuard<'_, 'a, L> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.ctx
    }
}

impl<L: Dialect> Drop for ScopeGuard<'_, '_, L> {
    fn drop(&mut self) {
        self.ctx.pop_scope();
    }
}

/// RAII guard that disables relaxed-dominance mode on [`EmitContext`] when dropped.
///
/// Created by [`EmitContext::relaxed_dominance_scope`]. Implements `Deref`
/// and `DerefMut` to `EmitContext` so it can be used transparently.
pub struct RelaxedDominanceGuard<'b, 'a, L: Dialect> {
    ctx: &'b mut EmitContext<'a, L>,
}

impl<'a, L: Dialect> std::ops::Deref for RelaxedDominanceGuard<'_, 'a, L> {
    type Target = EmitContext<'a, L>;

    fn deref(&self) -> &Self::Target {
        self.ctx
    }
}

impl<'a, L: Dialect> std::ops::DerefMut for RelaxedDominanceGuard<'_, 'a, L> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.ctx
    }
}

impl<L: Dialect> Drop for RelaxedDominanceGuard<'_, '_, L> {
    fn drop(&mut self) {
        self.ctx.set_relaxed_dominance(false);
    }
}

/// Create a forward-reference SSA for an undefined name in relaxed dominance mode.
///
/// No `Placeholder` bound needed — uses `ty: None` via direct `SSAInfo::new`.
fn create_forward_ref<L: Dialect>(
    stage: &mut BuilderStageInfo<L>,
    name: &str,
) -> kirin_ir::SSAValue {
    let symbol = stage.symbol_table_mut().intern(name.to_string());
    let ssas = stage.ssa_arena_mut();
    let id = ssas.next_id();
    let ssa = BuilderSSAInfo::new(
        id,
        Some(symbol),
        None,
        BuilderSSAKind::Unresolved(kirin_ir::ResolutionInfo::Result(0)),
    );
    let _ = ssas.alloc(ssa);
    id
}

/// Trait for emitting IR nodes from parsed AST nodes.
pub trait EmitIR<L: Dialect> {
    type Output;
    fn emit(&self, ctx: &mut EmitContext<'_, L>) -> Result<Self::Output, EmitError>;
}

/// Marker trait for types that can be directly parsed into themselves.
///
/// This is used to provide identity conversion for types that parse directly
/// into themselves (like type lattice types and compile-time values) without
/// running into coherence issues with blanket implementations.
pub trait DirectlyParsable: Clone {}

/// Blanket implementation of EmitIR for types that implement DirectlyParsable.
///
/// This allows types to emit to themselves (identity conversion),
/// which is useful for type lattices and compile-time value types.
impl<T, L> EmitIR<L> for T
where
    L: Dialect,
    T: DirectlyParsable,
{
    type Output = T;

    fn emit(&self, _ctx: &mut EmitContext<'_, L>) -> Result<Self::Output, EmitError> {
        Ok(self.clone())
    }
}
