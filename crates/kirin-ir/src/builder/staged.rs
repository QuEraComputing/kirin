use super::error::{
    DuplicateSpecialization, InterfaceMismatch, SpecializeError, StagedFunctionConflictKind,
    StagedFunctionError,
};
use super::stage_info::BuilderStageInfo;

use crate::Dialect;
use crate::node::symbol::GlobalSymbol;
use crate::node::*;
use crate::signature::{HasSignature, Signature, SignatureSemantics};

// Successors can share a target. Only owned bodies must be distinct.
fn check_distinct_bodies(bodies: &[impl crate::Identifier]) {
    let mut seen = rustc_hash::FxHashSet::default();
    let duplicate = match bodies {
        [] | [_] => None,
        [a, b] => (a == b).then_some(a),
        _ => bodies.iter().find(|&body| !seen.insert(body)),
    };
    if let Some(body) = duplicate {
        panic!("{body:?} is listed twice. Build a separate body for each field.");
    }
}

#[derive(Clone, Copy)]
enum PlaceholderKind {
    Port,
    Capture,
    BlockArgument,
}

/// Builder for creating placeholder SSA values that reference graph ports,
/// captures, or block arguments by index or name.
///
/// Created by [`BuilderStageInfo::graph_port`], [`BuilderStageInfo::graph_capture`],
/// or [`BuilderStageInfo::block_argument`]. Finalize with `.index(n)` or `.name("x")`.
pub struct PlaceholderBuilder<'a, L: Dialect> {
    stage: &'a mut BuilderStageInfo<L>,
    kind: PlaceholderKind,
}

impl<'a, L: Dialect> PlaceholderBuilder<'a, L> {
    fn make_ssa_kind(&self, key: BuilderKey) -> BuilderSSAKind {
        let info = match self.kind {
            PlaceholderKind::Port => ResolutionInfo::Port(key),
            PlaceholderKind::Capture => ResolutionInfo::Capture(key),
            PlaceholderKind::BlockArgument => ResolutionInfo::BlockArgument(key),
        };
        BuilderSSAKind::Unresolved(info)
    }

    /// Look up by positional index.
    pub fn index(self, index: usize) -> SSAValue {
        let kind = self.make_ssa_kind(BuilderKey::Index(index));
        self.stage
            .ssas
            .alloc(|id| BuilderSSAInfo::new(id, None, None, kind))
    }

    /// Look up by name (matched against the builder's `.port_name()` / `.arg_name()` / `.capture_name()` declarations).
    pub fn name(self, name: &str) -> SSAValue {
        let symbol = self.stage.nodes.symbols.intern(name.to_string());
        let kind = self.make_ssa_kind(BuilderKey::Named(symbol));
        self.stage
            .ssas
            .alloc(|id| BuilderSSAInfo::new(id, None, None, kind))
    }
}

#[bon::bon]
impl<L: Dialect> BuilderStageInfo<L> {
    /// Create a new SSA value with a type and kind.
    ///
    /// Usually created implicitly by block/graph builders. Direct use is for
    /// test SSAs or pre-allocated results before their parent statement exists.
    #[builder(finish_fn = new)]
    pub fn ssa(
        &mut self,
        #[builder(into)] name: Option<String>,
        ty: L::Type,
        kind: BuilderSSAKind,
    ) -> SSAValue {
        self.alloc_ssa(name, Some(ty), kind)
    }

    /// Create a new SSA value whose type is not known yet, such as a forward
    /// reference or a result whose definition sets its type later.
    ///
    /// Set its type through [`new_ssa_mut`](Self::new_ssa_mut) before the
    /// session ends: a value still untyped then fails finalization with
    /// [`FinalizeError::MissingType`](crate::FinalizeError::MissingType).
    /// Prefer [`ssa`](Self::ssa) whenever the type is known.
    #[builder(finish_fn = new)]
    pub fn untyped_ssa(
        &mut self,
        #[builder(into)] name: Option<String>,
        kind: BuilderSSAKind,
    ) -> SSAValue {
        self.alloc_ssa(name, None, kind)
    }

    fn alloc_ssa(
        &mut self,
        name: Option<String>,
        ty: Option<L::Type>,
        kind: BuilderSSAKind,
    ) -> SSAValue {
        let name = name.map(|n| self.nodes.symbols.intern(n));
        self.ssas
            .alloc(|id| BuilderSSAInfo::new(id, name, ty, kind))
    }

