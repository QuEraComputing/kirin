use std::collections::HashMap;

use kirin_ir::{Function, Symbol};

use super::{BaseKind, IndexKind, Kind, StaticTerm, StaticTermId, Statics};
use crate::SigError;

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
    /// The quantifiers the statement leaves to its surrounding function.
    /// Used by call statements, to "flow-up" the implicit quantifiers of
    /// the function being called.
    pub implicit: Vec<Implicit>,
}

/// The type signature of a statement, implemented by a dialect for each of
/// its statement types.
///
/// Generic over the kinds `S` and constructors `C`, so that a dialect can
/// state its signatures for any language whose kinds and constructors
/// include its own, e.g. `impl<S, C> HasTypeSig<S, C> for Add where C:
/// From<IntStaticCon<S>>`.
pub trait HasTypeSig<S: IndexKind, C> {
    /// The signature of `self`, with its terms allocated in
    /// [`cx.statics()`](SigContext::statics). It may depend on the
    /// statement's attributes, e.g. `constant 5 : [] ⇒ [int(5)]`.
    ///
    /// A call's signature is its callee's, from
    /// [`cx.call_sig`](SigContext::call_sig), which fails while the callee
    /// is unknown. Other statements always succeed.
    fn type_sig(&self, cx: &mut SigContext<'_, S, C>) -> Result<StatementSig<S>, SigError>;

    /// Whether the statement `self` runs, is a
    /// [local unknown](StaticRole::LocalUnknown), or a
    /// [static-only](StaticRole::StaticOnly) statement. Realization replaces
    /// local unknowns with code computing the value that inference chose, and
    /// deletes static-only statements.
    ///
    /// There is no default, so that a language enum that forwards `type_sig`
    /// to the dialects it wraps cannot forget to forward the role too.
    fn role(&self) -> StaticRole;
}

/// What a call statement calls: a function, or a stage-local name for one.
///
/// Signatures are inferred per function, so a staged or specialized function
/// cannot be a callee here. A call statement with such a target returns
/// [`SigError::UnsupportedCallee`] from [`HasTypeSig::type_sig`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Callee {
    Function(Function),
    Named(Symbol),
}

/// A function's signature, as inference infers it.
///
/// Its terms belong to the [`Statics`] they were allocated in. A
/// [`SigContext`] that a call reads it from must use the same one.
///
/// The derived `PartialEq` is shallow, as [`TypeSig`]'s is.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FunctionSig<S> {
    /// One argument entry per parameter that callers write, and one result
    /// entry per returned value, each of kind `type`.
    pub sig: TypeSig<S>,
    /// The *implicit* quantifiers: those whose runtime value the function
    /// needs, though callers never write it. Inference makes a quantifier
    /// implicit for each local unknown that the function leaves to its
    /// callers.
    ///
    /// `sig` has no argument entries for implicit quantifiers. Instead,
    /// realization adds the arguments that carry their values:
    /// - the function gets one extra parameter per implicit quantifier,
    ///   appended after its ordinary parameters (those in `sig.args`), in
    ///   the order of this list, with the type [`Implicit::ty`];
    /// - each call gets the matching extra operands, appended after its
    ///   ordinary operands, holding the values its caller chose.
    ///
    /// So `sig` stays the same before and after realization: it always lists
    /// only the arguments that callers write. The arguments of the realized
    /// function are [`realized_args`](Self::realized_args).
    ///
    /// For example, nothing in `pick` determines the index of its local
    /// unknown `%u`, but its result mentions it, so `pick`'s callers choose
    /// it:
    ///
    /// ```text
    /// fn pick() {        // pick : ∀n:int. [] ⇒ [int(n)],
    ///   %u = unknown     //   implicit = [Implicit { quantifier: 0, ty: int(n) }]
    ///   ret %u
    /// }
    /// ```
    ///
    /// A caller writes `%r = call @pick()`, whose signature from
    /// [`SigContext::call_sig`] is `∀n:int. [[]] ⇒ [[int(n)]]`. If the
    /// caller determines `n = 5`, realization makes `%u` a parameter
    /// of `pick`: `fn pick(%u)`, with `%u : int(n)`. The caller's value for
    /// `n` is realized and is passed as the new argument:
    /// `%n = constant 5; %r = call @pick(%n)`.
    pub implicit: Vec<Implicit>,
}

/// An implicit quantifier of a [`FunctionSig`], and the type of the parameter
/// that realization adds for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Implicit {
    /// The quantifier, by position in the signature's `quantifiers`.
    pub quantifier: usize,
    /// The type of the added parameter, an argument entry of kind `type`
    /// under the signature's quantifiers, like the entries of `sig.args`.
    /// It is the type of the local unknown's result, e.g. `int(Bound(0))`
    /// for `pick`'s `int(n)`.
    pub ty: StaticTermId,
}

