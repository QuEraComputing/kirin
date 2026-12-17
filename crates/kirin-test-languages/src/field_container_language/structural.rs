//! Structural SSA lists used by the builder, rewrite and round-trip tests.
use kirin_arith::ArithType;
use kirin_ir::{Dialect, Placeholder as _, ResultValue, SSAValue};
use smallvec::SmallVec;

pub type AliasedResults = Vec<ResultValue>;

#[derive(Debug, Clone, PartialEq)]
pub struct Inputs(pub Vec<SSAValue>);

impl AsRef<[SSAValue]> for Inputs {
    fn as_ref(&self) -> &[SSAValue] {
        &self.0
    }
}

impl AsMut<[SSAValue]> for Inputs {
    fn as_mut(&mut self) -> &mut [SSAValue] {
        &mut self.0
    }
}

// An unrelated second slice view: derived code must name the SSA element
// type, or every `AsRef`/`AsMut` call on `Inputs` is ambiguous.
impl AsRef<[u8]> for Inputs {
    fn as_ref(&self) -> &[u8] {
        &[]
    }
}

impl AsMut<[u8]> for Inputs {
    fn as_mut(&mut self) -> &mut [u8] {
        &mut []
    }
}

impl From<Vec<SSAValue>> for Inputs {
    fn from(values: Vec<SSAValue>) -> Self {
        Self(values)
    }
}

#[derive(
    Debug, Clone, PartialEq, Dialect, kirin_chumsky::HasParser, kirin_derive_chumsky::PrettyPrint,
)]
#[kirin(builders, type = ArithType, crate = kirin_ir)]
#[chumsky(crate = kirin_chumsky)]
#[pretty(crate = kirin_prettyless)]
pub enum StructuralLists {
    #[chumsky(format = "$pair ({args}) -> {outputs:type}")]
    Pair {
        args: [SSAValue; 2],
        outputs: [ResultValue; 2],
    },
    #[chumsky(format = "$inline ({args})[ -> {outputs:type}]")]
    Inline {
        args: SmallVec<[SSAValue; 2]>,
        outputs: SmallVec<[ResultValue; 2]>,
    },
    #[chumsky(format = "$boxed ({args}) -> {outputs:type}")]
    Boxed {
        args: Box<[SSAValue]>,
        outputs: Box<[ResultValue; 2]>,
    },
    #[chumsky(format = "$custom ({args})[ -> {outputs:type}]")]
    Custom {
        #[kirin(arguments)]
        args: Inputs,
        #[kirin(results)]
        outputs: AliasedResults,
    },
    #[chumsky(format = "$single ({args}) -> {outputs:type}")]
    Single {
        args: Box<SSAValue>,
        outputs: Box<ResultValue>,
    },
    #[chumsky(format = "$fixed ({args}) -> {first:type}, {second:type}[, {rest:type}]")]
    Fixed {
        args: Vec<SSAValue>,
        first: [ResultValue; 1],
        second: Box<ResultValue>,
        rest: Vec<ResultValue>,
    },
    #[chumsky(format = "$fxarg {a}, {b}")]
    FxArg { a: [SSAValue; 1], b: Box<SSAValue> },
    #[chumsky(format = "$boxed_custom ({args})")]
    BoxedCustom {
        #[kirin(arguments)]
        args: Box<Inputs>,
    },
}
