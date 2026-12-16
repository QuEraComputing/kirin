//! Constant propagation for Kirin programs.
//!
//! This crate is intentionally small: it provides the constant-propagation
//! *lattice* ([`ConstPropValue`]) and a ready-to-run analysis alias
//! ([`ConstProp`]). Constant propagation is a **forward dataflow / forward
//! abstract interpretation** specialization of the interpreter framework: all
//! traversal, loop fixpoints, and interprocedural summarization live in the
//! forward dataflow engine
//! ([`SparseForwardInterpreter`](kirin_interpreter::SparseForwardInterpreter));
//! all transfer rules live in the dialect crates' ordinary `Interpretable` impls,
//! which are generic over the value domain and therefore apply to
//! [`ConstPropValue`] unchanged.
//!
//! ```ignore
//! use kirin_constprop::{ConstProp, ConstPropValue};
//! use kirin_interpreter::engine::CrossStageLinker;
//!
//!
//! let analyzed = ConstProp::<Stage, MyConst, MyError>::new(&program)
//!     .with_linker(CrossStageLinker)
//!     .analyze_by_name("source", "abs", [ConstPropValue::Const(value)])?;
//! let result = analyzed.response(analyzed.root());
//! ```

mod summary;
mod value;

pub use summary::{ConstPropAnalysis, ConstPropSummaryKey};
pub use value::{ConstPropValue, PartialStruct, PartialTuple};

/// Constant propagation as a
/// [`SparseForwardInterpreter`](kirin_interpreter::SparseForwardInterpreter)
/// — the forward dataflow / forward abstract-interpretation engine — instantiated
/// at the [`ConstPropValue`] lattice. It gives each distinct abstract argument
/// tuple its own summary up to a per-target budget of 64 by default, then merges
/// new tuples into a shared summary. To set the limit, pass
/// [`ConstPropAnalysis::with_budget`] to [`Self::new_with_analysis`].
///
/// The constant type `C` supplies the scalar semantics. Addition, subtraction,
/// multiplication, and negation require `num_traits` checked-operation traits;
/// overflow yields `Top` rather than panicking.
pub type ConstProp<'ir, S, C, E, Lk = kirin_interpreter::SameStageLinker> =
    kirin_interpreter::SparseForwardInterpreter<
        'ir,
        S,
        ConstPropValue<C>,
        E,
        ConstPropAnalysis<C>,
        Lk,
    >;
