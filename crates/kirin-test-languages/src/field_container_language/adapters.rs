use std::fmt::Display;

use indexmap::IndexMap;
use kirin_chumsky::chumsky::prelude::*;
use kirin_chumsky::{
    BoxedParser, EmitContext, EmitError, EmitIR, FieldParser, HasParser, OptionalField, ParseField,
    Token, TokenInput,
};
use kirin_ir::Dialect;
use kirin_prettyless::{
    ArenaDoc, DocAllocator, Document, OptionalPrintField, PrettyPrint, PrintField,
};

use super::language::InlineValues;

pub struct InlineFormat;

#[derive(Debug, Clone, PartialEq)]
pub struct InlineAst(Vec<u32>);

impl<L: Dialect> EmitIR<L> for InlineAst {
    type Output = InlineValues;

    fn emit(&self, _: &mut EmitContext<'_, L>) -> Result<Self::Output, EmitError> {
        Ok(self.0.iter().copied().collect())
    }
}

impl<'t> ParseField<'t, InlineValues> for InlineFormat {
    type Parsed = InlineAst;

    fn parse_field<I: TokenInput<'t>>() -> BoxedParser<'t, I, Self::Parsed> {
        FieldParser::list(u32::parser()).map(InlineAst).boxed()
    }
}

impl<'t> OptionalField<'t, InlineValues> for InlineFormat {
    fn absent() -> InlineAst {
        InlineAst(Vec::new())
    }
}

impl PrintField<InlineValues> for InlineFormat {
    fn print<'a, L: Dialect + PrettyPrint>(
        values: &InlineValues,
        doc: &'a Document<'a, L>,
    ) -> ArenaDoc<'a>
    where
        L::Type: Display,
    {
        doc.list(values.iter(), ", ", |value| value.pretty_print(doc))
    }
}

impl OptionalPrintField<InlineValues> for InlineFormat {
    fn is_present(values: &InlineValues) -> bool {
        !values.is_empty()
    }
}

type OrderedEntries = IndexMap<String, u32>;

pub struct OrderedFormat;

#[derive(Debug, Clone, PartialEq)]
pub struct OrderedAst(OrderedEntries);

impl<L: Dialect> EmitIR<L> for OrderedAst {
    type Output = OrderedEntries;

    fn emit(&self, _: &mut EmitContext<'_, L>) -> Result<Self::Output, EmitError> {
        Ok(self.0.clone())
    }
}

impl<'t> ParseField<'t, OrderedEntries> for OrderedFormat {
    type Parsed = OrderedAst;

    fn parse_field<I: TokenInput<'t>>() -> BoxedParser<'t, I, Self::Parsed> {
        let pair = String::parser()
            .then_ignore(just(Token::Colon))
            .then(u32::parser())
            .boxed();
        FieldParser::list(pair)
            .try_map(|pairs, span| {
                let count = pairs.len();
                let entries: IndexMap<_, _> = pairs.into_iter().collect();
                if entries.len() == count {
                    Ok(OrderedAst(entries))
                } else {
                    Err(Rich::custom(span, "duplicate map key"))
                }
            })
            .boxed()
    }
}

impl PrintField<OrderedEntries> for OrderedFormat {
    fn print<'a, L: Dialect + PrettyPrint>(
        entries: &OrderedEntries,
        doc: &'a Document<'a, L>,
    ) -> ArenaDoc<'a>
    where
        L::Type: Display,
    {
        doc.list(entries.iter(), ", ", |(key, value)| {
            key.pretty_print(doc) + doc.text(": ") + value.pretty_print(doc)
        })
    }
}

type BoundedValues = heapless::Vec<u32, 2>;

pub struct BoundedFormat;

#[derive(Debug, Clone, PartialEq)]
pub struct BoundedAst(BoundedValues);

impl<L: Dialect> EmitIR<L> for BoundedAst {
    type Output = BoundedValues;

    fn emit(&self, _: &mut EmitContext<'_, L>) -> Result<Self::Output, EmitError> {
        Ok(self.0.clone())
    }
}

impl<'t> ParseField<'t, BoundedValues> for BoundedFormat {
    type Parsed = BoundedAst;

    fn parse_field<I: TokenInput<'t>>() -> BoxedParser<'t, I, Self::Parsed> {
        let item = u32::parser()
            .map_with(|value, context| (value, context.span()))
            .boxed();
        FieldParser::list(item)
            .try_map(|items, _| {
                let mut values = BoundedValues::new();
                for (value, span) in items {
                    values
                        .push(value)
                        .map_err(|_| Rich::custom(span, "bounded list accepts at most 2 items"))?;
                }
                Ok(BoundedAst(values))
            })
            .boxed()
    }
}

impl PrintField<BoundedValues> for BoundedFormat {
    fn print<'a, L: Dialect + PrettyPrint>(
        values: &BoundedValues,
        doc: &'a Document<'a, L>,
    ) -> ArenaDoc<'a>
    where
        L::Type: Display,
    {
        doc.list(values.iter(), ", ", |value| value.pretty_print(doc))
    }
}
