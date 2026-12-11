//! Type enums whose variants have fields or multi-token formats, for testing
//! the derived `Display`, parser and printer.

use kirin_derive_chumsky::HasParser;

/// A size, spelled `small` or `large`: a type enum of single words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, HasParser)]
#[cfg_attr(feature = "pretty", derive(kirin_derive_chumsky::PrettyPrint))]
#[chumsky(crate = kirin_chumsky)]
#[cfg_attr(feature = "pretty", pretty(crate = kirin_prettyless))]
pub enum Size {
    #[chumsky(format = "small")]
    Small,
    #[chumsky(format = "large")]
    Large,
}

/// A shape: single words, a multi-token unit variant, and variants that hold
/// [`Size`]s in tuple or named fields.
#[derive(Clone, Debug, PartialEq, Eq, Hash, HasParser)]
#[cfg_attr(feature = "pretty", derive(kirin_derive_chumsky::PrettyPrint))]
#[chumsky(crate = kirin_chumsky)]
#[cfg_attr(feature = "pretty", pretty(crate = kirin_prettyless))]
pub enum Shape {
    #[chumsky(format = "unit")]
    Unit,
    #[chumsky(format = "point")]
    Point,
    #[chumsky(format = "Boxed[[none]]")]
    BoxedNone,
    #[chumsky(format = "Boxed[[{0}]]")]
    Boxed(Size),
    #[chumsky(format = "Pair[[{0}, {1}]]")]
    Pair(Size, Size),
    #[chumsky(format = "Map{{ {from} -> {to} }}")]
    Map { from: Size, to: Size },
}

/// A [`Shape`] wrapped in brackets, for nested type enums.
#[derive(Clone, Debug, PartialEq, Eq, Hash, HasParser)]
#[cfg_attr(feature = "pretty", derive(kirin_derive_chumsky::PrettyPrint))]
#[chumsky(crate = kirin_chumsky)]
#[cfg_attr(feature = "pretty", pretty(crate = kirin_prettyless))]
pub enum Wrapper {
    #[chumsky(format = "Wrap[[{0}]]")]
    Wrap(Shape),
}

/// A value enum of newtype variants without formats, which default to `{0}`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, HasParser)]
#[cfg_attr(feature = "pretty", derive(kirin_derive_chumsky::PrettyPrint))]
#[chumsky(crate = kirin_chumsky)]
#[cfg_attr(feature = "pretty", pretty(crate = kirin_prettyless))]
pub enum Scalar {
    Int(i64),
    Flag(bool),
}

/// A [`Size`] after the word `tag`, printed `tag[small]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, HasParser)]
#[cfg_attr(feature = "pretty", derive(kirin_derive_chumsky::PrettyPrint))]
#[chumsky(crate = kirin_chumsky)]
#[cfg_attr(feature = "pretty", pretty(crate = kirin_prettyless))]
pub enum Label {
    #[chumsky(format = "tag[[{0}]]")]
    Sized(Size),
}

/// A [`Label`], or the word `tag` on its own. Both formats have length one,
/// so they are tried in declaration order, and `Labelled` is declared first
/// for `tag[small]` to parse.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, HasParser)]
#[cfg_attr(feature = "pretty", derive(kirin_derive_chumsky::PrettyPrint))]
#[chumsky(crate = kirin_chumsky)]
#[cfg_attr(feature = "pretty", pretty(crate = kirin_prettyless))]
pub enum Marker {
    #[chumsky(format = "{0}")]
    Labelled(Label),
    #[chumsky(format = "tag")]
    Bare,
}

/// The word `i32`, or any other name. Both formats have length one, and
/// `I32` is declared first, so `i32` parses as `I32`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, HasParser)]
#[cfg_attr(feature = "pretty", derive(kirin_derive_chumsky::PrettyPrint))]
#[chumsky(crate = kirin_chumsky)]
#[cfg_attr(feature = "pretty", pretty(crate = kirin_prettyless))]
pub enum TypeName {
    #[chumsky(format = "i32")]
    I32,
    Named(String),
}

/// A generic type enum: `empty`, or a `T` in brackets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, HasParser)]
#[cfg_attr(feature = "pretty", derive(kirin_derive_chumsky::PrettyPrint))]
#[chumsky(crate = kirin_chumsky)]
#[cfg_attr(feature = "pretty", pretty(crate = kirin_prettyless))]
pub enum Slot<T> {
    #[chumsky(format = "empty")]
    Empty,
    #[chumsky(format = "Slot[[{0}]]")]
    Filled(T),
}

