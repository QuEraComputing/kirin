use std::collections::{BTreeMap, HashMap};
use std::hash::{BuildHasher, Hash};

use chumsky::prelude::*;
use kirin_lexer::Token;

use crate::{
    BoxedParser, FieldParser, HasParser, OptionalField, ParseField, RequiredField, TokenInput,
};

impl<'t, T> HasParser<'t> for Box<T>
where
    T: HasParser<'t>,
    T::Output: 't,
{
    type Output = Box<T::Output>;

    fn regions(output: &Self::Output, regions: &mut Vec<crate::ast::Region>) {
        T::regions(output, regions);
    }

    fn parser<I: TokenInput<'t>>() -> BoxedParser<'t, I, Self::Output> {
        T::parser().map(Box::new).boxed()
    }
}

impl<'t, T> ParseField<'t, Vec<T>> for Vec<T>
where
    T: HasParser<'t>,
    T::Output: 't,
{
    type Parsed = Vec<T::Output>;

    fn parse_field<I: TokenInput<'t>>() -> BoxedParser<'t, I, Self::Parsed> {
        FieldParser::list(T::parser())
    }
}

impl<'t, T> OptionalField<'t, Vec<T>> for Vec<T>
where
    T: HasParser<'t>,
    T::Output: 't,
{
    fn absent() -> Self::Parsed {
        Vec::new()
    }
}

impl<'t, T> ParseField<'t, Option<T>> for Option<T>
where
    T: HasParser<'t>,
    T::Output: 't,
{
    type Parsed = Option<T::Output>;

    fn parse_field<I: TokenInput<'t>>() -> BoxedParser<'t, I, Self::Parsed> {
        T::parser().map(Some).boxed()
    }
}

impl<'t, T> OptionalField<'t, Option<T>> for Option<T>
where
    T: HasParser<'t>,
    T::Output: 't,
{
    fn absent() -> Self::Parsed {
        None
    }
}

impl<'t, T, const N: usize> ParseField<'t, [T; N]> for [T; N]
where
    T: HasParser<'t>,
    T::Output: 't,
{
    type Parsed = [T::Output; N];

    fn parse_field<I: TokenInput<'t>>() -> BoxedParser<'t, I, Self::Parsed> {
        FieldParser::list(T::parser())
            .try_map(|items, span| {
                items.try_into().map_err(|items: Vec<_>| {
                    Rich::custom(span, format!("expected {N} items, found {}", items.len()))
                })
            })
            .boxed()
    }
}

struct MapEntries;

impl MapEntries {
    fn parser<'t, I, K, V, M>(
        insert: impl Fn(&mut M, K, V) -> Option<V> + 't,
    ) -> BoxedParser<'t, I, M>
    where
        I: TokenInput<'t>,
        K: HasParser<'t, Output = K> + 't,
        V: HasParser<'t, Output = V> + 't,
        M: Default + 't,
    {
        let entry = K::parser()
            .map_with(|key, context| (key, context.span()))
            .then_ignore(just(Token::Colon))
            .then(V::parser())
            .boxed();
        FieldParser::list(entry)
            .try_map(move |entries, _| {
                let mut map = M::default();
                for ((key, key_span), value) in entries {
                    if insert(&mut map, key, value).is_some() {
                        return Err(Rich::custom(key_span, "duplicate map key"));
                    }
                }
                Ok(map)
            })
            .boxed()
    }
}

impl<'t, K, V> ParseField<'t, BTreeMap<K, V>> for BTreeMap<K, V>
where
    K: HasParser<'t, Output = K> + Clone + Ord + 't,
    V: HasParser<'t, Output = V> + Clone + PartialEq + 't,
{
    type Parsed = Self;

    fn parse_field<I: TokenInput<'t>>() -> BoxedParser<'t, I, Self::Parsed> {
        MapEntries::parser(Self::insert)
    }
}

impl<'t, K, V, S> ParseField<'t, HashMap<K, V, S>> for HashMap<K, V, S>
where
    K: HasParser<'t, Output = K> + Clone + Eq + Hash + 't,
    V: HasParser<'t, Output = V> + Clone + PartialEq + 't,
    S: BuildHasher + Clone + Default + 't,
{
    type Parsed = Self;

    fn parse_field<I: TokenInput<'t>>() -> BoxedParser<'t, I, Self::Parsed> {
        MapEntries::parser(Self::insert)
    }
}

impl<'t, T> RequiredField<'t, Self> for Vec<T> where Self: ParseField<'t, Self> {}
impl<'t, T, const N: usize> RequiredField<'t, Self> for [T; N] where Self: ParseField<'t, Self> {}
impl<'t, K, V> RequiredField<'t, Self> for BTreeMap<K, V> where Self: ParseField<'t, Self> {}
impl<'t, K, V, S> RequiredField<'t, Self> for HashMap<K, V, S> where Self: ParseField<'t, Self> {}
