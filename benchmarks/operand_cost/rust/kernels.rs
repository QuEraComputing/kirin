use crate::fixture::{Body, Extra, Flow, Math, Op};
use kirin::prelude::*;
use std::{array, slice};

/// Which operand enumeration an input kernel uses.
pub const GENERATED: u8 = 0;
/// A handwritten external iterator with the generated iterator's item type.
pub const HAND_ITER: u8 = 1;
/// A handwritten callback, which the compiler can inline into the caller.
pub const HAND_CALLBACK: u8 = 2;
/// A second instance of `HAND_ITER`, timed against it as an A/A control:
/// any gap between the two is layout or machine noise. Kernels end with
/// [`distinct`] so that the copy compiles to its own function instead of
/// an alias that `MergeFunctions` folds into `HAND_ITER`.
pub const HAND_ITER_COPY: u8 = 3;

/// Zero, computed from an opaque `PATH`. Each path's kernel then holds a
/// different constant, so two otherwise identical instances keep separate
/// code at separate addresses. It costs one operation per kernel call, the
/// same on every path.
fn distinct<const PATH: u8>() -> usize {
    std::hint::black_box(usize::from(PATH)) ^ usize::from(PATH)
}

/// Handwritten operand iterator: one flat enum over every operand layout
/// in `Op`, with the same `Iterator<Item = &SSAValue>` shape as
/// `HasArguments::Iter`. Like the generated iterators, it overrides `next`
/// but not `fold`, so `for_each` steps through `next`.
pub enum Operands<'a> {
    Pair(array::IntoIter<&'a SSAValue, 2>),
    Slice(slice::Iter<'a, SSAValue>),
    Branch(
        Option<&'a SSAValue>,
        slice::Iter<'a, SSAValue>,
        slice::Iter<'a, SSAValue>,
    ),
}

impl<'a> Iterator for Operands<'a> {
    type Item = &'a SSAValue;

    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Operands::Pair(it) => it.next(),
            Operands::Slice(it) => it.next(),
            Operands::Branch(condition, then, other) => condition
                .take()
                .or_else(|| then.next())
                .or_else(|| other.next()),
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let len = match self {
            Operands::Pair(it) => it.len(),
            Operands::Slice(it) => it.len(),
            Operands::Branch(condition, then, other) => {
                usize::from(condition.is_some()) + then.len() + other.len()
            }
        };
        (len, Some(len))
    }
}

// The handwritten controls name every variant of `Op`, as the derive must,
// and visit the same fields in the same order as the generated accessors.
impl Op {
    pub fn operands(&self) -> Operands<'_> {
        match self {
            Op::Math(
                Math::Add { lhs, rhs, .. }
                | Math::Sub { lhs, rhs, .. }
                | Math::Mul { lhs, rhs, .. }
                | Math::Div { lhs, rhs, .. }
                | Math::Rem { lhs, rhs, .. },
            ) => Operands::Pair([lhs, rhs].into_iter()),
            Op::Math(Math::Neg { operand: v, .. }) | Op::Extra(Extra::Return(v)) => {
                Operands::Slice(slice::from_ref(v).iter())
            }
            Op::Flow(Flow::Branch { args, .. }) | Op::Extra(Extra::Call(args, _)) => {
                Operands::Slice(args.iter())
            }
            Op::Flow(Flow::ConditionalBranch {
                condition,
                true_args,
                false_args,
                ..
            }) => Operands::Branch(Some(condition), true_args.iter(), false_args.iter()),
            Op::Math(Math::__Phantom(_))
            | Op::Flow(Flow::__Phantom(_))
            | Op::Extra(Extra::Literal(..)) => Operands::Slice([].iter()),
            // `Arith` and `ControlFlow` are `#[non_exhaustive]`. Every variant
            // that exists is listed above, so this arm matches nothing.
            _ => unreachable!("unlisted dialect variant"),
        }
    }

    pub fn inputs(&self, mut f: impl FnMut(SSAValue)) {
        match self {
            Op::Math(
                Math::Add { lhs, rhs, .. }
                | Math::Sub { lhs, rhs, .. }
                | Math::Mul { lhs, rhs, .. }
                | Math::Div { lhs, rhs, .. }
                | Math::Rem { lhs, rhs, .. },
            ) => {
                f(*lhs);
                f(*rhs);
            }
            Op::Math(Math::Neg { operand: v, .. }) | Op::Extra(Extra::Return(v)) => f(*v),
            Op::Flow(Flow::Branch { args, .. }) | Op::Extra(Extra::Call(args, _)) => {
                args.iter().copied().for_each(f)
            }
            Op::Flow(Flow::ConditionalBranch {
                condition,
                true_args,
                false_args,
                ..
            }) => {
                f(*condition);
                true_args.iter().chain(false_args).copied().for_each(f)
            }
            Op::Math(Math::__Phantom(_))
            | Op::Flow(Flow::__Phantom(_))
            | Op::Extra(Extra::Literal(..)) => (),
            // `Arith` and `ControlFlow` are `#[non_exhaustive]`. Every variant
            // that exists is listed above, so this arm matches nothing.
            _ => unreachable!("unlisted dialect variant"),
        }
    }

    pub fn output(&self) -> Option<ResultValue> {
        match self {
            Op::Math(
                Math::Add { result, .. }
                | Math::Sub { result, .. }
                | Math::Mul { result, .. }
                | Math::Div { result, .. }
                | Math::Rem { result, .. }
                | Math::Neg { result, .. },
            )
            | Op::Extra(Extra::Call(_, result) | Extra::Literal(_, result)) => Some(*result),
            Op::Flow(Flow::Branch { .. } | Flow::ConditionalBranch { .. })
            | Op::Extra(Extra::Return(_))
            | Op::Math(Math::__Phantom(_))
            | Op::Flow(Flow::__Phantom(_)) => None,
            // `Arith` and `ControlFlow` are `#[non_exhaustive]`. Every variant
            // that exists is listed above, so this arm matches nothing.
            _ => unreachable!("unlisted dialect variant"),
        }
    }
}

