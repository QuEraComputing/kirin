mod arena;
mod body;
mod builder;
mod comptime;
mod derived;
mod embed;
mod intern;
mod language;
mod lattice;
mod module_symbols;
mod node;
mod product;
mod program;
mod project;
mod rewrite;
mod signature;
mod stage;
mod stmt_equivalence;
#[cfg(test)]
mod testing;

/// Queries from the IRContext.
pub mod query;

/// Traversal orders for rewrite drivers.
pub use rewrite::walk;

pub use arena::{Arena, GetInfo, Id, Identifier, Item};
pub use body::{Body, HasCallableBody};
pub use builder::error::{
    DuplicateSpecialization, ProgramError, ProgramStagedError, SpecializeError,
    StagedFunctionConflictKind, StagedFunctionError,
};
pub use builder::{AsBuildStage, BuilderStageInfo, FinalizeError};
pub use comptime::{CompileTimeValue, Placeholder, TypeResolution, Typeof};
pub use derived::{
    BlockBody, ChainDefect, ChainFinding, DanglingParent, DeriveError, Finding, Mismatch,
    VerifyError, verify_derived,
};
pub use embed::{At, DirectFrom, Embed, Via, Wraps};
pub use intern::InternTable;
pub use language::{
    BranchStmt, Dialect, HasArguments, HasArgumentsMut, HasBlocks, HasBlocksMut, HasCFG, HasCFGMut,
    HasDigraphs, HasDigraphsMut, HasResults, HasResultsMut, HasSuccessors, HasSuccessorsMut,
    HasSymbols, HasSymbolsMut, HasUngraphs, HasUngraphsMut, IsConstant, IsEdge, IsPure,
    IsSpeculatable, IsTerminator,
};
pub use lattice::{FiniteLattice, HasBottom, HasTop, Lattice, TypeLattice, Widen};
pub use module_symbols::{HasModuleSymbols, ModuleSymbolError, ModuleSymbolRef};
pub use node::{
    Block, BlockArgument, BlockInfo, BlockParent, BuilderKey, BuilderSSAInfo, BuilderSSAKind, CFG,
    CompileStage, DeletedSSAValue, DiGraph, DiGraphExtra, DiGraphInfo, Function, FunctionInfo,
    GlobalSymbol, GraphInfo, GraphMember, LinkedList, LinkedListNode, MemberRole, Module,
    ModuleInfo, Port, PortParent, ResolutionInfo, ResultValue, SSAInfo, SSAKind, SSAValue,
    SpecializedFunction, SpecializedFunctionInfo, StagedFunction, StagedFunctionInfo,
    StagedNamePolicy, Statement, StatementInfo, StatementParent, Successor, Symbol, TestSSAValue,
    UnGraph, UnGraphExtra, UnGraphInfo, UniqueLiveSpecializationError, Use,
};
pub use product::{HasProduct, Product};
pub use program::Program;
pub use project::{Project, ProjectError, TryProject, TryProjectTo};
pub use rewrite::{
    IRMap, InsertionPoint, MutationEvent, QuarantineCause, Quarantined, RewriteError, Rewriter,
};
pub use signature::{
    ExactSemantics, HasSignature, LatticeSemantics, Signature, SignatureCmp, SignatureSemantics,
};
pub use stage::{
    HasStageInfo, StageAction, StageActionMut, StageArenas, StageDispatch, StageDispatchMiss,
    StageDispatchMut, StageDispatchRequiredError, StageInfo, StageMeta, StagePassError,
    StageStatus, SupportsStageDispatch, SupportsStageDispatchMut,
};
pub use stmt_equivalence::StmtEquivalence;

/// Re-exports of the most commonly used types for dialect authors.
pub mod prelude {
    pub use crate::{
        Block, Body, BranchStmt, BuilderStageInfo, CFG, CompileStage, Dialect, Function, GetInfo,
        HasCallableBody, HasSignature, HasStageInfo, Program, ResultValue, SSAValue, Signature,
        SignatureSemantics, StageInfo, StageMeta, Statement,
    };
    pub use crate::{
        CompileTimeValue, HasProduct, Placeholder, Product, Project, ProjectError, TryProject,
        TryProjectTo, TypeResolution, Typeof,
    };
}

#[cfg(feature = "derive")]
pub use kirin_derive_ir::{
    Dialect, HasArguments, HasArgumentsMut, HasBlocks, HasBlocksMut, HasCFG, HasCFGMut,
    HasDigraphs, HasDigraphsMut, HasModuleSymbols, HasResults, HasResultsMut, HasSuccessors,
    HasSuccessorsMut, HasSymbols, HasSymbolsMut, HasUngraphs, HasUngraphsMut, IsConstant, IsEdge,
    IsPure, IsSpeculatable, IsTerminator, LiftProject, ParseDispatch, StageMeta,
};