    /// Create a placeholder for a block argument, resolved when the block is built.
    ///
    /// A placeholder is single-use: building the block that uses it deletes it,
    /// so using the same placeholder in a second block panics. Create a fresh
    /// one per block.
    pub fn block_argument(&mut self) -> PlaceholderBuilder<'_, L> {
        PlaceholderBuilder {
            stage: self,
            kind: PlaceholderKind::BlockArgument,
        }
    }

    /// Create a placeholder for a graph edge port, resolved when the graph is built.
    ///
    /// Single-use, like [`block_argument`](Self::block_argument): create a fresh
    /// one per graph.
    pub fn graph_port(&mut self) -> PlaceholderBuilder<'_, L> {
        PlaceholderBuilder {
            stage: self,
            kind: PlaceholderKind::Port,
        }
    }

    /// Create a placeholder for a graph capture, resolved when the graph is built.
    ///
    /// Single-use, like [`block_argument`](Self::block_argument): create a fresh
    /// one per graph.
    pub fn graph_capture(&mut self) -> PlaceholderBuilder<'_, L> {
        PlaceholderBuilder {
            stage: self,
            kind: PlaceholderKind::Capture,
        }
    }

    /// Create a statement from a dialect definition.
    ///
    /// Each result placeholder in the definition (see
    /// [`statement_result`](Self::statement_result)) is bound to this statement,
    /// at its position in the definition's result list.
    ///
    /// # Panics
    ///
    /// Panics if a result is not allocated yet, already belongs to another
    /// statement or to another position, or is not a result placeholder.
    /// Panics if the definition lists the same owned body twice.
    #[builder(finish_fn = new)]
    pub fn statement(&mut self, #[builder(into)] definition: L) -> Statement {
        let id = self.statements.next_id();
        let owned_blocks: Vec<Block> = definition.blocks().copied().collect();
        let owned_cfgs: Vec<CFG> = definition.cfgs().copied().collect();
        let owned_digraphs: Vec<DiGraph> = definition.digraphs().copied().collect();
        let owned_ungraphs: Vec<UnGraph> = definition.ungraphs().copied().collect();

        check_distinct_bodies(&owned_blocks);
        check_distinct_bodies(&owned_cfgs);
        check_distinct_bodies(&owned_digraphs);
        check_distinct_bodies(&owned_ungraphs);

        for &block in &owned_blocks {
            let parent = self.blocks[block].parent;
            assert!(
                parent.is_none() || parent == Some(BlockParent::Statement(id)),
                "Block `{block}` already has a different parent"
            );
        }
        for &cfg in &owned_cfgs {
            let parent = self.cfgs[cfg].parent;
            assert!(
                parent.is_none() || parent == Some(id),
                "CFG `{cfg:?}` already has a different parent"
            );
        }
        for &graph in &owned_digraphs {
            let parent = self.digraphs[graph].parent;
            assert!(
                parent.is_none() || parent == Some(id),
                "DiGraph `{graph:?}` already has a different parent"
            );
        }
        for &graph in &owned_ungraphs {
            let parent = self.ungraphs[graph].parent;
            assert!(
                parent.is_none() || parent == Some(id),
                "UnGraph `{graph:?}` already has a different parent"
            );
        }

        let statement = StatementInfo {
            node: LinkedListNode::new(id),
            parent: None,
            definition,
        };
        let _ = self.nodes.statements.alloc(statement);

        for block in owned_blocks {
            self.nodes.blocks[block].parent = Some(BlockParent::Statement(id));
        }
        for cfg in owned_cfgs {
            self.nodes.cfgs[cfg].parent = Some(id);
        }
        for graph in owned_digraphs {
            self.nodes.digraphs[graph].parent = Some(id);
        }
        for graph in owned_ungraphs {
            self.nodes.ungraphs[graph].parent = Some(id);
        }

        // Bind each result to this statement at its position in the result
        // list. Borrow the two arenas separately: collecting these references
        // into a Vec of smaller SSA IDs can allocate once per statement.
        for (position, &result) in self.nodes.statements[id].definition.results().enumerate() {
            let ssa = SSAValue::from(result);
            let Some(info) = self.ssas.new_mut(ssa) else {
                if self.ssas.get(ssa).is_none() {
                    panic!(
                        "result `{ssa}` at position {position} of statement `{id:?}` is not allocated"
                    );
                }
                panic!(
                    "result `{ssa}` at position {position} of statement `{id:?}` already belongs to a finished statement"
                );
            };
            match info.kind {
                BuilderSSAKind::Unresolved(ResolutionInfo::Result) => {
                    info.kind = BuilderSSAKind::Result(id, position);
                }
                BuilderSSAKind::Result(owner, index) if owner == id && index == position => {}
                kind => panic!(
                    "result `{ssa}` at position {position} of statement `{id:?}` is already {kind:?}"
                ),
            }
        }

        id
    }

    /// Create a new staged function.
    ///
    /// `signature` is the interface the function exposes at this stage. The
    /// staged function owns it; each specialization added later declares its
    /// own signature on its definition statement and must have the same
    /// shape.
    #[builder(finish_fn = new)]
    pub fn staged_function(
        &mut self,
        name: Option<GlobalSymbol>,
        signature: Signature<L::Type>,
        backedges: Option<Vec<StagedFunction>>,
    ) -> Result<StagedFunction, StagedFunctionError<L>> {
        let sig = signature;

        if name.is_some() {
            let same_name: Vec<_> = self
                .staged_functions
                .iter()
                .filter(|item| {
                    let info: &StagedFunctionInfo<L> = item;
                    !info.invalidated && info.name == name
                })
                .map(|item| item.id)
                .collect();

            let duplicate_signature: Vec<_> = same_name
                .iter()
                .copied()
                .filter(|id| self.staged_functions[*id].signature() == &sig)
                .collect();

            if !duplicate_signature.is_empty() {
                return Err(StagedFunctionError {
                    conflict_kind: StagedFunctionConflictKind::DuplicateSignature,
                    name,
                    signature: Box::new(sig),
                    conflicting: duplicate_signature,
                    backedges: backedges.unwrap_or_default(),
                });
            }

            if self.staged_name_policy == StagedNamePolicy::SingleInterface {
                let signature_mismatch: Vec<_> = same_name
                    .into_iter()
                    .filter(|id| self.staged_functions[*id].signature() != &sig)
                    .collect();

                if !signature_mismatch.is_empty() {
                    return Err(StagedFunctionError {
                        conflict_kind:
                            StagedFunctionConflictKind::SignatureMismatchUnderSingleInterface,
                        name,
                        signature: Box::new(sig),
                        conflicting: signature_mismatch,
                        backedges: backedges.unwrap_or_default(),
                    });
                }
            }
        }

        let id = self.staged_functions.next_id();
        let staged_function = StagedFunctionInfo {
            id,
            name,
            signature: sig,
            specializations: Vec::new(),
            backedges: backedges.unwrap_or_default(),
            invalidated: false,
        };
        let _ = self.nodes.staged_functions.alloc(staged_function);
        Ok(id)
    }

    /// Add a specialization of `func` whose definition is `definition`.
    ///
    /// The definition statement owns the specialization's signature (see
    /// [`HasSignature`]); nothing is passed separately and nothing is stored
    /// on the specialization.
    ///
    /// # Errors
    ///
    /// - [`SpecializeError::UnknownDefinition`] if `definition` is not a
    ///   statement of this stage.
    /// - [`SpecializeError::MissingSignature`] if `definition` declares no
    ///   signature.
    /// - [`SpecializeError::InterfaceMismatch`] if its parameter or return
    ///   count differs from the staged function's interface.
    /// - [`SpecializeError::NotARefinement`] if the dialect's
    ///   [`Signatures`](Dialect::Signatures) says the signature does not
    ///   [refine](SignatureSemantics::refines) the interface.
    /// - [`SpecializeError::Duplicate`] if a live specialization already has
    ///   an equal signature.
    #[builder(finish_fn = new)]
    pub fn specialize(
        &mut self,
        #[builder(name = staged_func)] func: StagedFunction,
        #[builder(into)] definition: Statement,
        backedges: Option<Vec<SpecializedFunction>>,
    ) -> Result<SpecializedFunction, SpecializeError>
    where
        L: HasSignature<L>,
    {
        let staged_function_info = &self.staged_functions[func];
        if staged_function_info.is_invalidated() {
            return Err(SpecializeError::InvalidatedStagedFunction(func));
        }

        let Some(definition_info) = self.statements.get(definition) else {
            return Err(SpecializeError::UnknownDefinition(definition));
        };
        let Some(signature) = definition_info.definition.signature() else {
            return Err(SpecializeError::MissingSignature(definition));
        };

        let interface = &staged_function_info.signature;
        if signature.params().len() != interface.params().len()
            || signature.rets().len() != interface.rets().len()
        {
            return Err(SpecializeError::InterfaceMismatch(InterfaceMismatch {
                staged_function: func,
                definition,
                params: (interface.params().len(), signature.params().len()),
                rets: (interface.rets().len(), signature.rets().len()),
            }));
        }

        if !L::Signatures::refines(signature, interface) {
            return Err(SpecializeError::NotARefinement {
                staged_function: func,
                definition,
            });
        }

        let conflicting: Vec<SpecializedFunction> = staged_function_info
            .specializations
            .iter()
            .filter(|s| !s.is_invalidated())
            .filter(|s| {
                self.statements
                    .get(*s.definition())
                    .and_then(|info| info.definition.signature())
                    == Some(signature)
            })
            .map(|s| s.id())
            .collect();

        if !conflicting.is_empty() {
            return Err(SpecializeError::Duplicate(DuplicateSpecialization {
                staged_function: func,
                conflicting,
                definition,
                backedges,
            }));
        }

        let staged_function_info = &mut self.nodes.staged_functions[func];
        let id = SpecializedFunction(func, staged_function_info.specializations.len());

        let specialized_function = SpecializedFunctionInfo::builder()
            .id(id)
            .definition(definition)
            .maybe_backedges(backedges)
            .new();
        staged_function_info
            .specializations
            .push(specialized_function);
        Ok(id)
    }
}
