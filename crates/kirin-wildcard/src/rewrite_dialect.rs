use std::fmt::Debug;
use std::hash::Hash;

use kirin::ir::{Dialect, Symbol};

/// What the rewrite engine needs to know about a dialect's operations,
/// beyond [`Dialect`]: which operation a statement is, and whether two
/// statements are the same operation with the same attributes.
///
/// Derive it with `#[derive(RewriteDialect)]` next to `#[derive(Dialect)]`.
/// A language composed with `#[wraps]` delegates to the types it wraps, so
/// each of them must derive it too.
pub trait RewriteDialect: Dialect {
    /// Which operation a statement is, ignoring every field.
    ///
    /// The derive generates a `<Name>Kind` type with one variant per
    /// operation and none of its fields, e.g. `ArithKind::Add`. A `#[wraps]`
    /// variant holds the wrapped type's kind, as `Language::Arith(Arith<T>)`
    /// gives `LanguageKind::Arith(ArithKind::Add)`, and a `#[wraps]` struct
    /// uses the wrapped type's kind as its own.
    type Kind: Copy + Eq + Hash + Debug;

    /// The operation this statement is.
    fn kind(&self) -> Self::Kind;

    /// Whether `self` and `other` are the same operation with the same
    /// attributes, comparing statements that may live in different stages.
    ///
    /// Fields that hold arena ids (operands, results, blocks, successors
    /// and bodies) are compared by how many each holds, not by the ids, as
    /// ids from two stages never match. Pairing up the corresponding ids is
    /// left to the caller: the rewrite matcher, for one, binds each pattern
    /// operand and result to the statement's and follows the operands to
    /// their producers.
    /// Symbols are compared through `same_symbol`, which takes a symbol of
    /// `self` and one of `other` and is expected to compare their names in
    /// the two symbol tables. Every other field is compared with `==`, so a
    /// symbol nested in such a field compares by its stage-local id.
    fn same_op(&self, other: &Self, same_symbol: &mut dyn FnMut(Symbol, Symbol) -> bool) -> bool;
}
