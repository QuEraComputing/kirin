use kirin_ir::Dialect;
use prettyless::{Doc, DocAllocator, RefDoc};

use super::Document;
use crate::ArenaDoc;

impl<'a, L: Dialect> Document<'a, L> {
    /// Keeps a field's brackets from joining a neighboring literal bracket
    /// into the lexer's doubled-bracket token.
    #[doc(hidden)]
    pub fn separate_brackets(
        &'a self,
        field: ArenaDoc<'a>,
        after_open: bool,
        before_close: bool,
    ) -> ArenaDoc<'a> {
        let left = after_open && Boundary::inspect(&field, false).touches;
        let right = before_close && Boundary::inspect(&field, true).touches;
        let field = if left { self.text(" ") + field } else { field };
        if right { field + self.text(" ") } else { field }
    }
}

struct Boundary {
    empty: bool,
    touches: bool,
}

impl Boundary {
    fn inspect<'a>(doc: &Doc<'a, RefDoc<'a>>, end: bool) -> Self {
        match doc {
            Doc::Text(text) => Self {
                empty: text.is_empty(),
                touches: if end {
                    text.ends_with(']')
                } else {
                    text.starts_with('[')
                },
            },
            Doc::Append(left, right) => {
                let (outer, inner) = if end { (right, left) } else { (left, right) };
                let outer = Self::inspect(outer, end);
                if !outer.empty {
                    return outer;
                }
                let inner = Self::inspect(inner, end);
                Self {
                    empty: inner.empty,
                    touches: outer.touches || inner.touches,
                }
            }
            Doc::Group(inner)
            | Doc::Nest(_, inner)
            | Doc::Align(inner)
            | Doc::DedentToRoot(inner)
            | Doc::Flatten(inner)
            | Doc::TextWithLen(_, inner) => Self::inspect(inner, end),
            Doc::BreakOrFlat(left, right)
            | Doc::Union(left, right)
            | Doc::PartialUnion(left, right) => {
                let left = Self::inspect(left, end);
                let right = Self::inspect(right, end);
                Self {
                    empty: left.empty || right.empty,
                    touches: left.touches || right.touches,
                }
            }
            Doc::Nil | Doc::ExpandParent | Doc::LineSuffix(_) => Self {
                empty: true,
                touches: false,
            },
            _ => Self {
                empty: false,
                touches: false,
            },
        }
    }
}
