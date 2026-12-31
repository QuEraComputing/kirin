use super::{IndexKind, Kind, StaticTermId, Statics};

/// A type signature in prenex form, for a statement, a block or a callable
/// (a statement's blocks are attached to it through [`StatementSig`]):
///  `∀ā:σ̄. B̄ ⊃ T̄ ⇒ ∃b̄:ρ̄. C̄ ∧ Ū`
///  No argument or result contains a `∀`, `∃`, `⊃` or `∧` anywhere: those go
/// in the fields above. The static arguments and witnesses a use supplies must
/// not contain one either, or the instantiated signature is no longer in
/// prenex form: `∀τ:type. [] ⇒ [τ]` applied to `∀a:int. int(a)` is not.
/// [`Statics::check_static_arg`] checks this.
///
/// - Each use instantiates the quantifiers `ā` and must prove the guards `B̄`.
/// - Each use opens the existentials `b̄` with fresh rigid variables and may
///   assume the asserts `C̄`.
/// - `args` and `results` have one entry per operand or result field of the
///   statement. An entry has kind `type` for a single value, or `[type]` for
///   a list of values (e.g. a `Vec<SSAValue>` field). A quantifier of list
///   kind, e.g. `∀τ̄:[type]`, lets one signature serve any number of values.
///   Match entries with [`ValueField`](kirin_ir::ValueField)s, not with the
///   flattened operands: in `[τ̄, ρ̄]` those do not say where `τ̄` ends.
///
/// Binders, as [`Bound`](crate::StaticTerm::Bound) indices (the innermost
/// binder is `Bound(0)`):
/// - `guards` and `args` are under the quantifiers: the last quantifier is
///   `Bound(0)` and the first is `Bound(k - 1)`;
/// - `asserts` and `results` are under the quantifiers and then the
///   existentials, so the last existential is `Bound(0)`. Instantiate them
///   with the quantifiers' arguments followed by the existentials' witnesses.
///
/// The derived `PartialEq` is shallow: it compares term ids, not the terms
/// they point to. Use [`Statics::term_eq`] to compare terms.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TypeSig<S> {
    /// The kinds `σ̄` of the quantifiers `ā`.
    pub quantifiers: Vec<Kind<S>>,
    /// The guards `B̄`, each of kind `bool`.
    pub guards: Vec<StaticTermId>,
    /// The argument types `T̄`, each of kind `type` or `[type]`.
    pub args: Vec<StaticTermId>,
    /// The kinds `ρ̄` of the existentials `b̄`.
    pub existentials: Vec<Kind<S>>,
    /// The asserts `C̄`, each of kind `bool`.
    pub asserts: Vec<StaticTermId>,
    /// The result types `Ū`, each of kind `type` or `[type]`.
    pub results: Vec<StaticTermId>,
}

/// A statement's signature together with the signatures of its blocks, e.g.
///
/// ```text
/// if : ∀τ̄:[type]. ∀b:bool. [bool(b)] ⇒ [τ̄]
///      { then: b ⊃ [] ⇒ [τ̄],  else: ¬b ⊃ [] ⇒ [τ̄] }
/// ```
///
/// Each block signature is under the statement's quantifiers (but not its
/// existentials), then the block's own quantifiers: in a block with `k` own
/// quantifiers, its last quantifier is `Bound(0)` and the statement's last
/// quantifier is `Bound(k)`. To open a block at a use of the statement,
/// [instantiate](Statics::instantiate) its terms with the statement's static
/// arguments followed by witnesses for the block's own quantifiers.
///
/// Only `Block` fields are described. `CFG` and graph bodies, and the arguments
/// a terminator passes to its successors, have no place here yet.
///
/// The derived `PartialEq` is shallow, as [`TypeSig`]'s is.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct StatementSig<S> {
    /// The statement's own signature: one argument per operand field and one
    /// result per result field.
    pub sig: TypeSig<S>,
    /// One signature per `Block` field, in
    /// [`HasBlocks::blocks`](kirin_ir::HasBlocks::blocks) order.
    ///
    /// - The arguments are the block's arguments and the results are the
    ///   values its terminator yields; each entry, `type` or `[type]`, covers
    ///   the next one or many of those values in order. A block's values are
    ///   not grouped into fields, so at most one list among the arguments, and
    ///   one among the results, may have a length that does not follow from
    ///   the statement's static arguments or the block's other entries.
    /// - The guards are what the body may assume: the statement establishes
    ///   them whenever it enters the block.
    /// - The existentials and asserts are what the body must provide: its
    ///   terminator chooses the witnesses and must prove the asserts, and the
    ///   statement may assume them.
    pub blocks: Vec<TypeSig<S>>,
}

/// The type signature of a statement, implemented by a dialect for each of
/// its statement types.
///
/// Generic over the kinds `S` and constructors `C`, so that a dialect can
/// state its signatures for any language whose kinds and constructors
/// include its own, e.g. `impl<S, C> HasTypeSig<S, C> for Add where C:
/// From<IntStaticCon<S>>`.
pub trait HasTypeSig<S: IndexKind, C> {
    /// The signature of `self`, with its terms allocated in `statics`. It may
    /// depend on the statement's attributes, e.g. `constant 5 : [] ⇒ [int(5)]`.
    fn type_sig(&self, statics: &mut Statics<S, C>) -> StatementSig<S>;
}
