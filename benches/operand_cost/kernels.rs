use crate::fixture::{Body, Extra, Flow, Math, Op};
use kirin::prelude::*;

// Both implementations visit precisely the same fields, including variadic
// operands, repeated uses, block arguments and separately stored terminators.
impl Op {
    fn inputs(&self, mut f: impl FnMut(SSAValue)) {
        match self {
            Op::Math(Math::Add { lhs, rhs, .. } | Math::Sub { lhs, rhs, .. }) => {
                f(*lhs);
                f(*rhs);
            }
            Op::Flow(Flow::Branch { args, .. }) | Op::Extra(Extra::Call(args, _)) => {
                args.iter().copied().for_each(f)
            }
            Op::Extra(Extra::Return(v)) => f(*v),
            Op::Extra(Extra::Literal(..)) => (),
            _ => unreachable!(),
        }
    }

    fn output(&self) -> Option<ResultValue> {
        match self {
            Op::Math(Math::Add { result, .. } | Math::Sub { result, .. })
            | Op::Extra(Extra::Call(_, result) | Extra::Literal(_, result)) => Some(*result),
            Op::Flow(Flow::Branch { .. }) | Op::Extra(Extra::Return(_)) => None,
            _ => unreachable!(),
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
            let mut expected = Vec::new();
            op.inputs(|arg| expected.push(arg));
            assert!(op.arguments().copied().eq(expected));
            assert!(op.results().copied().eq(op.output()));
            if let Some(v) = op.output() {
                let a = v.expect_info(&self.stage);
                let b = v.expect_info(&other.stage);
                assert_eq!((a.kind(), a.ty(), a.uses()), (b.kind(), b.ty(), b.uses()));
            }
        });
    }

    pub fn inputs<const GENERATED: bool, const FOLLOW: bool, const BULK: bool>(&self) -> Score {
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
            if GENERATED && BULK {
                op.arguments().copied().for_each(f);
            } else if GENERATED {
                for &v in op.arguments() {
                    f(v);
                }
            } else {
                op.inputs(f);
            }
        });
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
