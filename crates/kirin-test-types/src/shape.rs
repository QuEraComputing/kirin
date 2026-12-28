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
#[chumsky(crate = kirin_chumsky, value)]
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
    #[chumsky(format = "Map[[{from} -> {to}]]")]
    Map { to: Size, from: Size },
}

// This name also exists in the Chumsky prelude.
type Input = i64;
// Generated literal matching uses Kirin's Token independently of field types.
type Token = i64;

/// Type-enum formats that exercise literal spelling and token boundaries.
#[derive(Clone, Debug, PartialEq, Eq, Hash, HasParser)]
#[cfg_attr(feature = "pretty", derive(kirin_derive_chumsky::PrettyPrint))]
#[chumsky(crate = kirin_chumsky, value)]
#[cfg_attr(feature = "pretty", pretty(crate = kirin_prettyless))]
pub enum TokenFormat {
    #[chumsky(format = r#""ta\"g""#)]
    QuotedTag,
    #[chumsky(format = "1 . 2")]
    DottedLiteral,
    #[chumsky(format = "{0}.{1}")]
    DottedPair(Input, Token),
    #[chumsky(format = "left 3.{0}")]
    DottedLeft(i64),
    #[chumsky(format = "right {0}.4")]
    DottedRight(i64),
    #[chumsky(format = "a . . b")]
    SeparateDots,
    #[chumsky(format = "a .. . b")]
    RangeAndDot,
    #[chumsky(format = "a . ... b")]
    DotAndEllipsis,
}

/// A [`Shape`] wrapped in brackets, for nested type enums.
#[derive(Clone, Debug, PartialEq, Eq, Hash, HasParser)]
#[cfg_attr(feature = "pretty", derive(kirin_derive_chumsky::PrettyPrint))]
#[chumsky(crate = kirin_chumsky, value)]
#[cfg_attr(feature = "pretty", pretty(crate = kirin_prettyless))]
pub enum Wrapper {
    #[chumsky(format = "Wrap[[{0}]]")]
    Wrap(Shape),
}

/// A value enum of newtype variants that print as their fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, HasParser)]
#[cfg_attr(feature = "pretty", derive(kirin_derive_chumsky::PrettyPrint))]
#[chumsky(crate = kirin_chumsky, value)]
#[cfg_attr(feature = "pretty", pretty(crate = kirin_prettyless))]
pub enum Scalar {
    #[chumsky(format = "{0}")]
    Int(i64),
    #[chumsky(format = "{0}")]
    Flag(bool),
}

/// A [`Size`] after the word `tag`, printed `tag[small]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, HasParser)]
#[cfg_attr(feature = "pretty", derive(kirin_derive_chumsky::PrettyPrint))]
#[chumsky(crate = kirin_chumsky, value)]
#[cfg_attr(feature = "pretty", pretty(crate = kirin_prettyless))]
pub enum Tag {
    #[chumsky(format = "tag[[{0}]]")]
    Sized(Size),
}

/// A [`Tag`], or the word `tag` on its own. Both formats have length one,
/// so they are tried in declaration order, and `Tagged` is declared first
/// for `tag[small]` to parse.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, HasParser)]
#[cfg_attr(feature = "pretty", derive(kirin_derive_chumsky::PrettyPrint))]
#[chumsky(crate = kirin_chumsky, value)]
#[cfg_attr(feature = "pretty", pretty(crate = kirin_prettyless))]
pub enum Marker {
    #[chumsky(format = "{0}")]
    Tagged(Tag),
    #[chumsky(format = "tag")]
    Bare,
}

/// The word `i32`, or any other name. Both formats have length one, and
/// `I32` is declared first, so `i32` parses as `I32`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, HasParser)]
#[cfg_attr(feature = "pretty", derive(kirin_derive_chumsky::PrettyPrint))]
#[chumsky(crate = kirin_chumsky, value)]
#[cfg_attr(feature = "pretty", pretty(crate = kirin_prettyless))]
pub enum TypeName {
    #[chumsky(format = "i32")]
    I32,
    #[chumsky(format = "{0}")]
    Named(String),
}

/// A generic type enum: `empty`, or a `T` in brackets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, HasParser)]
#[cfg_attr(feature = "pretty", derive(kirin_derive_chumsky::PrettyPrint))]
#[chumsky(crate = kirin_chumsky, value)]
#[cfg_attr(feature = "pretty", pretty(crate = kirin_prettyless))]
pub enum Slot<T> {
    #[chumsky(format = "empty")]
    Empty,
    #[chumsky(format = "Slot[[{0}]]")]
    Filled(T),
}

/// An operator whose printed form could start a comment next to a slash.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, HasParser)]
#[cfg_attr(feature = "pretty", derive(kirin_derive_chumsky::PrettyPrint))]
#[chumsky(crate = kirin_chumsky, value)]
#[cfg_attr(feature = "pretty", pretty(crate = kirin_prettyless))]
pub enum SlashOperator {
    #[chumsky(format = "/")]
    Divide,
    #[chumsky(format = "*")]
    Multiply,
}

/// Paths with literal slashes on either side of an interpolated operator.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, HasParser)]
#[cfg_attr(feature = "pretty", derive(kirin_derive_chumsky::PrettyPrint))]
#[chumsky(crate = kirin_chumsky, value)]
#[cfg_attr(feature = "pretty", pretty(crate = kirin_prettyless))]
pub enum SlashPath {
    #[chumsky(format = "path / {0}")]
    With(SlashOperator),
    #[chumsky(format = "path")]
    Bare,
    #[chumsky(format = "trail {0} /")]
    TrailingSlash(SlashOperator),
}
