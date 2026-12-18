use super::super::RuleLinker;
use crate::{
    Body, Callee, InterpreterError as Error, LinkTarget, Linker, SameStageLinker, StageQuery,
    core::query,
};
use kirin_ir::{
    Block, CompileStage, Dialect, HasStageInfo, Product, Program, SSAValue, StageInfo, Statement,
    Symbol,
};
use rustc_hash::FxHashMap;

/// Borrow a dialect's native operations and prepare structural work once.
/// Each execution starts with fresh bindings and borrows its own rule state.
pub struct PreparedRules<'ir, L: Dialect> {
    info: &'ir StageInfo<L>,
    bodies: Vec<Callable<'ir, L>>,
    calls: FxHashMap<Symbol, Result<usize, Error>>,
}

pub(super) struct Callable<'ir, L> {
    pub params: usize,
    pub code: Vec<Instruction<'ir, L>>,
    pub exit: Exit,
}

pub(super) enum Exit<T = Product<usize>> {
    Block(Block),
    Graph(T),
}

pub(super) struct Instruction<'ir, L> {
    pub op: &'ir L,
    pub inputs: Product<usize>,
    pub results: usize,
}

impl<'ir, L: Dialect> PreparedRules<'ir, L> {
    /// Prepare a structurally verified stage for repeated rule execution.
    ///
    /// The entry and named targets use the same-stage linker. Named errors
    /// are reported on invocation, so unused declarations need no body.
    /// Preparation checks SSA dependencies across each entire schedule,
    /// including operations that a dynamic return may later skip.
    ///
    /// Rules can return or suspend but cannot branch. As in the ordinary
    /// rule interpreter only the entry block of a CFG is executable.
    pub fn new<S: StageQuery + HasStageInfo<L>>(
        program: &'ir Program<S>,
        stage: CompileStage,
        callee: Callee,
    ) -> Result<Self, Error> {
        let info = RuleLinker::<L>::stage(program, stage)?;
        let entry = SameStageLinker.resolve(program, stage, &callee)?;
        let count = info.staged_function_arena().len();
        let mut bodies = Vec::with_capacity(count);
        bodies.push(Callable::new(program, info, entry)?);
        let mut calls = FxHashMap::default();
        calls.reserve(count);
        // Rules choose symbols dynamically. Include functions absent from
        // this stage so a call reports the linker's precise diagnostic.
        for f in program.function_arena().iter() {
            if let Some(name) = f.name().and_then(|n| program.resolve(n))
                && let Some(symbol) = info.symbol_table().lookup(name)
            {
                let target = SameStageLinker.resolve(program, stage, &Callee::Function(f.id()));
                calls.insert(
                    symbol,
                    target.and_then(|target| {
                        if target == entry {
                            return Ok(0);
                        }
                        bodies.push(Callable::new(program, info, target)?);
                        Ok(bodies.len() - 1)
                    }),
                );
            }
        }
        Ok(Self {
            info,
            bodies,
            calls,
        })
    }

    pub(super) fn entry(&self) -> &Callable<'ir, L> {
        &self.bodies[0]
    }

    pub(super) fn lookup(&self, symbol: Symbol) -> Result<&Callable<'ir, L>, Error> {
        match self.calls.get(&symbol) {
            Some(Ok(index)) => Ok(&self.bodies[*index]),
            Some(Err(error)) => Err(error.clone()),
            None => Err(match self.info.symbol_table().resolve(symbol) {
                Some(name) => Error::MissingFunctionName(name.clone()),
                None => Error::MissingCallSymbol(symbol),
            }),
        }
    }
}

impl<'ir, L: Dialect> Callable<'ir, L> {
    fn new<S: StageQuery>(
        program: &Program<S>,
        info: &'ir StageInfo<L>,
        target: LinkTarget,
    ) -> Result<Self, Error> {
        let stage = target.stage;
        let body = target.body(program)?;
        let block = |b: Block| {
            Self::schedule(
                info,
                query::block_params(program, stage, b)?,
                b.statements(info).chain(b.terminator(info)),
                Exit::Block(b),
            )
        };
        match body {
            Body::DiGraph(g) => {
                let plan = query::digraph_walk_plan(program, stage, g)?;
                Self::schedule(
                    info,
                    plan.ports.into_iter().map(SSAValue::from),
                    plan.schedule,
                    Exit::Graph(plan.yields),
                )
            }
            Body::Block(b) => block(b),
            Body::CFG(cfg) => block(query::cfg_entry(program, stage, cfg)?.ok_or(Error::EmptyCFG)?),
            Body::UnGraph(_) => Err(Error::NoDefaultWalker(body)),
        }
    }

    // Slot numbers are relative to an activation, in append order. This
    // works for sparse handles and graph schedules unrelated to arena order.
    fn schedule(
        info: &'ir StageInfo<L>,
        params: impl IntoIterator<Item = SSAValue>,
        code: impl IntoIterator<Item = Statement>,
        exit: Exit<Vec<SSAValue>>,
    ) -> Result<Self, Error> {
        let code = code.into_iter();
        let capacity = code.size_hint().0;
        let params = params.into_iter();
        let mut slots = FxHashMap::default();
        slots.reserve(capacity + params.size_hint().0);
        for id in params {
            if slots.insert(id, slots.len()).is_some() {
                return Err(Error::Custom("duplicate SSA parameter"));
            }
        }
        let arity = slots.len();
        let mut instructions = Vec::with_capacity(capacity);
        for stmt in code {
            let op = stmt.definition(info);
            let inputs = op
                .arguments()
                .map(|id| slots.get(id).copied().ok_or(Error::MissingValue(*id)))
                .collect::<Result<_, _>>()?;
            let start = slots.len();
            for result in op.results() {
                let id = slots.len();
                if slots.insert(SSAValue::from(*result), id).is_some() {
                    return Err(Error::Custom("duplicate SSA result"));
                }
            }
            instructions.push(Instruction {
                op,
                inputs,
                results: slots.len() - start,
            });
        }
        let exit = match exit {
            Exit::Graph(ids) => Exit::Graph(
                ids.into_iter()
                    .map(|id| slots.get(&id).copied().ok_or(Error::MissingValue(id)))
                    .collect::<Result<_, _>>()?,
            ),
            Exit::Block(b) => Exit::Block(b),
        };
        Ok(Self {
            params: arity,
            code: instructions,
            exit,
        })
    }
}
