use std::collections::HashSet;
use std::fmt::{self, Display};
use std::sync::Arc;

use chumsky::prelude::*;
use kirin_chumsky::{BoxedParser, DirectlyParsable, HasParser, TokenInput};
use kirin_lexer::{Token, escape_string_literal, lex_source};
use kirin_prettyless::PrettyPrintViaDisplay;

use crate::StructError;

/// A field in a record schema.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct StructField<E> {
    name: String,
    ty: E,
}

impl<E> StructField<E> {
    pub fn new(name: impl Into<String>, ty: E) -> Self {
        Self {
            name: name.into(),
            ty,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn ty(&self) -> &E {
        &self.ty
    }
}

/// A named, ordered record schema. Field names are unique within each schema.
///
/// The schema is shared: cloning a `StructType`, or a [`StructValue`](crate::StructValue)
/// that carries one, copies a reference rather than the field names.
/// With the `serde` feature it serializes as its schema, and deserializing
/// rejects duplicate field names.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct StructType<E>(Arc<Schema<E>>);

#[derive(Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
struct Schema<E> {
    name: String,
    fields: Vec<StructField<E>>,
}

impl<E> StructType<E> {
    pub fn new(name: impl Into<String>, fields: Vec<StructField<E>>) -> Result<Self, StructError> {
        let mut names = HashSet::new();
        for field in &fields {
            if !names.insert(field.name()) {
                return Err(StructError::DuplicateField(field.name().to_owned()));
            }
        }
        Ok(Self(Arc::new(Schema {
            name: name.into(),
            fields,
        })))
    }

    pub fn name(&self) -> &str {
        &self.0.name
    }

    pub fn fields(&self) -> &[StructField<E>] {
        &self.0.fields
    }

    /// The position of the named field in schema order.
    pub fn field_index(&self, name: &str) -> Option<usize> {
        self.fields().iter().position(|field| field.name() == name)
    }

    /// Parses an inline schema using the embedding language's field parser.
    pub fn parser_with<'t, I>(element: BoxedParser<'t, I, E>) -> BoxedParser<'t, I, Self>
    where
        I: TokenInput<'t>,
        E: 't,
    {
        // A field name is an identifier or a quoted string.
        let name = String::parser();
        let fields = name
            .clone()
            .then_ignore(just(Token::Colon))
            .then(element)
            .map(|(name, ty)| StructField::new(name, ty))
            .separated_by(just(Token::Comma))
            .allow_trailing()
            .collect::<Vec<_>>()
            .delimited_by(just(Token::LBracket), just(Token::RBracket));
        just(Token::Identifier("struct"))
            .ignore_then(just(Token::LAngle))
            .ignore_then(name)
            .then_ignore(just(Token::Comma))
            .then(fields)
            .then_ignore(just(Token::RAngle))
            .try_map(|(name, fields), span| {
                Self::new(name, fields).map_err(|error| Rich::custom(span, error.to_string()))
            })
            .boxed()
    }
}

impl<E: Display> Display for StructType<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "struct<{}, [", Self::text_name(self.name()))?;
        for (index, field) in self.fields().iter().enumerate() {
            if index > 0 {
                f.write_str(", ")?;
            }
            write!(f, "{}: {}", Self::text_name(field.name()), field.ty())?;
        }
        f.write_str("]>")
    }
}

impl<E> StructType<E> {
    fn text_name(name: &str) -> std::borrow::Cow<'_, str> {
        match lex_source(name).next() {
            Some((Token::Identifier(identifier), _)) if identifier == name => name.into(),
            _ => escape_string_literal(name).into(),
        }
    }
}

impl<E: Display> PrettyPrintViaDisplay for StructType<E> {}

impl<E: Clone> DirectlyParsable for StructType<E> {}

impl<'t, E> HasParser<'t> for StructType<E>
where
    E: HasParser<'t, Output = E> + Clone + PartialEq + std::fmt::Debug + 't,
{
    type Output = Self;

    fn parser<I: TokenInput<'t>>() -> BoxedParser<'t, I, Self> {
        Self::parser_with(E::parser())
    }
}

#[cfg(feature = "serde")]
impl<E: serde::Serialize> serde::Serialize for StructType<E> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

#[cfg(feature = "serde")]
impl<'de, E: serde::Deserialize<'de>> serde::Deserialize<'de> for StructType<E> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let Schema { name, fields } = Schema::deserialize(deserializer)?;
        Self::new(name, fields).map_err(serde::de::Error::custom)
    }
}

#[cfg(all(test, feature = "serde"))]
mod serde_tests {
    use super::{StructField, StructType};

    #[test]
    fn schema_round_trips_through_json() {
        let ty = StructType::new(
            "Point",
            vec![StructField::new("x", 1_u8), StructField::new("y", 2_u8)],
        )
        .unwrap();
        let json = serde_json::to_string(&ty).unwrap();
        assert_eq!(serde_json::from_str::<StructType<u8>>(&json).unwrap(), ty);
    }

    #[test]
    fn deserializing_rejects_duplicate_fields() {
        let json = r#"{"name":"P","fields":[{"name":"x","ty":1},{"name":"x","ty":2}]}"#;
        let error = serde_json::from_str::<StructType<u8>>(json).unwrap_err();
        assert!(error.to_string().contains("x"), "{error}");
    }
}
