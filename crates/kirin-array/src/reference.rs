use std::{
    fmt,
    sync::{Arc, Mutex},
};

use crate::{ArrayError, ArrayRefType, DenseArray};

/// A stable identity holding a ranked array. Clones share the identity.
///
/// Identity is reference counted, so a reference stored, directly or
/// indirectly, in its own contents forms a cycle that is never freed.
/// Every replacement validates each new element against the element type,
/// so it costs O(n).
#[derive(Clone)]
pub struct ArrayRef<V, T> {
    storage: Arc<Storage<V, T>>,
}

struct Storage<V, T> {
    ty: ArrayRefType<T>,
    contents: Mutex<DenseArray<V>>,
    matches_element: fn(&V, &T) -> bool,
}

impl<V, T: fmt::Display> ArrayRef<V, T> {
    pub fn new(
        ty: ArrayRefType<T>,
        initial: DenseArray<V>,
        matches_element: fn(&V, &T) -> bool,
    ) -> Result<Self, ArrayError> {
        ty.contents().validate(&initial, matches_element)?;
        Ok(Self {
            storage: Arc::new(Storage {
                ty,
                contents: Mutex::new(initial),
                matches_element,
            }),
        })
    }

    pub fn replace(&self, contents: DenseArray<V>) -> Result<(), ArrayError> {
        self.ty()
            .contents()
            .validate(&contents, self.storage.matches_element)?;
        let previous = {
            let mut current = self
                .storage
                .contents
                .lock()
                .map_err(|_| ArrayError::RefPoisoned)?;
            std::mem::replace(&mut *current, contents)
        };
        drop(previous);
        Ok(())
    }
}

impl<V, T> ArrayRef<V, T> {
    pub fn ty(&self) -> &ArrayRefType<T> {
        &self.storage.ty
    }
}

impl<V: Clone, T> ArrayRef<V, T> {
    /// Read an immutable snapshot. A later replacement leaves this value intact.
    pub fn snapshot(&self) -> Result<DenseArray<V>, ArrayError> {
        Ok(self
            .storage
            .contents
            .lock()
            .map_err(|_| ArrayError::RefPoisoned)?
            .clone())
    }
}

impl<V, T: fmt::Debug> fmt::Debug for ArrayRef<V, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ArrayRef")
            .field("ty", &self.storage.ty)
            .finish_non_exhaustive()
    }
}

impl<V, T> PartialEq for ArrayRef<V, T> {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.storage, &other.storage)
    }
}

impl<V, T> Eq for ArrayRef<V, T> {}