impl<S> FunctionSig<S> {
    /// The argument entries of the realized function: `sig.args`, followed
    /// by the type of each implicit parameter in order. Checking a realized
    /// body, or a realized call, uses these instead of `sig.args`.
    pub fn realized_args(&self) -> Vec<StaticTermId> {
        let implicit = self.implicit.iter().map(|implicit| implicit.ty);
        self.sig.args.iter().copied().chain(implicit).collect()
    }
}

/// Whether a statement runs, from [`HasTypeSig::role`](crate::HasTypeSig::role).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum StaticRole {
    /// The statement runs, and its signature describes what it does.
    #[default]
    Runtime,
    /// The statement introduces a local unknown, e.g. `Int X;`: its result
    /// is a value that inference must choose. Its signature is
    /// `∀n:ι. [] ⇒ [κ(n)]`, and realization replaces it with code that
    /// computes the chosen value.
    ///
    /// `ι` is a kind whose values exist at runtime: an index kind such as
    /// `int`, or `bool`. `κ` is its *carrier*, the type constructor whose
    /// values are exactly its indices, e.g. `int(n)` for kind `int`, so a
    /// value of type `κ(n)` is `n` at runtime. `type` and list kinds have
    /// no carrier, so no local unknown can stand for them.
    LocalUnknown,
    /// The statement only constrains inference, e.g. `require` or
    /// `minimize`, and has no runtime effect. Realization deletes it.
    StaticOnly,
}

/// What [`HasTypeSig::type_sig`](crate::HasTypeSig::type_sig) can see: the
/// [`Statics`] to allocate terms in and, inside a program, the signatures of
/// the functions inferred so far.
pub struct SigContext<'a, S: IndexKind, C> {
    statics: &'a mut Statics<S, C>,
    callees: Option<Callees<'a, S>>,
}

/// The functions a call can see.
struct Callees<'a, S> {
    signatures: &'a HashMap<Function, FunctionSig<S>>,
    resolve: &'a dyn Fn(Symbol) -> Option<Function>,
}

impl<'a, S: IndexKind, C> SigContext<'a, S, C> {
    /// A context inside a program: `signatures` are the functions inferred
    /// so far, and `resolve` turns a stage-local name into a function, e.g.
    /// with [`Program::resolve_function`](kirin_ir::Program::resolve_function).
    ///
    /// The terms of all `signatures` must be allocated in `statics`: a call's
    /// signature reuses the callee's term ids, and nothing detects ids that
    /// come from other statics. `signatures` holds one signature per function,
    /// so it covers a single stage.
    pub fn new(
        statics: &'a mut Statics<S, C>,
        signatures: &'a HashMap<Function, FunctionSig<S>>,
        resolve: &'a dyn Fn(Symbol) -> Option<Function>,
    ) -> Self {
        Self {
            statics,
            callees: Some(Callees {
                signatures,
                resolve,
            }),
        }
    }

    /// A context outside any program, where no function is known. Enough for
    /// every statement but a call.
    pub fn detached(statics: &'a mut Statics<S, C>) -> Self {
        Self {
            statics,
            callees: None,
        }
    }

    /// The statics to allocate the signature's terms in.
    pub fn statics(&mut self) -> &mut Statics<S, C> {
        self.statics
    }

    /// The signature of `callee`.
    pub fn callee(&self, callee: Callee) -> Result<&'a FunctionSig<S>, SigError> {
        let function = match (callee, &self.callees) {
            (Callee::Function(function), _) => function,
            (Callee::Named(symbol), Some(callees)) => {
                (callees.resolve)(symbol).ok_or(SigError::UnresolvedSymbol(symbol))?
            }
            (Callee::Named(symbol), None) => return Err(SigError::UnresolvedSymbol(symbol)),
        };
        self.callees
            .as_ref()
            .and_then(|callees| callees.signatures.get(&function))
            .ok_or(SigError::MissingCallee(function))
    }

    /// The signature of a call of `callee` (rule (Call)): the callee's
    /// signature, with its arguments packed into one `[type]` entry and its
    /// results into another, to match a call statement which has one list
    /// operand field and one list result field. The call has no blocks.
    pub fn call_sig(&mut self, callee: Callee) -> Result<StatementSig<S>, SigError> {
        let sig = &self.callee(callee)?.sig;
        // Packing an entry into a list keeps its binders, so the entries
        // need no shifting.
        let args = self
            .statics
            .alloc(StaticTerm::Seq(BaseKind::Type, sig.args.clone()));
        let results = self
            .statics
            .alloc(StaticTerm::Seq(BaseKind::Type, sig.results.clone()));
        Ok(StatementSig {
            sig: TypeSig {
                quantifiers: sig.quantifiers.clone(),
                guards: sig.guards.clone(),
                args: vec![args],
                existentials: sig.existentials.clone(),
                asserts: sig.asserts.clone(),
                results: vec![results],
            },
            blocks: vec![],
            implicit: self.callee(callee)?.implicit.clone(),
        })
    }
}
