use std::fmt::Debug;
use std::hash::Hash;

use crate::{Dialect, SSAValue, Symbol};

/// Statement kinds and cross-stage attribute comparison.
///
/// `#[derive(Dialect)]` generates this implementation by default. Use
/// `#[kirin(no_statement_equivalence)]` to skip the implementation and its kind
/// type, for example when a wrapped type lacks this trait or an attribute
/// lacks `PartialEq`. The generated implementation for `#[wraps]` delegates
/// to each wrapped type's `StatementEquivalence` implementation.
pub trait StatementEquivalence: Dialect {
    /// Which kind a statement is, ignoring every field.
    ///
    /// The derive generates a `<Name>Kind` type with one variant per kind of
    /// statement and none of its fields, e.g. `ArithKind::Add`. A `#[wraps]`
    /// variant holds the wrapped type's kind, as `Language::Arith(Arith<T>)`
    /// gives `LanguageKind::Arith(ArithKind::Add)`, and a `#[wraps]` struct
    /// uses the wrapped type's kind as its own.
    type Kind: Copy + Eq + Hash + Debug;

    /// The kind of this statement.
    fn kind(&self) -> Self::Kind;

    /// Whether `self` and `other` are the same kind of statement with the
    /// same attributes, comparing statements that may live in different stages.
    ///
    /// Fields that hold arena ids (results, blocks, successors and bodies)
    /// are compared by how many each holds, not by the ids, as ids from two
    /// stages never match. Pairing up the corresponding ids is left to the
    /// caller: the rewrite matcher, for one, binds each pattern operand and
    /// result to the statement's and follows the operands to their producers.
    /// Operand fields are compared through `same_arguments`, called once per
    /// operand field in field order with the field's values in `self` and in
    /// `other`, a single operand as a slice of one; comparing their lengths
    /// is the plain comparison, and the matcher accepts other lengths for a
    /// pattern list holding `wildcard.rest`.
    /// Symbols are compared through `same_symbol`, which takes a symbol of
    /// `self` and one of `other` and is expected to compare their names in
    /// the two symbol tables. Every other field is compared with `==`, so a
    /// symbol nested in such a field compares by its stage-local id.
    fn same_statement<'a>(
        &'a self,
        other: &'a Self,
        same_symbol: &mut dyn FnMut(Symbol, Symbol) -> bool,
        same_arguments: &mut dyn FnMut(&'a [SSAValue], &'a [SSAValue]) -> bool,
    ) -> bool;
}
