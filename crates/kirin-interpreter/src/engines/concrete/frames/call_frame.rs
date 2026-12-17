use kirin_ir::{CompileStage, Product, SSAValue};

use crate::{
    Body, CallEffect, CallServices, Callee, Env, EnvIndex, Frame, FrameEffect, InterpreterError,
    SSABinding,
};

use super::{BodyFrameEntry, CallBodyTraversal, Completion, DefaultCallBodyTraversal};

/// The function-call boundary frame: interpreter runtime bookkeeping, not a
/// function dialect operation and not the callable itself.
///
/// A `CallFrame` owns the whole activation lifecycle that representation
/// walkers deliberately don't:
///
/// 1. resolve the callee and discover its value-independent body through the
///    common callable-root protocol (`Linker` then IR body discovery at the
///    target stage);
/// 2. allocate the callee activation;
/// 3. retain the concrete argument product for the selected body walker;
/// 4. select the entry frame for the closed [`Body`] variant — **delegated to
///    the `T` traversal** ([`CallBodyTraversal`]), which defaults to
///    [`DefaultCallBodyTraversal`]: `CFG` → `CFGFrame`, `Block` → `BlockFrame`,
///    `DiGraph` → `DiGraphFrame`, `UnGraph` → the dialect/compiler hook
///    (the default traversal rejects it). Everything else in this list is fixed:
///    a custom traversal chooses walkers, never the lifecycle;
/// 5. suspend while the callee frame runs;
/// 6. validate the callee's completion kind ([`Returned`](Completion::Returned)
///    or a graph's natural [`Finished`](Completion::Finished) are returns; a
///    structured [`Yielded`](Completion::Yielded) is an error);
/// 7. free the callee activation exactly once;
/// 8. deliver the returned values — into the caller's result slots for a
///    nested call, or as the run's completion for a root call
///    ([`ConcreteInterpreter::call`](crate::ConcreteInterpreter::call) pushes
///    a [`CallRequest::root`], so root and nested calls share this one
///    boundary implementation).
pub struct CallFrame<V, T = DefaultCallBodyTraversal> {
    call: CallRequest<V>,
    /// Which walkers enter the callee body. Selected explicitly by the
    /// composition root; the lifecycle above is unaffected.
    _traversal: std::marker::PhantomData<fn() -> T>,
}

/// Request to enter a function-call boundary, independent of stack representation.
///
/// Traversal frames and root-entry APIs construct this value without knowing
/// the private heterogeneous stack-item enum or the call-body traversal selected by the
/// concrete engine configuration. Composition converts it into the configured
/// [`CallFrame`].
pub struct CallRequest<V> {
    boundary: CallBoundary<V>,
    dest: CallDest,
}

/// Shared by ordinary calls and rule continuations. Only ordinary calls
/// need a destination, since a rule consumes its own returned product.
pub(super) struct CallBoundary<V> {
    pub(super) stage: CompileStage,
    state: CallState<V>,
}

enum CallState<V> {
    Pending {
        callee: Callee,
        args: Product<V>,
    },
    Linked {
        target: crate::LinkTarget,
        args: Product<V>,
    },
    Awaiting(EnvIndex),
}

/// Where a finished call delivers its returned values.
enum CallDest {
    /// Write into result slots of the calling activation and resume the
    /// caller.
    Caller {
        env: EnvIndex,
        results: Product<SSAValue>,
    },
    /// A root call: complete the frame stack with the values.
    Root,
}

impl<V> CallRequest<V> {
    /// A call issued by a statement ([`SparseForwardEffect::Call`](crate::SparseForwardEffect::Call)):
    /// returned values land in `call.outputs` of the caller's activation.
    pub fn pending(scope_stage: CompileStage, caller_env: EnvIndex, call: CallEffect<V>) -> Self {
        Self {
            boundary: CallBoundary::new(
                call.stage.unwrap_or(scope_stage),
                call.callee,
                call.inputs,
            ),
            dest: CallDest::Caller {
                env: caller_env,
                results: call.outputs,
            },
        }
    }

    /// A root call (no calling activation): the returned values complete the
    /// frame stack.
    pub fn root(stage: CompileStage, callee: Callee, args: Product<V>) -> Self {
        Self {
            boundary: CallBoundary::new(stage, callee, args),
            dest: CallDest::Root,
        }
    }
}

impl<V, T> From<CallRequest<V>> for CallFrame<V, T> {
    fn from(request: CallRequest<V>) -> Self {
        Self {
            call: request,
            _traversal: std::marker::PhantomData,
        }
    }
}

impl<V> CallBoundary<V> {
    pub(super) fn new(stage: CompileStage, callee: Callee, args: Product<V>) -> Self {
        Self {
            stage,
            state: CallState::Pending { callee, args },
        }
    }

