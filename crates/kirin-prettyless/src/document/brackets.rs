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
        let left = after_open && Boundary::touches(&field, false);
        let right = before_close && Boundary::touches(&field, true);
        let field = if left { self.text(" ") + field } else { field };
        if right { field + self.text(" ") } else { field }
    }
}

type BoundaryDoc<'a> = Doc<'a, RefDoc<'a>>;

enum Boundary<'doc, 'arena> {
    Inspect(&'doc BoundaryDoc<'arena>),
    Following(&'doc BoundaryDoc<'arena>),
    Alternative(&'doc BoundaryDoc<'arena>),
    CombineAlternative { first_empty: bool },
}

impl<'doc, 'arena> Boundary<'doc, 'arena> {
    fn touches(doc: &'doc BoundaryDoc<'arena>, end: bool) -> bool {
        let mut pending = vec![Self::Inspect(doc)];
        // Whether the most recently inspected subtree has an empty layout.
        let mut empty = false;
        while let Some(task) = pending.pop() {
            match task {
                Self::Inspect(Doc::Text(text)) => {
                    let touches = if end {
                        text.ends_with(']')
                    } else {
                        text.starts_with('[')
                    };
                    if touches {
                        return true;
                    }
                    empty = text.is_empty();
                }
                Self::Inspect(Doc::Append(left, right)) => {
                    let (outer, inner) = if end { (right, left) } else { (left, right) };
                    pending.push(Self::Following(inner));
                    pending.push(Self::Inspect(outer));
                }
                Self::Inspect(
                    Doc::Group(inner)
                    | Doc::Nest(_, inner)
                    | Doc::Align(inner)
                    | Doc::DedentToRoot(inner)
                    | Doc::Flatten(inner)
                    | Doc::TextWithLen(_, inner),
                ) => pending.push(Self::Inspect(inner)),
                Self::Inspect(
                    Doc::BreakOrFlat(left, right)
                    | Doc::Union(left, right)
                    | Doc::PartialUnion(left, right),
                ) => {
                    pending.push(Self::Alternative(right));
                    pending.push(Self::Inspect(left));
                }
                Self::Inspect(Doc::Nil | Doc::ExpandParent | Doc::LineSuffix(_)) => empty = true,
                Self::Inspect(_) => empty = false,
                Self::Following(inner) => {
                    if empty {
                        pending.push(Self::Inspect(inner));
                    }
                }
                Self::Alternative(other) => {
                    pending.push(Self::CombineAlternative { first_empty: empty });
                    pending.push(Self::Inspect(other));
                }
                Self::CombineAlternative { first_empty } => empty |= first_empty,
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use prettyless::{Arena, DocAllocator};

    use super::Boundary;

    #[test]
    fn deep_bracket_boundary_uses_bounded_call_stack() {
        std::thread::Builder::new()
            .stack_size(128 * 1024)
            .spawn(|| {
                let arena = Arena::new();
                let mut leading = arena.text("[0]");
                let mut trailing = arena.text("[0]");
                for _ in 0..32_768 {
                    leading = leading + arena.text(", 0");
                    trailing = arena.text("0, ") + trailing;
                }
                assert!(Boundary::touches(&leading, false));
                assert!(!Boundary::touches(&leading, true));
                assert!(Boundary::touches(&trailing, true));
                assert!(!Boundary::touches(&trailing, false));
            })
            .expect("start the small-stack test")
            .join()
            .expect("scan the deeply appended documents");
    }

    #[test]
    fn a_boundary_can_follow_an_empty_layout() {
        let arena = Arena::new();
        let optional = || arena.text("word").flat_alt(arena.nil());
        let leading = (optional() + arena.text("[")).group();
        assert!(Boundary::touches(&leading, false));

        let trailing = arena.text("]") + optional();
        assert!(Boundary::touches(&trailing, true));

        let separated = arena.text("word").flat_alt(arena.text(" ")) + arena.text("[");
        assert!(!Boundary::touches(&separated, false));
    }
}
