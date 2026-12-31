mod arena;
mod body;
mod builder;
mod comptime;
mod derived;
pub mod embed;
mod fields;
mod intern;
mod language;
mod lattice;
mod module_symbols;
mod node;
mod product;
mod program;
mod project;
mod resources;
mod rewrite;
mod signature;
mod stage;
mod statement_equivalence;
#[cfg(test)]
mod testing;

/// Queries from the IRContext.
pub mod query;

/// Traversal orders for rewrite drivers.
pub use rewrite::walk;

pub use arena::{Arena, GetInfo, Id, Identifier, Item};
pub use body::{Body, HasCallableBody};
pub use builder::error::{
    DuplicateSpecialization, InterfaceMismatch, ProgramError, ProgramStagedError, SpecializeError,
    StagedFunctionConflictKind, StagedFunctionError, UnknownSpecialization,
};
pub use builder::{
    AsBuildStage, Builder, BuilderStageInfo, FinalizeError, SSAMut, SSARef, Savepoint,
    SymbolTableMut,
};
pub use comptime::{CompileTimeValue, Placeholder, TypeResolution, Typeof};
pub use derived::{
    BlockBody, ChainDefect, ChainFinding, DanglingParent, DeriveError, Finding, Mismatch,
    VerifyError, verify_derived,
};
pub use embed::Embed;
pub use fields::{HasArgumentFields, HasResultFields, ValueField};
pub use intern::InternTable;
pub use language::{
    BranchStatement, Dialect, HasArguments, HasArgumentsMut, HasBlocks, HasBlocksMut, HasCFG,
    HasCFGMut, HasDigraphs, HasDigraphsMut, HasResults, HasResultsMut, HasSuccessors,
    HasSuccessorsMut, HasSymbols, HasSymbolsMut, HasUngraphs, HasUngraphsMut, IsConstant, IsEdge,
    IsPure, IsSpeculatable, IsTerminator, ResultsFromYields, YieldsIntoResults,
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
pub use resources::{ResourceSchema, StageResources};
pub use rewrite::{
    IRMap, Incoming, InsertionPoint, MutationEvent, QuarantineCause, Quarantined, RewriteError,
    Rewriter,
};
pub use signature::{
    ExactSemantics, HasSignature, LatticeSemantics, ShapeSemantics, Signature, SignatureCmp,
    SignatureSemantics,
};
#[doc(hidden)]
pub use smallvec::smallvec as __smallvec;
pub use stage::{
    HasStageInfo, ListStorage, StageAction, StageActionMut, StageArenas, StageDispatch,
    StageDispatchMiss, StageDispatchMut, StageDispatchRequiredError, StageInfo, StageMeta,
    StagePassError, StageStatus, SupportsStageDispatch, SupportsStageDispatchMut,
};
pub use statement_equivalence::StatementEquivalence;

/// Re-exports of the most commonly used types for dialect authors.
pub mod prelude {
    pub use crate::{
        Block, Body, BranchStatement, Builder, BuilderStageInfo, CFG, CompileStage, Dialect,
        Function, GetInfo, HasCallableBody, HasSignature, HasStageInfo, Program, ResultValue,
        SSAValue, Signature, SignatureSemantics, StageInfo, StageMeta, Statement,
    };
    pub use crate::{
        CompileTimeValue, Embed, HasProduct, Placeholder, Product, Project, ProjectError,
        TryProject, TryProjectTo, TypeResolution, Typeof,
    };
}

#[cfg(feature = "derive")]
pub use kirin_derive_ir::{
    Dialect, HasArgumentFields, HasArguments, HasArgumentsMut, HasBlocks, HasBlocksMut, HasCFG,
    HasCFGMut, HasDigraphs, HasDigraphsMut, HasModuleSymbols, HasResultFields, HasResults,
    HasResultsMut, HasSuccessors, HasSuccessorsMut, HasSymbols, HasSymbolsMut, HasUngraphs,
    HasUngraphsMut, IsConstant, IsEdge, IsPure, IsSpeculatable, IsTerminator, LiftProject,
    ParseDispatch, StageMeta,
};