#[derive(Default, Debug, PartialEq, Eq)]
pub struct Score(pub usize, pub usize);
impl Score {
    fn record(&mut self, value: usize) {
        self.0 += 1;
        self.1 = self.1.rotate_left(5) ^ value;
    }
}

impl Body {
    fn visit(&self, mut f: impl FnMut(Statement)) {
        for block in self.cfg.blocks(&self.stage) {
            for stmt in block
                .statements(&self.stage)
                .chain(block.terminator(&self.stage))
            {
                f(stmt);
            }
        }
    }

    pub fn check(&self, other: &Body, n: usize) {
        for b in [self, other] {
            verify_derived(&b.stage).unwrap();
            assert_eq!(b.outputs::<false>().0, n);
        }
        assert_eq!(self.blocks::<false>(), other.blocks::<false>());
        self.visit(|id| {
            let op = id.definition(&self.stage);
            assert_eq!(op, id.definition(&other.stage));
            op.check_controls();
            if let Some(v) = op.output() {
                let a = v.expect_info(&self.stage);
                let b = v.expect_info(&other.stage);
                assert_eq!((a.kind(), a.ty(), a.uses()), (b.kind(), b.ty(), b.uses()));
            }
        });
    }

    pub fn inputs<const PATH: u8, const FOLLOW: bool, const BULK: bool>(&self) -> Score {
        let mut score = Score::default();
        self.visit(|id| {
            let op = id.definition(&self.stage);
            let mut f = |v: SSAValue| {
                let key = if FOLLOW {
                    match v.expect_info(&self.stage).kind() {
                        SSAKind::Result(stmt, _) => usize::from(matches!(
                            stmt.definition(&self.stage),
                            Op::Math(Math::Add { .. })
                        )),
                        SSAKind::BlockArgument(..) => 2,
                        _ => unreachable!(),
                    }
                } else {
                    Id::from(v).raw()
                };
                score.record(key);
            };
            match PATH {
                GENERATED if BULK => op.arguments().copied().for_each(f),
                GENERATED => {
                    for &v in op.arguments() {
                        f(v);
                    }
                }
                HAND_ITER | HAND_ITER_COPY if BULK => op.operands().copied().for_each(f),
                HAND_ITER | HAND_ITER_COPY => {
                    for &v in op.operands() {
                        f(v);
                    }
                }
                _ => op.inputs(f),
            }
        });
        score.1 ^= distinct::<PATH>();
        score
    }

    pub fn outputs<const GENERATED: bool>(&self) -> Score {
        let mut score = Score::default();
        self.visit(|id| {
            let op = id.definition(&self.stage);
            if GENERATED {
                for &value in op.results() {
                    score.record(Id::from(value).raw());
                }
            } else if let Some(value) = op.output() {
                score.record(Id::from(value).raw());
            }
        });
        score
    }

    pub fn dispatch<const GENERATED: bool>(&self) -> Score {
        let mut score = Score::default();
        self.visit(|id| {
            let op = id.definition(&self.stage);
            let term = if GENERATED {
                op.is_terminator()
            } else {
                match op {
                    Op::Math(m) => m.is_terminator(),
                    Op::Flow(c) => c.is_terminator(),
                    Op::Extra(e) => e.is_terminator(),
                }
            };
            score.record(term.into());
        });
        score
    }

