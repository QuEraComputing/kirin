use std::{fmt, str::FromStr};

/// A validated string attribute for literal round trips.
#[derive(Debug, Clone, PartialEq)]
pub struct Label(String);

impl FromStr for Label {
    type Err = &'static str;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text.is_empty() {
            return Err("empty label");
        }
        Ok(Self(text.to_owned()))
    }
}

impl fmt::Display for Label {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(all(feature = "parser", feature = "pretty"))]
kirin_chumsky::impl_string_literal!(Label);
