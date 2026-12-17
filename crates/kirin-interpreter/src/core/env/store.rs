use std::collections::HashMap;
use std::fmt;
use std::hash::Hash;

use kirin_ir::{Arena, HasBottom, Id, Identifier, Lattice};

use crate::{FactStore, InterpreterError, LatticeAnchor};

/// A handle to one allocated environment. The owning engine controls its
/// lifetime; the handle stays invalid once freed, because indices are never
/// reused.
///
/// Valid handles come only from [`EnvStore`]'s arena. The public
/// `From<Id>` conversion exists because [`Arena`] requires it; converting any
/// other id yields a handle that names no particular environment.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct EnvIndex(Id);

impl EnvIndex {
    pub fn raw(self) -> usize {
        self.0.raw()
    }
}

/// Prints `EnvIndex(n)`, the same as before the index wrapped an arena [`Id`].
impl fmt::Debug for EnvIndex {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "EnvIndex({})", self.raw())
    }
}

/// Required by [`Identifier`] so [`EnvStore`] can keep environments in an
/// [`Arena`]. Only ids that arena allocated are meaningful handles.
impl From<Id> for EnvIndex {
    fn from(id: Id) -> Self {
        Self(id)
    }
}

impl From<EnvIndex> for Id {
    fn from(index: EnvIndex) -> Self {
        index.0
    }
}

impl Identifier for EnvIndex {}

/// One allocated environment: its facts, plus the context key it is registered
/// under, if any. Keeping the key next to the facts is what lets
/// [`EnvStore::free`] drop a context association in constant time without
/// scanning either the directory or the facts.
#[derive(Clone, Debug)]
struct Environment<K, A, V>
where
    A: LatticeAnchor,
{
    key: Option<K>,
    facts: FactStore<A, V>,
}

/// Environments plus the directory that addresses them by context key.
///
/// One container owns both halves of environment identity: `K -> EnvIndex`
/// (which analysis context an environment belongs to) and
/// `EnvIndex -> FactStore<A, V>` (the facts it holds). Fact maps stay separate
/// per environment, so equal anchors under different contexts never collide.
///
/// The container knows nothing about widening, dependencies, or scheduling.
/// [`read`](Self::read) reports an absent anchor as absent rather than
/// interpreting it: what absence *means* is the engine's decision, made in
/// [`Env`](crate::Env). [`write`](Self::write) assigns and never joins; for
/// analyses, [`join`](Self::join) merges with [`Lattice::join_assign`] and
/// reports whether the fact rose, and the engine schedules dependents.
///
/// The *analysis* chooses context identity — a key `K` derived from a resolved
/// call target and its abstract arguments — and this container only maps that
/// identity to a live environment. Concrete execution has no context identity
/// at all: it allocates with [`alloc`](Self::alloc) and uses an uninhabited key
/// type, so two calls can never accidentally share an environment.
#[derive(Clone, Debug)]
pub struct EnvStore<K, A, V>
where
    A: LatticeAnchor,
{
    context_indices: HashMap<K, EnvIndex>,
    /// `free` empties the `Option` before deleting the slot: `Arena::delete`
    /// keeps a slot's data until `gc`, and a freed environment's facts must
    /// not stay in memory.
    environments: Arena<EnvIndex, Option<Environment<K, A, V>>>,
}

impl<K, A, V> Default for EnvStore<K, A, V>
where
    A: LatticeAnchor,
{
    fn default() -> Self {
        Self::new()
    }
}