/// Angle-bracket forms: a unit tag, a single size, or a pair of sizes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, HasParser)]
#[cfg_attr(feature = "pretty", derive(kirin_derive_chumsky::PrettyPrint))]
#[chumsky(crate = kirin_chumsky)]
#[cfg_attr(feature = "pretty", pretty(crate = kirin_prettyless))]
pub enum Angle {
    #[chumsky(format = "<none>")]
    None,
    #[chumsky(format = "<{0}>")]
    One(Size),
    #[chumsky(format = "<{0}, {1}>")]
    Pair(Size, Size),
}

/// An angle bracket whose right-hand side is another [`Angle`], for nesting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, HasParser)]
#[cfg_attr(feature = "pretty", derive(kirin_derive_chumsky::PrettyPrint))]
#[chumsky(crate = kirin_chumsky)]
#[cfg_attr(feature = "pretty", pretty(crate = kirin_prettyless))]
pub enum NestedAngle {
    #[chumsky(format = "<{0}, {1}>")]
    Nest(Size, Angle),
}

/// An index that defaults to unknown (`None`); known values print as decimals.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Index(pub Option<u32>);

impl std::fmt::Display for Index {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            Some(value) => write!(f, "{value}"),
            None => f.write_str("_"),
        }
    }
}

impl<'t> kirin_chumsky::HasParser<'t> for Index {
    type Output = Index;

    fn parser<__I>() -> kirin_chumsky::BoxedParser<'t, __I, Self::Output>
    where
        __I: kirin_chumsky::TokenInput<'t>,
    {
        use kirin_chumsky::chumsky::prelude::*;
        <u32 as kirin_chumsky::HasParser<'t>>::parser::<__I>()
            .map(|value| Index(Some(value)))
            .boxed()
    }
}

impl kirin_chumsky::DirectlyParsable for Index {}

/// A three-part grid with a trailing optional section.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, HasParser)]
#[cfg_attr(feature = "pretty", derive(kirin_derive_chumsky::PrettyPrint))]
#[chumsky(crate = kirin_chumsky)]
#[cfg_attr(feature = "pretty", pretty(crate = kirin_prettyless))]
pub enum Grid {
    #[chumsky(format = "Grid[{0}, {1}, {2}]")]
    Dims(Index, Index, Index),
}

/// A wave kind; [`Kind::Unknown`] is the default omitted by trailing sections.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, HasParser)]
#[cfg_attr(feature = "pretty", derive(kirin_derive_chumsky::PrettyPrint))]
#[chumsky(crate = kirin_chumsky)]
#[cfg_attr(feature = "pretty", pretty(crate = kirin_prettyless))]
pub enum Kind {
    #[default]
    #[chumsky(format = "unknown")]
    Unknown,
    #[chumsky(format = "real")]
    Real,
    #[chumsky(format = "imag")]
    Imag,
}

/// A wave with named optional trailing fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, HasParser)]
#[cfg_attr(feature = "pretty", derive(kirin_derive_chumsky::PrettyPrint))]
#[chumsky(crate = kirin_chumsky)]
#[cfg_attr(feature = "pretty", pretty(crate = kirin_prettyless))]
pub enum Wave {
    #[chumsky(format = "Wave[{kind}, {length}]")]
    Spec { kind: Kind, length: Index },
}

/// A pattern whose text may start with `?`: any value, an exact size, or any
/// value followed by a size.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, HasParser)]
#[cfg_attr(feature = "pretty", derive(kirin_derive_chumsky::PrettyPrint))]
#[chumsky(crate = kirin_chumsky)]
#[cfg_attr(feature = "pretty", pretty(crate = kirin_prettyless))]
pub enum Pattern {
    #[default]
    #[chumsky(format = "?")]
    Any,
    #[chumsky(format = "{0}")]
    Exact(Size),
    #[chumsky(format = "? {0}")]
    AnyThen(Size),
}

/// A trailing optional section over a [`Pattern`], whose own `?` must not be
/// taken for the section's default marker.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, HasParser)]
#[cfg_attr(feature = "pretty", derive(kirin_derive_chumsky::PrettyPrint))]
#[chumsky(crate = kirin_chumsky)]
#[cfg_attr(feature = "pretty", pretty(crate = kirin_prettyless))]
pub enum Match {
    #[chumsky(format = "Match[{0}]")]
    Of(Pattern),
}
