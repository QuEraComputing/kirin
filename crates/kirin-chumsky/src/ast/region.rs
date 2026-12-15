//! Bodies whose statements are parsed after the statement that owns them.
//!
//! A body's braced statement list is captured as a [`Region`] instead of
//! being parsed in place, so parsing one statement never re-enters the
//! language parser. The parse driver then parses each region with an
//! explicit worklist, and emission walks the result with an explicit stack.
use std::collections::HashMap;

use chumsky::span::SimpleSpan;
use kirin_lexer::Token;

use super::Spanned;

/// The grammar of a region's content.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RegionKind {
    /// `stmt; stmt;`, a block's statements with its terminator last.
    Block,
    /// `stmt; stmt; yield %a, %b;`, a directed graph with an optional yield.
    DiGraph,
    /// `edge %w = wire; stmt;`, an undirected graph.
    UnGraph,
    /// `stmt stmt <tail> %a, %b`, an ordered directed graph. Its statements
    /// take no separator, and the literal tail before the yields ends them.
    Ordered(&'static [Token<'static>]),
}

/// The statements of a body, kept as a span of the source until the parse
/// driver reaches them.
///
/// Like [`Spanned`], equality ignores the position: two regions are equal
/// when their grammar is, and [`Parsed`] compares their content.
#[derive(Clone, Copy, Debug)]
pub struct Region {
    /// The text between the body's braces.
    pub span: SimpleSpan,
    pub kind: RegionKind,
}

impl PartialEq for Region {
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind
    }
}

/// One statement of a region.
#[derive(Clone, Debug, PartialEq)]
pub struct RegionStatement<O> {
    pub statement: Spanned<O>,
    /// The `edge` keyword of an undirected graph's edge statement.
    pub edge: Option<SimpleSpan>,
}

/// The parsed content of a region.
#[derive(Clone, Debug, PartialEq)]
pub struct RegionContent<'t, O> {
    pub statements: Vec<RegionStatement<O>>,
    /// The yielded names of a directed graph.
    pub yields: Vec<Spanned<&'t str>>,
}

/// A parsed statement together with the content of every region beneath it.
///
/// Dereferences to the root statement. Two parses are equal when their
/// statements are, wherever they appear in the source.
#[derive(Clone, Debug)]
pub struct Parsed<'t, O> {
    root: O,
    /// Region contents in the order the parse driver reached them, which
    /// depends only on the statements.
    contents: Vec<RegionContent<'t, O>>,
    /// Where each region's content is, by the region's span.
    index: HashMap<(usize, usize), usize>,
}

impl<'t, O> Parsed<'t, O> {
    pub(crate) fn new(root: O) -> Self {
        Self {
            root,
            contents: Vec::new(),
            index: HashMap::new(),
        }
    }

    pub(crate) fn insert(&mut self, region: &Region, content: RegionContent<'t, O>) {
        self.index
            .insert((region.span.start, region.span.end), self.contents.len());
        self.contents.push(content);
    }

    /// The root statement.
    pub fn root(&self) -> &O {
        &self.root
    }

    /// The root statement, discarding the regions.
    pub fn into_root(self) -> O {
        self.root
    }

    /// The content of `region`, which belongs to a statement of this parse.
    ///
    /// # Panics
    ///
    /// If `region` comes from a different parse.
    pub fn region(&self, region: &Region) -> &RegionContent<'t, O> {
        let index = self.index[&(region.span.start, region.span.end)];
        &self.contents[index]
    }
}

impl<O: PartialEq> PartialEq for Parsed<'_, O> {
    fn eq(&self, other: &Self) -> bool {
        self.root == other.root && self.contents == other.contents
    }
}

/// A parsed value compares equal to the value it holds.
impl<O: PartialEq> PartialEq<O> for Parsed<'_, O> {
    fn eq(&self, other: &O) -> bool {
        self.root == *other
    }
}

impl<O> std::ops::Deref for Parsed<'_, O> {
    type Target = O;

    fn deref(&self) -> &O {
        &self.root
    }
}