impl<K, A, V> EnvStore<K, A, V>
where
    A: LatticeAnchor,
{
    pub fn new() -> Self {
        Self {
            context_indices: HashMap::new(),
            environments: Arena::default(),
        }
    }

    /// Allocate a fresh environment with no context association.
    ///
    /// Every call returns a distinct handle to a distinct, empty environment.
    ///
    /// # Errors
    /// [`InterpreterError::EnvironmentsExhausted`] once the store has handed
    /// out every index; freed indices are never reused, so they still count.
    pub fn alloc(&mut self) -> Result<EnvIndex, InterpreterError> {
        self.alloc_with(None)
    }

    /// Inspect the facts of a live environment.
    pub fn environment(&self, index: EnvIndex) -> Result<&FactStore<A, V>, InterpreterError> {
        self.environments
            .get(index)
            .and_then(|slot| (**slot).as_ref())
            .map(|environment| &environment.facts)
            .ok_or(InterpreterError::InvalidEnvIndex(index))
    }

    /// Read the value stored at `anchor`, or `None` when the anchor holds
    /// nothing.
    ///
    /// The only error is an invalid `index`, which is what keeps a dead
    /// environment distinguishable from an absent anchor.
    pub fn read(&self, index: EnvIndex, anchor: A) -> Result<Option<V>, InterpreterError>
    where
        V: Clone,
    {
        Ok(self.environment(index)?.get(anchor).cloned())
    }

    /// Assign `value` at `anchor`, replacing whatever was stored there.
    pub fn write(&mut self, index: EnvIndex, anchor: A, value: V) -> Result<(), InterpreterError> {
        self.environment_mut(index)?.set(anchor, value);
        Ok(())
    }

    /// Join `incoming` into the fact at `anchor` and report whether it rose.
    /// Absent is bottom: joining bottom into an absent anchor stores nothing.
    pub fn join(
        &mut self,
        index: EnvIndex,
        anchor: A,
        incoming: &V,
    ) -> Result<bool, InterpreterError>
    where
        V: Lattice + HasBottom + Clone,
    {
        let facts = self.environment_mut(index)?;
        Ok(match facts.get_mut(anchor.clone()) {
            Some(fact) => fact.join_assign(incoming),
            None if incoming.is_subseteq(&V::bottom()) => false,
            None => {
                facts.set(anchor, incoming.clone());
                true
            }
        })
    }

    fn alloc_with(&mut self, key: Option<K>) -> Result<EnvIndex, InterpreterError> {
        self.environments
            .try_alloc(Some(Environment {
                key,
                facts: FactStore::new(),
            }))
            .ok_or(InterpreterError::EnvironmentsExhausted)
    }

    fn environment_mut(
        &mut self,
        index: EnvIndex,
    ) -> Result<&mut FactStore<A, V>, InterpreterError> {
        self.environments
            .get_mut(index)
            .and_then(|slot| (**slot).as_mut())
            .map(|environment| &mut environment.facts)
            .ok_or(InterpreterError::InvalidEnvIndex(index))
    }
}

impl<K, A, V> EnvStore<K, A, V>
where
    K: Clone + Eq + Hash,
    A: LatticeAnchor,
{
    /// The environment registered under `key`, without allocating one.
    ///
    /// Every directory entry addresses a live environment: [`free`](Self::free)
    /// drops the association along with the environment.
    pub fn context_env(&self, key: &K) -> Option<EnvIndex> {
        self.context_indices.get(key).copied()
    }

    /// The context key `index` is registered under: the reverse of
    /// [`context_env`](Self::context_env). `None` for an unkeyed or dead
    /// environment.
    pub fn key(&self, index: EnvIndex) -> Option<&K> {
        self.environments
            .get(index)
            .and_then(|slot| (**slot).as_ref())
            .and_then(|environment| environment.key.as_ref())
    }

    /// The environment registered under `key`, allocating and registering one on
    /// first use.
    ///
    /// Equal keys share one environment for as long as it stays live; distinct
    /// keys are isolated.
    ///
    /// # Errors
    /// [`InterpreterError::EnvironmentsExhausted`] as for
    /// [`alloc`](Self::alloc), when `key` has no live environment.
    pub fn get_or_allocate(&mut self, key: K) -> Result<EnvIndex, InterpreterError> {
        if let Some(index) = self.context_env(&key) {
            return Ok(index);
        }
        let index = self.alloc_with(Some(key.clone()))?;
        self.context_indices.insert(key, index);
        Ok(index)
    }

    /// Every keyed context and its environment, each once, in no particular
    /// order. Reading each environment's own facts from here visits every
    /// context and fact once.
    pub fn contexts(&self) -> impl Iterator<Item = (&K, EnvIndex)> {
        self.context_indices
            .iter()
            .map(|(key, index)| (key, *index))
    }

    /// Retire an environment and drop its context association, if it had one.
    ///
    /// The handle stays invalid afterwards, and a later
    /// [`get_or_allocate`](Self::get_or_allocate) of the same key allocates a
    /// fresh environment rather than resurrecting this one.
    pub fn free(&mut self, index: EnvIndex) -> Result<(), InterpreterError> {
        let environment = self
            .environments
            .get_mut(index)
            .and_then(|slot| (**slot).take())
            .ok_or(InterpreterError::InvalidEnvIndex(index))?;
        let _ = self.environments.delete(index);
        if let Some(key) = environment.key {
            self.context_indices.remove(&key);
        }
        Ok(())
    }
}
