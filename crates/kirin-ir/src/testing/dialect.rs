//! A minimal dialect for the crate's own unit tests.
//!
//! Deliberately smaller than `tests/common.rs`'s `BuilderDialect`: it carries
//! only what the in-crate tests need — operands, so values have uses, and a
//! terminator, so blocks have a body to summarize, and a result-producing
//! statement and an edge statement, so graph mirrors have edges to forge, and
//! one statement owning a block, so a statement can enclose others. Successors
//! and the other bodies are covered by the integration tests, which reach the
//! same code through the public API.

use crate::{
    Block, BranchStatement, BuilderStageInfo, CFG, DiGraph, Dialect, HasArgumentFields,
    HasArguments, HasArgumentsMut, HasBlocks, HasBlocksMut, HasCFG, HasCFGMut, HasDigraphs,
    HasDigraphsMut, HasResultFields, HasResults, HasResultsMut, HasSuccessors, HasSuccessorsMut,
    HasSymbols, HasSymbolsMut, HasUngraphs, HasUngraphsMut, IsConstant, IsEdge, IsPure,
    IsSpeculatable, IsTerminator, Placeholder, ResultValue, SSAValue, Successor, Symbol, UnGraph,
    ValueField,
};

#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub(crate) enum TestType {
    #[default]
    Any,
    I32,
}

impl std::fmt::Display for TestType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TestType::Any => write!(f, "any"),
            TestType::I32 => write!(f, "i32"),
        }
    }
}

impl Placeholder for TestType {
    fn placeholder() -> Self {
        Self::Any
    }
}

/// - `Nop`: no operands, no results
/// - `Add(a, b)` / `Use(a)`: operand slots, so a value can have several uses
/// - `Return`: a terminator
/// - `Def(r)`: one result, so a `DiGraph` member can feed another
/// - `Wire(r)`: an edge statement, whose result is an `UnGraph` wire
/// - `Region(b)`: owns the block `b`, so it encloses `b`'s statements
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum TestLang {
    Nop,
    Add(SSAValue, SSAValue),
    Use(SSAValue),
    Return,
    Def(ResultValue),
    Wire(ResultValue),
    Region(Block),
}

impl<'a> HasArguments<'a> for TestLang {
    type Iter = std::vec::IntoIter<&'a SSAValue>;
    fn arguments(&'a self) -> Self::Iter {
        match self {
            TestLang::Add(a, b) => vec![a, b].into_iter(),
            TestLang::Use(a) => vec![a].into_iter(),
            _ => vec![].into_iter(),
        }
    }
}

impl<'a> HasArgumentsMut<'a> for TestLang {
    type IterMut = std::vec::IntoIter<&'a mut SSAValue>;
    fn arguments_mut(&'a mut self) -> Self::IterMut {
        match self {
            TestLang::Add(a, b) => vec![a, b].into_iter(),
            TestLang::Use(a) => vec![a].into_iter(),
            _ => vec![].into_iter(),
        }
    }
}

impl<'a> HasArgumentFields<'a> for TestLang {
    type Iter = std::vec::IntoIter<ValueField<'a, SSAValue>>;
    fn argument_fields(&'a self) -> Self::Iter {
        self.arguments()
            .map(ValueField::Single)
            .collect::<Vec<_>>()
            .into_iter()
    }
}

impl<'a> HasSymbols<'a> for TestLang {
    type Iter = std::iter::Empty<&'a Symbol>;
    fn symbols(&'a self) -> Self::Iter {
        std::iter::empty()
    }
}

impl<'a> HasSymbolsMut<'a> for TestLang {
    type IterMut = std::iter::Empty<&'a mut Symbol>;
    fn symbols_mut(&'a mut self) -> Self::IterMut {
        std::iter::empty()
    }
}

impl IsTerminator for TestLang {
    fn is_terminator(&self) -> bool {
        matches!(self, TestLang::Return)
    }
}

impl IsEdge for TestLang {
    fn is_edge(&self) -> bool {
        matches!(self, TestLang::Wire(_))
    }
}

impl<'a> HasResults<'a> for TestLang {
    type Iter = std::option::IntoIter<&'a ResultValue>;
    fn results(&'a self) -> Self::Iter {
        match self {
            TestLang::Def(r) | TestLang::Wire(r) => Some(r).into_iter(),
            _ => None.into_iter(),
        }
    }
}

