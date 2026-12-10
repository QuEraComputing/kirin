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

/// The word `tag` on its own, or a [`Label`]. Both formats have length one,
/// and `Bare` comes first, so the field variant must be tried first for
/// `tag[small]` to parse.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, HasParser)]
#[cfg_attr(feature = "pretty", derive(kirin_derive_chumsky::PrettyPrint))]
#[chumsky(crate = kirin_chumsky)]
#[cfg_attr(feature = "pretty", pretty(crate = kirin_prettyless))]
pub enum Marker {
    #[chumsky(format = "tag")]
    Bare,
    #[chumsky(format = "{0}")]
    Labelled(Label),
}