    pub(super) fn linked(target: crate::LinkTarget, args: Product<V>) -> Self {
        Self {
            stage: target.stage,
            state: CallState::Linked { target, args },
        }
    }

    pub(super) fn enter<T, I, F>(self, interp: &mut I) -> Result<(Self, F), I::Error>
    where
        I: CallServices<Value = V>,
        T: CallBodyTraversal<V, I::Error, F>,
    {
        let (target, args) = match self.state {
            CallState::Pending { callee, args } => {
                (interp.resolve_callee(self.stage, &callee)?, args)
            }
            CallState::Linked { target, args } => (target, args),
            CallState::Awaiting(_) => {
                return Err(
                    InterpreterError::Custom("call frame stepped while awaiting a return").into(),
                );
            }
        };
        let body = interp.discover_body(&target)?;
        let index = interp.alloc_env();
        let child = match body {
            Body::CFG(cfg) => T::from_cfg(BodyFrameEntry {
                stage: target.stage,
                index,
                body: cfg,
                args,
            })?,
            Body::Block(block) => T::from_block(BodyFrameEntry {
                stage: target.stage,
                index,
                body: block,
                args,
            })?,
            Body::DiGraph(graph) => T::from_digraph(BodyFrameEntry {
                stage: target.stage,
                index,
                body: graph,
                args,
            })?,
            Body::UnGraph(graph) => T::from_ungraph(BodyFrameEntry {
                stage: target.stage,
                index,
                body: graph,
                args,
            })?,
        };

        Ok((
            Self {
                state: CallState::Awaiting(index),
                ..self
            },
            child,
        ))
    }

    pub(super) fn finish<I: CallServices<Value = V>>(
        self,
        completion: Completion<V>,
        interp: &mut I,
    ) -> Result<Product<V>, I::Error> {
        let CallState::Awaiting(callee_env) = self.state else {
            return Err(InterpreterError::Custom("call frame resumed before dispatch").into());
        };
        let values = match completion {
            // An explicit `Return`, or a graph body's natural completion
            // (a callable DiGraph's outputs are the call's returned values).
            Completion::Returned(values) | Completion::Finished(values) => values,
            Completion::Yielded(_) => {
                return Err(I::Error::from(InterpreterError::Custom(
                    "structured yield reached a function-call boundary (a callable body must exit with return)",
                )));
            }
        };
        interp.free_env(callee_env)?;
        Ok(values)
    }
}

/// The call boundary consumes two independent capabilities and names both:
/// [`CallServices`] to create the callee activation, resolve its body, and free
/// it again, and an SSA-anchored [`Env`] to bind the completion's results back
/// into the *caller's* activation ([`SSABinding::bind_values`], which is
/// blanket-implemented, so `Env<Anchor = SSAValue>` is the whole storage
/// requirement).
///
/// Notably absent: [`StatementDispatch`](crate::StatementDispatch) and any
/// statement-effect algebra. A call boundary resolves, allocates, enters,
/// suspends, frees, and binds — it never interprets a statement, so it must not
/// be made to require the forward engine surface.
impl<I, F, V, E, T> Frame<I, F> for CallFrame<V, T>
where
    I: CallServices<Value = V, Error = E> + Env<Anchor = SSAValue>,
    T: CallBodyTraversal<V, E, F>,
    V: Clone,
    E: From<InterpreterError>,
{
    type Completion = Completion<V>;

    fn step_into(self, interp: &mut I) -> Result<FrameEffect<Self, Completion<V>, F>, E> {
        let (boundary, child) = self.call.boundary.enter::<T, _, _>(interp)?;
        Ok(FrameEffect::Push {
            parent: Self {
                call: CallRequest {
                    boundary,
                    ..self.call
                },
                _traversal: std::marker::PhantomData,
            },
            child,
        })
    }

    fn resume_done_into(self, _interp: &mut I) -> Result<FrameEffect<Self, Completion<V>, F>, E> {
        Err(E::from(InterpreterError::Custom(
            "call frame resumed without a return",
        )))
    }

    /// The callee completed: validate the completion kind, free the callee
    /// activation exactly once, and deliver the returned values.
    fn resume_into(
        self,
        completion: Completion<V>,
        interp: &mut I,
    ) -> Result<FrameEffect<Self, Completion<V>, F>, E> {
        let values = self.call.boundary.finish(completion, interp)?;
        match self.call.dest {
            CallDest::Caller { env, results } => {
                interp.bind_values(env, results.as_slice(), values)?;
                Ok(FrameEffect::Done)
            }
            CallDest::Root => Ok(FrameEffect::Complete(Completion::Returned(values))),
        }
    }
}
