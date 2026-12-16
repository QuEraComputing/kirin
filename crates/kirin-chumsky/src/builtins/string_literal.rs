/// Use Kirin string literals for one or more local attribute types.
///
/// Each type needs `Clone`, `PartialEq`, `Display` and `FromStr` with a
/// displayable error. Parsing uses the same quoted text or bare identifiers
/// as a `String` field. Printing always quotes and escapes the displayed text.
/// The displayed text must parse back into the original value.
///
/// This implements [`HasParser`](crate::HasParser), [`DirectlyParsable`](crate::DirectlyParsable)
/// and [`PrettyPrint`](crate::PrettyPrint). Requires the `pretty` feature.
#[macro_export]
macro_rules! impl_string_literal {
    ($($ty:ty),+ $(,)?) => {$(
        impl<'t> $crate::HasParser<'t> for $ty {
            type Output = Self;

            fn parser<I: $crate::TokenInput<'t>>() -> $crate::BoxedParser<'t, I, Self> {
                use $crate::chumsky::Parser as _;
                <::std::string::String as $crate::HasParser>::parser()
                    .try_map(|text, span| {
                        text.parse::<Self>()
                            .map_err(|err| $crate::chumsky::error::Rich::custom(span, err))
                    })
                    .boxed()
            }
        }

        impl $crate::DirectlyParsable for $ty {}

        impl $crate::PrettyPrint for $ty {
            fn namespaced_pretty_print<'a, L: $crate::ir::Dialect + $crate::PrettyPrint>(
                &self,
                doc: &'a $crate::prelude::Document<'a, L>,
                namespace: &[&str],
            ) -> $crate::prelude::ArenaDoc<'a>
            where
                L::Type: ::std::fmt::Display,
            {
                $crate::PrettyPrint::namespaced_pretty_print(
                    &::std::string::ToString::to_string(self), doc, namespace,
                )
            }
        }
    )+};
}
