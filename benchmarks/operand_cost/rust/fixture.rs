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

pub type Builder = BuilderStageInfo<Op>;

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

// The generated add builder, or the same result allocation and insertion by hand.
fn add<const GENERATED: bool>(
    stage: &mut Builder,
    lhs: SSAValue,
    rhs: SSAValue,
) -> (Statement, ResultValue) {
    if GENERATED {
        let op = Math::op_add(stage, lhs, rhs);
        (op.id, op.result)
    } else {
        let result = result(stage, ArithType::placeholder());
        let op = Op::Math(Math::Add { lhs, rhs, result });
        (stage.statement().definition(op).new(), result)
    }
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
                let (id, value) = if kind == 0 {
                    add::<GENERATED>(&mut stage, lhs, rhs)
                } else {
                    let res = result(&mut stage, ArithType::placeholder());
                    let op = match kind {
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

    // A chain of `n` adds and nothing else, so the add path is the only work
    // besides allocating and dropping the builder's arenas.
    pub fn adds<const GENERATED: bool>(n: usize) -> Builder {
        let mut stage = Builder::default();
        let first = stage.block_argument().index(0);
        let mut last = first;
        for _ in 0..n {
            last = add::<GENERATED>(&mut stage, last, first).1.into();
        }
        stage
    }
}
