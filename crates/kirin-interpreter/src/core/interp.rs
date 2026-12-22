use kirin_ir::{CompileStage, Dialect, HasBottom, HasTop, Product, SSAValue, Statement};

use crate::{
    Env, EnvIndex, InterpreterError, SemanticKey, SparseForwardEffect, SparseForwardSemantic,
};

// An engine names its semantics through [`Interp::Semantics`], a
// [`SemanticKey`] from [`semantics`](crate::semantics): [`ForwardEval`](crate::ForwardEval) is
// forward evaluation (concrete execution, constprop, interval),
// [`StrongDemand`](crate::StrongDemand) is per-value backward demand, and
// [`ClassicLiveness`](crate::ClassicLiveness) is per-point backward liveness.
// The key's [`Shape`](SemanticKey::Shape) fixes the solver mechanics.

/// The current statement location an engine is interpreting.
///
/// Engines stash this before dispatching a dialect rule so the rule can read it
/// back through [`Interp::stage`]/[`Interp::statement`]/[`Interp::index`] (and,
/// for forward rules, the SSA helpers on [`SparseForwardInterp`]).
#[derive(Clone, Copy, Debug)]
pub struct InterpLocation {
    pub stage: CompileStage,
    pub statement: Statement,
    pub index: EnvIndex,
}

/// Shared engine contract for concrete execution and analyses.
///
/// `Interp` names the value domain, error type, statement effect, and the
/// [`Semantics`](Interp::Semantics) key of an engine, and exposes the current
/// statement location. SSA storage access lives on [`Env`], and traversal lives
/// in frame types.
pub trait Interp: Sized {
    /// The value domain: concrete values for execution, lattice elements for
    /// abstract interpretation.
    type Value: Clone;
    /// The total error type of the interpreter run.
    type Error: From<InterpreterError>;
    /// The per-statement effect/result produced by this analysis.
    type Effect;
    /// The semantic key this engine runs — e.g. [`ForwardEval`](crate::ForwardEval). Dialect rules
    /// are selected by matching their [`Interpretable`](crate::Interpretable)
    /// `Semantics` parameter against this; the key's
    /// [`Shape`](SemanticKey::Shape) fixes the solver mechanics.
    type Semantics: SemanticKey;

    /// The stage the current statement belongs to.
    fn stage(&self) -> CompileStage;
    /// The statement currently being interpreted.
    fn statement(&self) -> Statement;
    /// The current SSA activation.
    fn index(&self) -> EnvIndex;
}

/// Marker trait for lattice-valued abstract interpretation engines.
///
/// This intentionally does not require forward env access, widening, or a
/// universal join API; those belong to concrete engine specializations. The
/// value domain only needs to be `Clone`; lattice operations like
/// [`HasBottom`](kirin_ir::HasBottom)/[`HasTop`](kirin_ir::HasTop) are required
/// by concrete engine specializations, not by this marker.
pub trait AbstractInterpreter: Interp {}

