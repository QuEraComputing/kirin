//! Compiled layout probes for GraphFunctionLanguage, shared by the layout
//! example and the drift test in `tests/probe.rs`.
use kirin::prelude::*;
use kirin_arith::{Arith, ArithType, ArithValue};
use kirin_cf::ControlFlow;
use kirin_constant::Constant;
use kirin_function::{Call, Return};
use kirin_ir::{Item, LinkedListNode, StatementParent};
use std::alloc::Layout;

pub type Cf = ControlFlow<ArithType>;
pub type Calls = Call<ArithType>;
pub type Sig = Signature<ArithType>;

/// Mirrors the variants of GraphFunctionLanguage, including the function
/// signatures that bound the savings from boxing. `Shape<Calls, Cf, Sig>` must
/// have the real language's layout; `tests/probe.rs` checks it.
#[allow(dead_code)]
pub enum Shape<C, F, S> {
    Function(CFG, S),
    Graph(DiGraph, S),
    Linear(Block, S),
    Undirected(UnGraph, S),
    Declaration(S),
    Eval(SSAValue, SSAValue, DiGraph, ResultValue),
    Arithmetic(Arith<ArithType>),
    Branch(F),
    Literal(Constant<ArithValue, ArithType>),
    Call(C),
    Return(Return<ArithType>),
}

/// Mirrors `kirin_ir::StatementInfo`, which only accepts a `Dialect`, so a
/// probe gets a statement slot as well. `tests/probe.rs` checks that the
/// mirror gives the real language's slot.
#[allow(dead_code)]
struct ProbeInfo<P> {
    node: LinkedListNode<Statement>,
    parent: Option<StatementParent>,
    definition: P,
}

/// Which payloads a probe moves behind a `Box`.
#[derive(Clone, Copy)]
pub struct Boxed {
    pub call: bool,
    pub cf: bool,
    pub sig: bool,
}

pub struct Probe {
    pub name: &'static str,
    pub language: Layout,
    pub statement_slot: Layout,
    pub boxed: Boxed,
}

impl Probe {
    const fn of<C, F, S>(name: &'static str, boxed: Boxed) -> Self {
        Self {
            name,
            language: Layout::new::<Shape<C, F, S>>(),
            statement_slot: Layout::new::<Item<ProbeInfo<Shape<C, F, S>>>>(),
            boxed,
        }
    }

    /// The first probe is the inline language.
    pub const ALL: [Self; 5] = [
        Self::of::<Calls, Cf, Sig>(
            "inline",
            Boxed {
                call: false,
                cf: false,
                sig: false,
            },
        ),
        Self::of::<Box<Calls>, Cf, Sig>(
            "boxed Call",
            Boxed {
                call: true,
                cf: false,
                sig: false,
            },
        ),
        Self::of::<Calls, Box<Cf>, Sig>(
            "boxed Cf",
            Boxed {
                call: false,
                cf: true,
                sig: false,
            },
        ),
        Self::of::<Box<Calls>, Box<Cf>, Sig>(
            "both",
            Boxed {
                call: true,
                cf: true,
                sig: false,
            },
        ),
        Self::of::<Box<Calls>, Box<Cf>, Box<Sig>>(
            "both and signatures",
            Boxed {
                call: true,
                cf: true,
                sig: true,
            },
        ),
    ];
}
