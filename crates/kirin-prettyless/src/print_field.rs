use std::collections::{BTreeMap, HashMap};
use std::fmt::Display;

use kirin_ir::Dialect;

use crate::{ArenaDoc, DocAllocator, Document, PrettyPrint};

/// Prints the contents of a dialect attribute field.
///
/// The field type supplies the default implementation. A dialect can select
/// a different implementation with `#[chumsky(with = Adapter)]`.
pub trait PrintField<T> {
    fn print<'a, L: Dialect + PrettyPrint>(field: &T, doc: &'a Document<'a, L>) -> ArenaDoc<'a>
    where
        L::Type: Display;
}

/// Determines whether the format's optional section should be printed.
pub trait OptionalPrintField<T>: PrintField<T> {
    fn is_present(field: &T) -> bool;
}

impl<T: PrettyPrint> PrintField<T> for T {
    fn print<'a, L: Dialect + PrettyPrint>(field: &T, doc: &'a Document<'a, L>) -> ArenaDoc<'a>
    where
        L::Type: Display,
    {
        field.pretty_print(doc)
    }
}

impl<T: PrettyPrint> OptionalPrintField<Option<T>> for Option<T> {
    fn is_present(field: &Option<T>) -> bool {
        field.is_some()
    }
}

impl<T: PrettyPrint> OptionalPrintField<Vec<T>> for Vec<T> {
    fn is_present(field: &Vec<T>) -> bool {
        !field.is_empty()
    }
}

impl<T: PrettyPrint, const N: usize> PrintField<[T; N]> for [T; N] {
    fn print<'a, L: Dialect + PrettyPrint>(field: &[T; N], doc: &'a Document<'a, L>) -> ArenaDoc<'a>
    where
        L::Type: Display,
    {
        doc.list(field.iter(), ", ", |item| item.pretty_print(doc))
    }
}

struct MapEntries;

impl MapEntries {
    fn print<'a, 'entry, K, V, L>(
        entries: impl Iterator<Item = (&'entry K, &'entry V)>,
        doc: &'a Document<'a, L>,
    ) -> ArenaDoc<'a>
    where
        K: PrettyPrint + 'entry,
        V: PrettyPrint + 'entry,
        L: Dialect + PrettyPrint,
        L::Type: Display,
    {
        doc.list(entries, ", ", |(key, value)| {
            key.pretty_print(doc) + doc.text(": ") + value.pretty_print(doc)
        })
    }
}

impl<K: Ord + PrettyPrint, V: PrettyPrint> PrintField<BTreeMap<K, V>> for BTreeMap<K, V> {
    fn print<'a, L: Dialect + PrettyPrint>(
        field: &BTreeMap<K, V>,
        doc: &'a Document<'a, L>,
    ) -> ArenaDoc<'a>
    where
        L::Type: Display,
    {
        MapEntries::print(field.iter(), doc)
    }
}

impl<K: Ord + PrettyPrint, V: PrettyPrint, S> PrintField<HashMap<K, V, S>> for HashMap<K, V, S> {
    fn print<'a, L: Dialect + PrettyPrint>(
        field: &HashMap<K, V, S>,
        doc: &'a Document<'a, L>,
    ) -> ArenaDoc<'a>
    where
        L::Type: Display,
    {
        let mut entries: Vec<_> = field.iter().collect();
        entries.sort_unstable_by_key(|(key, _)| *key);
        MapEntries::print(entries.into_iter(), doc)
    }
}