impl<'a> HasResultsMut<'a> for TestLang {
    type IterMut = std::option::IntoIter<&'a mut ResultValue>;
    fn results_mut(&'a mut self) -> Self::IterMut {
        match self {
            TestLang::Def(r) | TestLang::Wire(r) => Some(r).into_iter(),
            _ => None.into_iter(),
        }
    }
}

impl<'a> HasResultFields<'a> for TestLang {
    type Iter = std::option::IntoIter<ValueField<'a, ResultValue>>;
    fn result_fields(&'a self) -> Self::Iter {
        self.results().next().map(ValueField::Single).into_iter()
    }
}

impl<'a> HasBlocks<'a> for TestLang {
    type Iter = std::option::IntoIter<&'a Block>;
    fn blocks(&'a self) -> Self::Iter {
        match self {
            TestLang::Region(b) => Some(b).into_iter(),
            _ => None.into_iter(),
        }
    }
}

impl<'a> HasBlocksMut<'a> for TestLang {
    type IterMut = std::option::IntoIter<&'a mut Block>;
    fn blocks_mut(&'a mut self) -> Self::IterMut {
        match self {
            TestLang::Region(b) => Some(b).into_iter(),
            _ => None.into_iter(),
        }
    }
}

/// The remaining `Dialect` supertraits, none of which this dialect exercises.
macro_rules! empty_impls {
    ($ty:ty) => {
        impl<'a> HasCFG<'a> for $ty {
            type Iter = std::iter::Empty<&'a CFG>;
            fn cfgs(&'a self) -> Self::Iter {
                std::iter::empty()
            }
        }
        impl<'a> HasCFGMut<'a> for $ty {
            type IterMut = std::iter::Empty<&'a mut CFG>;
            fn cfgs_mut(&'a mut self) -> Self::IterMut {
                std::iter::empty()
            }
        }
        impl<'a> HasDigraphs<'a> for $ty {
            type Iter = std::iter::Empty<&'a DiGraph>;
            fn digraphs(&'a self) -> Self::Iter {
                std::iter::empty()
            }
        }
        impl<'a> HasDigraphsMut<'a> for $ty {
            type IterMut = std::iter::Empty<&'a mut DiGraph>;
            fn digraphs_mut(&'a mut self) -> Self::IterMut {
                std::iter::empty()
            }
        }
        impl<'a> HasUngraphs<'a> for $ty {
            type Iter = std::iter::Empty<&'a UnGraph>;
            fn ungraphs(&'a self) -> Self::Iter {
                std::iter::empty()
            }
        }
        impl<'a> HasUngraphsMut<'a> for $ty {
            type IterMut = std::iter::Empty<&'a mut UnGraph>;
            fn ungraphs_mut(&'a mut self) -> Self::IterMut {
                std::iter::empty()
            }
        }
        impl<'a> HasSuccessors<'a> for $ty {
            type Iter = std::iter::Empty<&'a Successor>;
            fn successors(&'a self) -> Self::Iter {
                std::iter::empty()
            }
        }
        impl<'a> HasSuccessorsMut<'a> for $ty {
            type IterMut = std::iter::Empty<&'a mut Successor>;
            fn successors_mut(&'a mut self) -> Self::IterMut {
                std::iter::empty()
            }
        }
        impl IsConstant for $ty {
            fn is_constant(&self) -> bool {
                false
            }
        }
        impl IsPure for $ty {
            fn is_pure(&self) -> bool {
                true
            }
        }
        impl IsSpeculatable for $ty {
            fn is_speculatable(&self) -> bool {
                true
            }
        }
        impl BranchStatement for $ty {
            fn successor_operands(&self, _index: usize) -> Option<&[SSAValue]> {
                None
            }
            fn successor_operands_mut(&mut self, _index: usize) -> Option<&mut Vec<SSAValue>> {
                None
            }
        }
        impl crate::YieldsIntoResults for $ty {
            fn without_results(&self, _dropped: &[usize]) -> Option<Self> {
                None
            }
            fn without_yielded(&self, _dropped: &[usize]) -> Option<Self> {
                None
            }
            fn results_from_yields(&self) -> Option<crate::ResultsFromYields> {
                None
            }
        }
    };
}

empty_impls!(TestLang);

impl Dialect for TestLang {
    type Type = TestType;
    type Signatures = crate::ShapeSemantics;
}

/// An empty builder stage over [`TestLang`].
pub(crate) fn new_stage() -> BuilderStageInfo<TestLang> {
    BuilderStageInfo::default()
}

impl crate::HasModuleSymbols for TestLang {}