    pub fn blocks<const GENERATED: bool>(&self) -> Score {
        let mut score = Score::default();
        let mut f = |id: Statement| score.record(Id::from(id).raw());
        if GENERATED {
            self.visit(f);
        } else {
            for block in self.cfg.blocks(&self.stage) {
                let info = block.expect_info(&self.stage);
                let mut current = info.statements().head().copied();
                while let Some(id) = current {
                    f(id);
                    current = *id.next(&self.stage);
                }
                if let Some(id) = info.terminator() {
                    f(id);
                }
            }
        }
        score
    }
}

impl Op {
    /// Every handwritten control yields exactly what the generated accessors yield.
    pub fn check_controls(&self) {
        let mut called = Vec::new();
        self.inputs(|arg| called.push(arg));
        assert!(self.arguments().copied().eq(called.iter().copied()));
        assert!(self.operands().copied().eq(called.iter().copied()));
        assert_eq!(
            self.operands().size_hint(),
            (called.len(), Some(called.len()))
        );
        let folded = self.operands().fold(Vec::new(), |mut v, &a| {
            v.push(a);
            v
        });
        assert_eq!(folded, called);
        assert!(self.results().copied().eq(self.output()));
    }
}

pub type Kernel = fn(&Body) -> Score;

/// Each row times a subject against a control. Rows ending in `_callback`
/// compare two handwritten shapes (external iterator vs callback), and
/// `inputs_aa` times one handwritten kernel against an identical copy to
/// measure noise. Every other row compares generated code with a
/// handwritten equivalent.
pub const WALKS: [(&str, Kernel, Kernel); 10] = [
    (
        "inputs",
        Body::inputs::<GENERATED, false, false>,
        Body::inputs::<HAND_ITER, false, false>,
    ),
    (
        "inputs_for_each",
        Body::inputs::<GENERATED, false, true>,
        Body::inputs::<HAND_ITER, false, true>,
    ),
    (
        "inputs_callback",
        Body::inputs::<HAND_ITER, false, false>,
        Body::inputs::<HAND_CALLBACK, false, false>,
    ),
    (
        "definitions_for_each",
        Body::inputs::<GENERATED, true, true>,
        Body::inputs::<HAND_ITER, true, true>,
    ),
    ("outputs", Body::outputs::<true>, Body::outputs::<false>),
    ("dispatch", Body::dispatch::<true>, Body::dispatch::<false>),
    ("blocks", Body::blocks::<true>, Body::blocks::<false>),
    (
        "definitions",
        Body::inputs::<GENERATED, true, false>,
        Body::inputs::<HAND_ITER, true, false>,
    ),
    (
        "definitions_callback",
        Body::inputs::<HAND_ITER, true, false>,
        Body::inputs::<HAND_CALLBACK, true, false>,
    ),
    (
        "inputs_aa",
        Body::inputs::<HAND_ITER, false, false>,
        Body::inputs::<HAND_ITER_COPY, false, false>,
    ),
];

/// Bundles per container sample, so that one call does microseconds of work
/// rather than the few nanoseconds of a single read.
pub const BUNDLES: usize = 4096;

/// A derived single `Vec` field, read through `HasArguments` or natively.
#[derive(HasArguments)]
#[kirin(type = i64)]
pub struct Bundle {
    pub values: Vec<SSAValue>,
}

impl Bundle {
    /// `GENERATED` reads through `HasArguments`; `HAND_ITER` and its copy
    /// read the field's native slice iterator.
    pub fn read<const PATH: u8>(&self) -> usize {
        let checksum = |v: &SSAValue| Id::from(*v).raw();
        match PATH {
            GENERATED => self.arguments().map(checksum).sum(),
            HAND_ITER | HAND_ITER_COPY => self.values.iter().map(checksum).sum(),
            _ => unreachable!("container reads have no callback form"),
        }
    }

    /// `BUNDLES` bundles of `len` IDs each.
    pub fn many(len: usize) -> Vec<Bundle> {
        (0..BUNDLES)
            .map(|b| Bundle {
                values: (1..=len).map(|i| TestSSAValue(b + i).into()).collect(),
            })
            .collect()
    }

    pub fn read_all<const PATH: u8>(bundles: &[Bundle]) -> usize {
        bundles.iter().map(Bundle::read::<PATH>).sum::<usize>() ^ distinct::<PATH>()
    }
}
