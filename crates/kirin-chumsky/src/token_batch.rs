//! Buffer independently delimited token records for slice-based parsing.
use crate::Token;

/// A reusable token buffer for records such as lines of assembly.
///
/// Keys attach source locations or other metadata to each record. The caller
/// chooses when to parse and clear the batch, for example after a token budget.
/// Build each grammar once per batch, even if records use different grammars.
/// Finish using borrowed outputs before clearing.
///
/// ```
/// use kirin_chumsky::{HasParser, Token, TokenBatch, chumsky::Parser};
///
/// let mut batch = TokenBatch::new();
/// batch.push("name", [Token::Identifier("count")]);
/// batch.push("value", [Token::Int("42")]);
/// {
///     let name = String::parser();
///     let value = u32::parser();
///     for (&key, tokens) in batch.records() {
///         match key {
///             "name" => assert_eq!(name.parse(tokens).unwrap(), "count"),
///             "value" => assert_eq!(value.parse(tokens).unwrap(), 42),
///             _ => unreachable!(),
///         }
///     }
/// }
/// batch.clear();
/// ```
pub struct TokenBatch<'src, K> {
    tokens: Vec<Token<'src>>,
    records: Vec<(K, usize)>,
}

impl<'src, K> TokenBatch<'src, K> {
    /// Start an empty batch without allocating.
    pub fn new() -> Self {
        Self {
            tokens: Vec::new(),
            records: Vec::new(),
        }
    }

    /// Append one independent record, which may be empty.
    pub fn push(&mut self, key: K, tokens: impl IntoIterator<Item = Token<'src>>) {
        self.tokens.extend(tokens);
        self.records.push((key, self.tokens.len()));
    }

    /// Number of tokens across all records.
    pub fn token_count(&self) -> usize {
        self.tokens.len()
    }

    /// Discard all records and retain the buffers for reuse.
    pub fn clear(&mut self) {
        self.tokens.clear();
        self.records.clear();
    }

    /// Borrow each key and its token slice in insertion order. Parsing a slice
    /// gives token spans relative to the start of that record.
    pub fn records(&self) -> impl ExactSizeIterator<Item = (&K, &[Token<'_>])> {
        let mut start = 0;
        self.records.iter().map(move |(key, end)| {
            let input = &self.tokens[start..*end];
            start = *end;
            (key, input)
        })
    }
}

impl<K> Default for TokenBatch<'_, K> {
    fn default() -> Self {
        Self::new()
    }
}
