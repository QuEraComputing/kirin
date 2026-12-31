//! Optional storage for dialect-local data such as interners and scratch buffers.

use crate::Dialect;
use rustc_hash::FxHashMap;
use std::any::{Any, TypeId};

type Factory = fn() -> Box<dyn Any>;

/// Resource declarations for one language, collected through `#[wraps]`.
/// Build this once, then call [Self::new_stage] for each independent stage.
///
/// ```
/// use kirin_ir::{Dialect, ResourceSchema};
///
/// type Names = Vec<String>;
///
/// #[derive(Clone, Debug, PartialEq, Dialect)]
/// #[kirin(type = u32, crate = kirin_ir, resources(Names))]
/// struct Op;
///
/// let schema = ResourceSchema::of::<Op>();
/// let mut resources = schema.new_stage();
/// let names = resources.get_mut::<Names>().unwrap();
/// names.push("entry".into());
/// assert_eq!(names.len(), 1);
/// ```
#[derive(Default)]
pub struct ResourceSchema(FxHashMap<TypeId, Factory>);

impl ResourceSchema {
    /// Collect the resources of a dialect and its wrapped dialects.
    pub fn of<L: Dialect>() -> Self {
        let mut schema = Self::default();
        L::register_resources(&mut schema);
        schema
    }

    /// Repeated declarations of the same concrete type share a single value
    /// per stage. Use distinct newtypes for independent resources.
    pub fn register<T: Default + 'static>(&mut self) {
        self.0
            .entry(TypeId::of::<T>())
            .or_insert(|| Box::new(T::default()));
    }

    /// Initialize every registered type once in a fresh store.
    pub fn new_stage(&self) -> StageResources {
        StageResources(self.0.iter().map(|(&ty, make)| (ty, make())).collect())
    }
}

/// Caller-owned resources kept alongside a stage. The caller decides when
/// to reset them. Cloning or serializing IR does not copy this storage.
///
/// Borrow once outside an inner loop. An undeclared type returns `None`.
pub struct StageResources(FxHashMap<TypeId, Box<dyn Any>>);

impl StageResources {
    pub fn get<T: 'static>(&self) -> Option<&T> {
        self.0.get(&TypeId::of::<T>())?.downcast_ref()
    }

    pub fn get_mut<T: 'static>(&mut self) -> Option<&mut T> {
        self.0.get_mut(&TypeId::of::<T>())?.downcast_mut()
    }
}
