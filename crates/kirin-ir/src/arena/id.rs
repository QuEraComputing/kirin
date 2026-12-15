use crate::Dialect;
use std::hash::Hash;

/// A zero-based arena slot. Allocating a slot above `u32::MAX` panics
/// before insertion. Raw indices and serialized IDs retain their usize format.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Id(#[cfg_attr(feature = "serde", serde(with = "wire"))] pub(crate) u32);

// Preserve the numeric representation of the original usize newtype even
// for binary serializers that distinguish integer widths.
#[cfg(feature = "serde")]
mod wire {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(index: &u32, serializer: S) -> Result<S::Ok, S::Error> {
        (*index as usize).serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
        u32::try_from(usize::deserialize(deserializer)?).map_err(serde::de::Error::custom)
    }
}

impl Id {
    pub(crate) fn new(index: usize) -> Self {
        Self(u32::try_from(index).expect("arena slot exceeds u32::MAX"))
    }

    /// Return the zero-based index for slice access.
    pub fn raw(self) -> usize {
        self.0 as usize
    }
}

pub trait Identifier:
    Sized + Clone + Copy + Hash + std::fmt::Debug + PartialEq + Eq + From<Id> + Into<Id>
{
}

/// Look up the info a node id points at.
///
/// Read-only. Mutable lookup lives in the crate-private [`GetInfoMut`], because
/// modifying nodes from outside kirin-ir should exclusively be done using
/// [`Rewriter`](crate::Rewriter). In other words, outside this crate, IR is
/// read through this trait [`GetInfo`] and written through the `Rewriter`.
pub trait GetInfo<L: Dialect>: std::fmt::Debug {
    type Info;
    /// Get a reference to the context info for the given node pointer.
    fn get_info<'a>(&self, stage: &'a crate::StageInfo<L>) -> Option<&'a Self::Info>;
    /// Get a reference to the context info for the given node pointer, panicking if not found.
    fn expect_info<'a>(&self, stage: &'a crate::StageInfo<L>) -> &'a Self::Info {
        self.get_info(stage).unwrap_or_else(|| {
            panic!(
                "Expected to find info for ID {:?} in stage, but none was found.",
                self
            )
        })
    }
}

/// Mutable node lookup, the write half of [`GetInfo`].
///
/// Crate-private: reaching a node's info mutably bypasses every guarantee the
/// mutation layer makes given that there is no maintenance of the derived mirrors.
pub(crate) trait GetInfoMut<L: Dialect>: GetInfo<L> {
    /// Get a mutable reference to the context info for the given node pointer.
    fn get_info_mut<'a>(&self, stage: &'a mut crate::StageInfo<L>) -> Option<&'a mut Self::Info>;
}

#[macro_export(local_inner_macros)]
macro_rules! identifier {
    ($(#[$attr:meta])* struct $name:ident) => {
        $(#[$attr])*
        #[derive(Clone, Copy, Hash, PartialEq, Eq, PartialOrd, Ord)]
        #[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
        pub struct $name(pub(crate) Id);

        // Name(id) instead of the default Name(Id(id))
        impl std::fmt::Debug for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                std::write!(f, "{}({})", std::stringify!($name), self.0.raw())
            }
        }

        impl From<Id> for $name {
            fn from(value: Id) -> Self {
                Self(value)
            }
        }

        impl From<$name> for Id {
            fn from(value: $name) -> Self {
                value.0
            }
        }

        impl $crate::arena::Identifier for $name {}
    };
}

#[cfg(test)]
mod tests {
    use super::Id;

    #[test]
    fn full_slot_range_round_trips() {
        assert_eq!(size_of::<Id>(), 4);
        for i in [0, 1, u32::MAX as usize] {
            assert_eq!(Id::new(i).raw(), i);
        }
    }

    #[cfg(target_pointer_width = "64")]
    #[test]
    #[should_panic(expected = "arena slot exceeds u32::MAX")]
    fn never_truncate_an_id() {
        let _ = Id::new(u32::MAX as usize + 1);
    }
}
