use super::plan::{Callable, Exit, PreparedRules};
use crate::{
    ConcreteRules, ConcreteStep, Frame, FrameEffect, FrameEngine, InterpreterError as Error,
    drive_frames,
};
use kirin_ir::{Dialect, Product};

// The stack stores each active call's parameters followed by statement results.
// Suspending leaves the caller prefix intact. Completion drops only the callee suffix.
struct Run<'p, 'ir, L: Dialect, R: ConcreteRules<L, K>, K> {
    plan: &'p PreparedRules<'ir, L>,
    rules: &'p mut R,
    slots: Vec<R::Value>,
    marker: std::marker::PhantomData<fn() -> K>,
}

impl<L: Dialect, R: ConcreteRules<L, K>, K> FrameEngine for Run<'_, '_, L, R, K> {
    type Error = R::Error;
}

struct Activation<'p, 'ir, L, K> {
    body: &'p Callable<'ir, L>,
    base: usize,
    pc: usize,
    pending: Option<K>,
}

type Effect<A, V> = FrameEffect<A, Product<V>>;

impl<'p, 'ir, L: Dialect, K> Activation<'p, 'ir, L, K> {
    fn enter<V>(
        body: &'p Callable<'ir, L>,
        args: Product<V>,
        slots: &mut Vec<V>,
    ) -> Result<Self, Error> {
        if args.len() != body.params {
            let expected = body.params;
            let actual = args.len();
            return Err(match body.exit {
                Exit::Block(block) => Error::BlockArityMismatch {
                    block,
                    expected,
                    actual,
                },
                Exit::Graph(_) => Error::ProductArityMismatch { expected, actual },
            });
        }
        let base = slots.len();
        slots.extend(args);
        Ok(Self {
            body,
            base,
            pc: 0,
            pending: None,
        })
    }

    #[inline(always)]
    fn run<R: ConcreteRules<L, K>>(
        mut self,
        engine: &mut Run<'p, 'ir, L, R, K>,
        mut resumed: Option<ConcreteStep<R::Value, K>>,
    ) -> Result<Effect<Self, R::Value>, R::Error> {
        while let Some(inst) = self.body.code.get(self.pc) {
            let step = if let Some(step) = resumed.take() {
                if matches!(step, ConcreteStep::Return(_))
                    && matches!(self.body.exit, Exit::Graph(_))
                {
                    return Err(Error::Custom("return bubbled into a digraph body").into());
                }
                step
            } else {
                let mut args = Product::new();
                for i in &inst.inputs {
                    args.0.push(engine.slots[self.base + *i].clone());
                }
                engine.rules.evaluate(inst.op, args)?
            };
            match step {
                ConcreteStep::Values(values) => {
                    if values.len() != inst.results {
                        return Err(Error::ProductArityMismatch {
                            expected: inst.results,
                            actual: values.len(),
                        }
                        .into());
                    }
                    engine.slots.extend(values);
                    self.pc += 1;
                }
                ConcreteStep::Return(values) => {
                    if matches!(self.body.exit, Exit::Graph(_)) {
                        return Err(Error::Custom("return inside a digraph body").into());
                    }
                    engine.slots.truncate(self.base);
                    return Ok(FrameEffect::Complete(values));
                }
                ConcreteStep::Call {
                    symbol,
                    args,
                    continuation,
                } => {
                    let body = engine.plan.lookup(symbol)?;
                    let child = Self::enter(body, args, &mut engine.slots)?;
                    self.pending = Some(continuation);
                    return Ok(FrameEffect::Push {
                        parent: self,
                        child,
                    });
                }
            }
        }
        match &self.body.exit {
            Exit::Block(b) => Err(Error::BlockFellThrough(*b).into()),
            Exit::Graph(outputs) => {
                let mut values = Product::new();
                for i in outputs {
                    values.0.push(engine.slots[self.base + *i].clone());
                }
                engine.slots.truncate(self.base);
                Ok(FrameEffect::Complete(values))
            }
        }
    }
}

impl<'p, 'ir, L: Dialect, R: ConcreteRules<L, K>, K> Frame<Run<'p, 'ir, L, R, K>>
    for Activation<'p, 'ir, L, K>
{
    type Completion = Product<R::Value>;
    #[inline(always)]
    fn step_into(self, e: &mut Run<'p, 'ir, L, R, K>) -> Result<Effect<Self, R::Value>, R::Error> {
        self.run(e, None)
    }
    fn resume_done_into(
        self,
        _: &mut Run<'p, 'ir, L, R, K>,
    ) -> Result<Effect<Self, R::Value>, R::Error> {
        Err(Error::Custom("missing rule return").into())
    }
    #[inline(always)]
    fn resume_into(
        mut self,
        values: Self::Completion,
        e: &mut Run<'p, 'ir, L, R, K>,
    ) -> Result<Effect<Self, R::Value>, R::Error> {
        let k = self
            .pending
            .take()
            .ok_or(Error::Custom("missing suspended rule"))?;
        let step = e.rules.resume(k, values)?;
        self.run(e, Some(step))
    }
}

impl<L: Dialect> PreparedRules<'_, L> {
    /// Run one independent execution with fresh SSA storage and frames.
    pub fn call<K, R: ConcreteRules<L, K>>(
        &self,
        rules: &mut R,
        args: Product<R::Value>,
    ) -> Result<Product<R::Value>, R::Error> {
        let mut run = Run {
            plan: self,
            rules,
            slots: Vec::new(),
            marker: std::marker::PhantomData,
        };
        let root = Activation::enter(self.entry(), args, &mut run.slots)?;
        let mut stack = Vec::new();
        stack.push(root);
        drive_frames(&mut run, &mut stack)
    }
}