/// [`SparseForwardShape`](crate::SparseForwardShape)-engine flavor:
/// SSA-anchored env access plus [`SparseForwardEffect`]. The anchor is pinned to
/// [`SSAValue`] because that is what the shape *is* — a sparse-forward analysis
/// attaches its facts to SSA values — and the helpers below take SSA values
/// directly. This is the *shape-generic* engine
/// surface: env/read/write are how any sparse-forward semantics executes
/// statements, so the blanket impl below covers every engine whose
/// [`Semantics`](Interp::Semantics) is a [`SparseForwardSemantic`] —
/// [`ForwardEval`](crate::ForwardEval) today, downstream keys (e.g. a qubit-address analysis)
/// tomorrow. Rules pick their key in the `Interpretable` tag.
///
/// Dialect rules (`impl Interpretable<I, ForwardEval>`, or another
/// sparse-forward key) bound on this trait and use its SSA helpers —
/// [`read`](Self::read), [`read_many`](Self::read_many),
/// [`write`](Self::write), [`write_results`](Self::write_results) — which
/// operate on the engine's *current* activation ([`Interp::index`]). The
/// associated continuation type is exposed only because
/// [`SparseForwardEffect::Push`] carries a child; ordinary dialects do not name
/// it.
pub trait SparseForwardInterp:
    Env<Anchor = SSAValue>
    + Interp<
        Effect = SparseForwardEffect<<Self as Interp>::Value, Self::Frame, <Self as Interp>::Error>,
    >
{
    /// The engine's child-continuation representation carried by
    /// [`SparseForwardEffect::Push`].
    type Frame;

    /// Read one SSA value from the current activation.
    fn read(&self, value: impl Into<SSAValue>) -> Result<Self::Value, Self::Error> {
        self.env_read(self.index(), value.into())
    }

    /// Read a list of SSA values into a [`Product`].
    fn read_many(&self, values: &[SSAValue]) -> Result<Product<Self::Value>, Self::Error> {
        values.iter().map(|value| self.read(*value)).collect()
    }

    /// Write one SSA value into the current activation.
    fn write(&mut self, value: impl Into<SSAValue>, data: Self::Value) -> Result<(), Self::Error> {
        let index = self.index();
        self.env_write(index, value.into(), data)
    }

    /// Destructure a [`Product`] into result slots, checking arity.
    fn write_results<T: Into<SSAValue> + Copy>(
        &mut self,
        values: &[T],
        data: Product<Self::Value>,
    ) -> Result<(), Self::Error> {
        if values.len() != data.len() {
            return Err(Self::Error::from(InterpreterError::ProductArityMismatch {
                expected: values.len(),
                actual: data.len(),
            }));
        }
        for (value, data) in values.iter().zip(data) {
            self.write(*value, data)?;
        }
        Ok(())
    }

    /// Conservative rule for a statement whose semantics this engine does not
    /// model: each result is ⊥ if any operand is ⊥, and ⊤ otherwise.
    ///
    /// ⊤ is always sound. ⊥ is sound only when the value domain's ⊥ denotes no
    /// concrete value (unreached): every operand is computed before the
    /// statement runs, so a ⊥ operand then means no run reaches the statement.
    /// [`HasBottom`] promises only a least element, so a domain whose ⊥ is a
    /// reachable value (for example `Untainted` in a two-point taint lattice)
    /// must not use this. Operand values are never inspected, so a rule that
    /// can say more than ⊤ should not use this either.
    ///
    /// Only abstract engines can call it: a concrete engine has no unknown
    /// value to write. It continues to the next statement and walks no body,
    /// so it rejects terminators and statements with successors or bodies with
    /// [`InterpreterError::UnsupportedFallback`]. A call passes these checks,
    /// because its callee is a symbol, not an owned body: the fallback would
    /// make its results ⊤ without analyzing the callee, whose facts would then
    /// read as never called. A statement that transfers control to another
    /// callable needs its own rule.
    fn conservative_fallback<T: Dialect>(&mut self, stmt: &T) -> Result<Self::Effect, Self::Error>
    where
        Self: AbstractInterpreter,
        Self::Value: HasTop + HasBottom + PartialEq,
    {
        if stmt.is_terminator()
            || stmt.successors().next().is_some()
            || stmt.blocks().next().is_some()
            || stmt.cfgs().next().is_some()
            || stmt.digraphs().next().is_some()
            || stmt.ungraphs().next().is_some()
        {
            return Err(Self::Error::from(InterpreterError::UnsupportedFallback(
                self.statement(),
            )));
        }
        let mut results = stmt.results().peekable();
        if results.peek().is_none() {
            return Ok(SparseForwardEffect::Next);
        }
        let mut fact = Self::Value::top();
        for argument in stmt.arguments() {
            if self.read(*argument)? == Self::Value::bottom() {
                fact = Self::Value::bottom();
                break;
            }
        }
        for result in results {
            self.write(*result, fact.clone())?;
        }
        Ok(SparseForwardEffect::Next)
    }
}

impl<V, F, E, I> SparseForwardInterp for I
where
    I: Env<Anchor = SSAValue> + Interp<Value = V, Error = E, Effect = SparseForwardEffect<V, F, E>>,
    I::Semantics: SparseForwardSemantic,
{
    type Frame = F;
}
