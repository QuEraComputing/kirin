use kirin::prelude::*;
use kirin_arith::ArithType;

pub type Math = kirin_arith::Arith<ArithType>;
pub type Flow = kirin_cf::ControlFlow<ArithType>;

#[derive(Debug, Clone, PartialEq, Dialect)]
#[kirin(type = ArithType)]
pub enum Extra {
    Literal(i64, ResultValue),
    Call(Vec<SSAValue>, ResultValue),
    #[kirin(terminator)]
    Return(SSAValue),
}

#[derive(Debug, Clone, PartialEq, Dialect)]
#[kirin(type = ArithType)]
#[wraps]
pub enum Op {
    Math(Math),
    Flow(Flow),
    Extra(Extra),
}

type Builder = BuilderStageInfo<Op>;

pub struct Body {
    pub stage: StageInfo<Op>,
    pub cfg: CFG,
}

fn result(stage: &mut Builder, ty: ArithType) -> ResultValue {
    let id = stage.statement_arena().next_id();
    stage
        .ssa()
        .kind(BuilderSSAKind::Result(id, 0))
        .ty(ty)
        .new()
        .into()
}

impl Body {
    // Both paths allocate exactly one result slot per payload operation.
    // A branch forwards both values to the next block's two arguments.
    pub fn build<const GENERATED: bool>(case: &str, n: usize) -> Self {
        let mut stage = Builder::default();
        let mut seed = 715u64;
        let mut choose = |values: &[SSAValue]| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            values[((u128::from(seed) * values.len() as u128) >> 64) as usize]
        };
        let width = if case == "cfg" { 16 } else { n };
        let mut blocks = Vec::new();
        for _ in 0..n / width {
            let a = stage.block_argument().index(0);
            let b = stage.block_argument().index(1);
            let mut values = vec![a, b];
            let mut body = Vec::with_capacity(width);
            for i in 0..width {
                let (lhs, rhs) = if case == "dag" {
                    (choose(&values), choose(&values))
                } else {
                    (*values.last().unwrap(), a)
                };
                let kind = if matches!(case, "mixed" | "cfg") {
                    i % 4
                } else {
                    0
                };
                let (id, value) = if kind == 0 && GENERATED {
                    let op = Math::op_add(&mut stage, lhs, rhs);
                    (op.id, op.result)
                } else {
                    let res = result(&mut stage, ArithType::placeholder());
                    let op = match kind {
                        0 => Op::Math(Math::Add {
                            lhs,
                            rhs,
                            result: res,
                        }),
                        1 => Op::Math(Math::Sub {
                            lhs,
                            rhs,
                            result: res,
                        }),
                        2 => Op::Extra(Extra::Literal(i as i64, res)),
                        _ => Op::Extra(Extra::Call(vec![lhs, rhs], res)),
                    };
                    (stage.statement().definition(op).new(), res)
                };
                body.push(id);
                values.push(value.into());
            }
            let last = *values.last().unwrap();
            let term = match blocks.last().copied() {
                None => Op::Extra(Extra::Return(last)),
                Some(next) => Op::Flow(Flow::Branch {
                    target: Successor::from_block(next),
                    args: vec![last, b],
                }),
            };
            let term = stage.statement().definition(term).new();
            let mut block = stage
                .block()
                .argument(ArithType::I64)
                .argument(ArithType::I64);
            for stmt in body {
                block = block.stmt(stmt);
            }
            blocks.push(block.terminator(term).new());
        }
        let mut cfg = stage.cfg();
        for block in blocks.into_iter().rev() {
            cfg = cfg.add_block(block);
        }
        let cfg = cfg.new();
        Self {
            stage: stage.finalize().unwrap(),
            cfg,
        }
    }
}
