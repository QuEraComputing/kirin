//! Constructors, kinds, and a statics fixture shared by the integration tests.
#![allow(dead_code)]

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
    Int(IntStaticCon<IntKind>),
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
            Self::Fn => FnStaticCon.signature(),
            Self::Unit => UnitStaticCon.signature(),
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
            Self::Int(con) => con.eval(args),
            Self::Fn => StaticSig::<IntKind>::eval(&FnStaticCon, args),
            Self::Unit => StaticSig::<IntKind>::eval(&UnitStaticCon, args),
            Self::Token | Self::Tuple | Self::Tensor => None,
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

    pub fn int_con(&mut self, con: IntStaticCon<IntKind>, args: Vec<StaticTermId>) -> StaticTermId {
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

    /// The tuple type `Tuple([items])`.
    pub fn tuple(&mut self, items: Vec<StaticTermId>) -> StaticTermId {
        let items = self.types(items);
        self.term(StaticTerm::Constructor(TestCon::Tuple, vec![items]))
    }

    pub fn token(&mut self) -> StaticTermId {
        self.term(StaticTerm::Constructor(TestCon::Token, vec![]))
    }

    /// `∀…∀. int(leaf + 1 + … + 1)` with `levels` binders and `levels`
    /// additions, deep enough to overflow the call stack of a recursive walk
    /// when `levels` is large.
    pub fn deep(&mut self, leaf: StaticTermId, levels: usize) -> StaticTermId {
        let one = self.lit(1);
        let sum = (0..levels).fold(leaf, |sum, _| {
            self.int_con(IntStaticCon::Add, vec![sum, one])
        });
        let singleton = self.int_con(IntStaticCon::IntOf, vec![sum]);
        (0..levels).fold(singleton, |body, _| {
            self.term(StaticTerm::Forall(int(), body))
        })
    }

    /// The number of binders and constructors above the leftmost leaf of a
    /// term built by [`Self::deep`], and that leaf.
    pub fn deep_leaf(&self, mut term: StaticTermId) -> (usize, usize, &TestTerm) {
        let (mut binders, mut constructors) = (0, 0);
        loop {
            match self.statics.term(term) {
                StaticTerm::Forall(_, body) => {
                    binders += 1;
                    term = *body;
                }
                StaticTerm::Constructor(_, args) => {
                    constructors += 1;
                    term = args[0];
                }
                leaf => return (binders, constructors, leaf),
            }
        }
    }

    /// `term` as text, under `depth` binders named `a0` (outermost) onwards.
    pub fn show(&self, term: StaticTermId, depth: usize) -> String {
        self.statics.display(term, depth).to_string()
    }

    pub fn check(&self, term: StaticTermId) -> Result<TestKind, KindError<IntKind>> {
        self.statics.check_kind(term)
    }
}
