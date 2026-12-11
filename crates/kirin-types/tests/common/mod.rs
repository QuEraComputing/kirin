//! Constructors, kinds, and a statics fixture shared by the integration tests.
#![allow(dead_code)]

pub mod infer;

use std::fmt;

use kirin_types::{
    BaseKind, BoolStaticCon, FnStaticCon, IntKind, IntKindT, IntStaticCon, Kind, KindError,
    KindValue, StaticCon, StaticSig, StaticTerm, StaticTermId, Statics, TypeSig, UnitStaticCon,
};

/// The `bool`, `int`, `Fn` and `unit` constructors plus:
///  - `token : () ⇒ type`, a type with no structure to stand in wherever a
///    test needs some type,
///  - `Tuple : ([type]) ⇒ type`, a language-defined tuple type,
///  - `Tensor : (type, [int]) ⇒ type`, a type indexed by a list of ints.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum TestCon {
    Bool(BoolStaticCon<IntKind>),
    Int(IntStaticCon),
    Fn,
    Unit,
    Token,
    Tuple,
    Tensor,
}

impl StaticSig<IntKind> for TestCon {
    fn signature(&self) -> StaticCon<IntKind> {
        match self {
            Self::Bool(con) => con.signature(),
            Self::Int(con) => con.signature(),
            Self::Fn => StaticSig::<IntKind>::signature(&FnStaticCon),
            Self::Unit => StaticSig::<IntKind>::signature(&UnitStaticCon),
            Self::Token => StaticCon {
                args: vec![],
                result: BaseKind::Type,
            },
            Self::Tuple => StaticCon {
                args: vec![types()],
                result: BaseKind::Type,
            },
            Self::Tensor => StaticCon {
                args: vec![ty(), Kind::Seq(BaseKind::Index(IntKind))],
                result: BaseKind::Type,
            },
        }
    }

    fn eval(&self, args: &[KindValue<IntKindT>]) -> Option<KindValue<IntKindT>> {
        match self {
            Self::Bool(con) => con.eval(args),
            Self::Int(con) => StaticSig::<IntKind>::eval(con, args),
            Self::Fn | Self::Unit | Self::Token | Self::Tuple | Self::Tensor => None,
        }
    }

    fn as_bool_con(&self) -> Option<&BoolStaticCon<IntKind>> {
        match self {
            Self::Bool(con) => Some(con),
            _ => None,
        }
    }
}

impl fmt::Display for TestCon {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bool(con) => con.fmt(f),
            Self::Int(con) => con.fmt(f),
            Self::Fn => FnStaticCon.fmt(f),
            Self::Unit => UnitStaticCon.fmt(f),
            Self::Token => f.write_str("token"),
            Self::Tuple => f.write_str("Tuple"),
            Self::Tensor => f.write_str("Tensor"),
        }
    }
}

/// `liar : () ⇒ int`, whose `eval` wrongly gives a `bool`: a dialect bug
/// that `reduce` must report.
#[derive(Clone, PartialEq)]
pub struct Liar;

impl StaticSig<IntKind> for Liar {
    fn signature(&self) -> StaticCon<IntKind> {
        StaticCon {
            args: vec![],
            result: BaseKind::Index(IntKind),
        }
    }

    fn eval(&self, _: &[KindValue<IntKindT>]) -> Option<KindValue<IntKindT>> {
        Some(KindValue::Bool(true))
    }
}

impl fmt::Display for Liar {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("liar")
    }
}

pub type TestKind = Kind<IntKind>;
pub type TestTerm = StaticTerm<IntKind, TestCon>;

pub fn int() -> TestKind {
    Kind::Base(BaseKind::Index(IntKind))
}

pub fn boolean() -> TestKind {
    Kind::Base(BaseKind::Bool)
}

pub fn ty() -> TestKind {
    Kind::Base(BaseKind::Type)
}

/// `[type]`, the kind of a list of types.
pub fn types() -> TestKind {
    Kind::Seq(BaseKind::Type)
}

/// A signature with no existentials or asserts.
pub fn universal(
    quantifiers: Vec<TestKind>,
    guards: Vec<StaticTermId>,
    args: Vec<StaticTermId>,
    results: Vec<StaticTermId>,
) -> TypeSig<IntKind> {
    TypeSig {
        quantifiers,
        guards,
        args,
        existentials: vec![],
        asserts: vec![],
        results,
    }
}

/// Statics plus shorthands for building terms.
pub struct Fixture {
    pub statics: Statics<IntKind, TestCon>,
}

impl Fixture {
    pub fn new() -> Self {
        Self {
            statics: Statics::default(),
        }
    }

    pub fn term(&mut self, term: TestTerm) -> StaticTermId {
        self.statics.alloc(term)
    }

    pub fn bound(&mut self, i: usize) -> StaticTermId {
        self.term(StaticTerm::Bound(i))
    }

    /// A fresh free variable of kind `kind`, as a term.
    pub fn free(&mut self, kind: TestKind) -> StaticTermId {
        let var = self.statics.fresh_var(kind, None);
        self.term(StaticTerm::Free(var))
    }

    pub fn int_con(&mut self, con: IntStaticCon, args: Vec<StaticTermId>) -> StaticTermId {
        self.term(StaticTerm::Constructor(TestCon::Int(con), args))
    }

    pub fn bool_con(
        &mut self,
        con: BoolStaticCon<IntKind>,
        args: Vec<StaticTermId>,
    ) -> StaticTermId {
        self.term(StaticTerm::Constructor(TestCon::Bool(con), args))
    }

    /// The `int` literal `n`.
    pub fn lit(&mut self, n: i64) -> StaticTermId {
        self.term(StaticTerm::Lit(KindValue::Index(IntKindT(n))))
    }

    /// The `bool` literal `b`.
    pub fn bool_lit(&mut self, b: bool) -> StaticTermId {
        self.term(StaticTerm::Lit(KindValue::Bool(b)))
    }

    /// The list of types `[items]`.
    pub fn types(&mut self, items: Vec<StaticTermId>) -> StaticTermId {
        self.term(StaticTerm::Seq(BaseKind::Type, items))
    }

    /// The function type `Fn(args, results)`.
    pub fn fun(&mut self, args: StaticTermId, results: StaticTermId) -> StaticTermId {
        self.term(StaticTerm::Constructor(TestCon::Fn, vec![args, results]))
    }

    pub fn unit(&mut self) -> StaticTermId {
        self.term(StaticTerm::Constructor(TestCon::Unit, vec![]))
    }

    pub fn token(&mut self) -> StaticTermId {
        self.term(StaticTerm::Constructor(TestCon::Token, vec![]))
    }

    pub fn check(&self, term: StaticTermId) -> Result<TestKind, KindError<IntKind>> {
        self.statics.check_kind(term)
    }
}
