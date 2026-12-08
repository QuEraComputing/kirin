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
