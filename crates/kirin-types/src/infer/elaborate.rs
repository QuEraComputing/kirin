use std::{borrow::Borrow, collections::HashMap};

use indexmap::IndexMap;
use kirin_ir::{
    Block, Body, Dialect, GetInfo, HasCallableBody, ResultValue, SSAValue, StageInfo, Statement,
    ValueField,
};

use crate::{
    BaseKind, Constraint, FunctionTyping, HasTypeSig, IndexKind, IndexRole, IndexVar, InferError,
    Kind, SigContext, StatementSig, StaticRole, StaticSig, StaticTerm, StaticTermId, StaticVarId,
    Statics, TypeExpr,
};

impl FunctionTyping {
    /// Elaborates the body of `function` into its typing, before solving.
    ///
    /// Elaboration types the body without solving anything. It walks the
    /// body once, in program order:
    /// 1. the entry block's argument annotations are the parameters' types,
    ///    and the index variables they name are the function's
    ///    [`Interface`](IndexRole::Interface), or
    ///    [`Runtime`](IndexRole::Runtime) ones when `runtime` is set: for the
    ///    entry function, whose indices no caller chooses;
    /// 2. each statement's signature is instantiated with fresh
    ///    [`Determine`](IndexRole::Determine) index variables. Its guards
    ///    become obligations, its operands' types are matched against its
    ///    argument entries, its asserts become hypotheses, and its results
    ///    get their types, from their annotations or from the signature;
    /// 3. The indices that may stay open are marked as
    ///    [`Implicit`](IndexRole::Implicit): a local unknown's index, and the
    ///    implicit quantifiers of a called function, which its caller
    ///    inherits;
    /// 4. the terminator's operands' types are the function's results.
    ///
    /// Matching two types emits an `Equal` constraint for each pair of indices they
    /// must share. What the indices are is simplification's question.
    pub fn elaborate<S, C, L>(
        cx: &mut SigContext<'_, S, C>,
        stage: &StageInfo<L>,
        function: Statement,
        runtime: bool,
    ) -> Result<Self, InferError<S>>
    where
        S: IndexKind,
        C: StaticSig<S>,
        L: Dialect + HasTypeSig<S, C> + HasCallableBody,
        L::Type: Borrow<TypeExpr<S, C>>,
    {
        let (body, terminator) = Elaborator::<S, C, L>::check_body(stage, function)?;
        let mut elaborator = Elaborator {
            cx,
            stage,
            names: HashMap::new(),
            typing: FunctionTyping {
                function,
                body,
                indices: IndexMap::new(),
                constraints: Vec::new(),
                params: Vec::new(),
                values: HashMap::new(),
                instantiations: HashMap::new(),
                returns: Vec::new(),
                runtime,
            },
        };
        let role = if runtime {
            IndexRole::Runtime
        } else {
            IndexRole::Interface
        };
        elaborator.params(body, role)?;
        for statement in body.statements(stage) {
            elaborator.statement(statement)?;
        }
        elaborator.returns(terminator)?;
        Ok(elaborator.typing)
    }
}

/// One elaboration in progress: the typing being built, and what building
/// it reads.
struct Elaborator<'a, 'cx, S: IndexKind, C, L: Dialect> {
    cx: &'a mut SigContext<'cx, S, C>,
    stage: &'a StageInfo<L>,
    /// One name map for the whole function, so that `%x: int(a)` and
    /// `%y: int(a)` share the index variable `a`.
    names: HashMap<String, StaticVarId>,
    typing: FunctionTyping,
}

impl<S, C, L> Elaborator<'_, '_, S, C, L>
where
    S: IndexKind,
    C: StaticSig<S>,
    L: Dialect + HasTypeSig<S, C> + HasCallableBody,
    L::Type: Borrow<TypeExpr<S, C>>,
{
    /// Check the function's body is supported: it must be a single block
    /// whose terminator has no successors. Returns the block and its
    /// terminator.
    fn check_body(
        stage: &StageInfo<L>,
        function: Statement,
    ) -> Result<(Block, Statement), InferError<S>> {
        let unsupported = |reason| InferError::UnsupportedBody {
            statement: function,
            reason,
        };
        let body = function
            .definition(stage)
            .callable_body()
            .ok_or(InferError::NotCallable {
                statement: function,
            })?;
        let block = match body {
            Body::Block(block) => block,
            Body::CFG(cfg) => {
                let mut blocks = cfg.blocks(stage);
                match (blocks.next(), blocks.next()) {
                    (Some(block), None) => block,
                    _ => return Err(unsupported("the body must have exactly one block")),
                }
            }
            _ => return Err(unsupported("graph bodies are not supported yet")),
        };
        let terminator = block
            .terminator(stage)
            .ok_or(InferError::MissingTerminator { block })?;
        if terminator.successors(stage).next().is_some() {
            return Err(unsupported("the body's terminator has successors"));
        }
        Ok((block, terminator))
    }

    /// The parameters are the entry block's arguments. Their type annotations
    /// are allocated as static terms with and any index variables they name
    /// are declared in [`FunctionTyping::indices`](FunctionTyping::indices).
    /// These shall be the function's argument types and quantifiers.
    fn params(&mut self, block: Block, role: IndexRole) -> Result<(), InferError<S>> {
        for &arg in block.expect_info(self.stage).arguments() {
            let value = SSAValue::from(arg);
            let ty = self
                .annotation(value, role, self.typing.function)?
                .ok_or(InferError::MissingAnnotation { value })?;
            self.typing.values.insert(value, ty);
            self.typing.params.push(ty);
        }
        Ok(())
    }

    /// The terminator returns the body's results. The types of the values
    /// returned shall be the function's result types.
    fn returns(&mut self, terminator: Statement) -> Result<(), InferError<S>> {
        for field in terminator.definition(self.stage).argument_fields() {
            let tys = self.types_of(field.values(), terminator)?;
            self.typing.returns.extend(tys);
        }
        Ok(())
    }

    /// The type annotation assigned to `value` in the IR, as a static term,
    /// or `None` for a placeholder annotation.
    /// An index variable the annotation names first is entered as `role`.
    fn annotation(
        &mut self,
        value: SSAValue,
        role: IndexRole,
        origin: Statement,
    ) -> Result<Option<StaticTermId>, InferError<S>> {
        let annotation: &TypeExpr<S, C> = value.expect_info(self.stage).ty().borrow();
        if matches!(annotation, TypeExpr::Placeholder) {
            return Ok(None);
        }
        let statics = self.cx.statics();
        let ty = statics
            .term_from_expr(annotation, &mut self.names)
            .map_err(|source| InferError::Annotation { value, source })?;
        for var in statics.free_vars(ty) {
            self.typing
                .indices
                .entry(var)
                .or_insert(IndexVar { role, origin });
        }
        Ok(Some(ty))
    }

    /// Retrieve the types of `values` stored in the `Elaborator`'s
    /// `typing.values` context.
    fn types_of(
        &self,
        values: &[SSAValue],
        statement: Statement,
    ) -> Result<Vec<StaticTermId>, InferError<S>> {
        values
            .iter()
            .map(|value| {
                self.typing
                    .values
                    .get(value)
                    .copied()
                    // The function body is a single block, so an operand not
                    // found in `values` was defined outside the function.
                    .ok_or(InferError::UnsupportedBody {
                        statement,
                        reason: "an operand is defined outside the function body",
                    })
            })
            .collect()
    }

    /// Elaborates one statement of the body: its signature,
    /// instantiated with fresh index variables, gives an obligation per
    /// guard, equations for its operands, a hypothesis per assert, and its
    /// results' types.
    fn statement(&mut self, statement: Statement) -> Result<(), InferError<S>> {
        let sig = self.statement_sig(statement)?;
        let (vars, witnesses) = self.quantifiers(statement, &sig.sig.quantifiers);

        for &guard in &sig.sig.guards {
            let prop = self.cx.statics().instantiate(guard, &witnesses);
            self.typing.constraints.push(Constraint::Prove {
                prop,
                origin: statement,
            });
        }
        self.arguments(statement, &sig.sig.args, &witnesses)?;
        // after the obligations: a statement cannot assume what it promises
        for &assert in &sig.sig.asserts {
            let prop = self.cx.statics().instantiate(assert, &witnesses);
            self.typing.constraints.push(Constraint::Assume {
                prop,
                origin: statement,
            });
        }
        self.results(statement, &sig.sig.results, &witnesses)?;
        self.implicits(statement, &sig, &vars, &witnesses)?;

        self.typing.instantiations.insert(statement, vars);
        Ok(())
    }

    /// The signature of `statement`, if it is well formed and elaboration
    /// supports it: no blocks, no existentials, and no quantifier over
    /// types.
    fn statement_sig(&mut self, statement: Statement) -> Result<StatementSig<S>, InferError<S>> {
        let sig = statement
            .definition(self.stage)
            .type_sig(self.cx)
            .map_err(|source| InferError::Signature { statement, source })?;
        let statics = self.cx.statics();
        statics
            .check_statement_sig(&sig)
            .map_err(|source| InferError::IllFormedSig { statement, source })?;

        let unsupported = if !sig.blocks.is_empty() {
            Some("statement signature has blocks")
        } else if !sig.sig.existentials.is_empty() {
            Some("statement signature has existentials")
        } else if sig
            .sig
            .quantifiers
            .iter()
            .any(|kind| matches!(kind, Kind::Base(BaseKind::Type) | Kind::Seq(BaseKind::Type)))
        {
            Some("statement signature quantifies over types")
        } else {
            None
        };
        match unsupported {
            Some(reason) => Err(InferError::UnsupportedSig {
                statement,
                shown: statics.display_sig(&sig.sig).to_string(),
                reason,
            }),
            None => Ok(sig),
        }
    }

    /// Instantiates the quantifiers of `statement` with fresh
    /// [`Determine`](IndexRole::Determine) variables. Returns the variables, and
    /// their terms as the witnesses for [`Statics::instantiate`](crate::Statics::instantiate),
    /// both in quantifier order.
    fn quantifiers(
        &mut self,
        statement: Statement,
        kinds: &[Kind<S>],
    ) -> (Vec<StaticVarId>, Vec<StaticTermId>) {
        let prefix = self.name_of(statement);
        let statics = self.cx.statics();
        kinds
            .iter()
            .enumerate()
            .map(|(i, &kind)| {
                let var = statics.fresh_var(kind, Some(format!("{prefix}.{i}")));
                self.typing.indices.insert(
                    var,
                    IndexVar {
                        role: IndexRole::Determine,
                        origin: statement,
                    },
                );
                (var, statics.alloc(StaticTerm::Free(var)))
            })
            .unzip()
    }

    /// The name of `statement` in diagnostics: its first result, as written
    /// in the IR, e.g. `%s` for `%s = add %x, %y`, or `%` followed by its id
    /// for a statement with no named result.
    fn name_of(&self, statement: Statement) -> String {
        let name = statement
            .definition(self.stage)
            .result_fields()
            .flat_map(|field| field.values().iter().copied())
            .next()
            .and_then(|result| SSAValue::from(result).expect_info(self.stage).name())
            .and_then(|symbol| self.stage.symbol_table().resolve(symbol));
        match name {
            Some(name) => format!("%{name}"),
            None => format!("%{}", kirin_ir::Id::from(statement).raw()),
        }
    }

    /// Makes [`Implicit`](IndexRole::Implicit) the variables that may stay
    /// open, becoming implicit parameters of the function: a local unknown's
    /// index, and the quantifiers a callee leaves to its callers.
    fn implicits(
        &mut self,
        statement: Statement,
        sig: &StatementSig<S>,
        vars: &[StaticVarId],
        witnesses: &[StaticTermId],
    ) -> Result<(), InferError<S>> {
        if statement.definition(self.stage).role() == StaticRole::LocalUnknown {
            // `∀n:ι. [] ⇒ [κ(n)]`: an open `n` is an implicit parameter of
            // type `κ(n)`
            let ([n], [], [carrier]) = (vars, sig.sig.args.as_slice(), sig.sig.results.as_slice())
            else {
                return Err(InferError::UnsupportedSig {
                    statement,
                    shown: self.cx.statics().display_sig(&sig.sig).to_string(),
                    reason: "a local unknown's signature must be `∀n:ι. [] ⇒ [κ(n)]`",
                });
            };
            let ty = self.cx.statics().instantiate(*carrier, witnesses);
            self.typing.indices[n].role = IndexRole::Implicit(ty);
        }
        for implicit in &sig.implicit {
            let ty = self.cx.statics().instantiate(implicit.ty, witnesses);
            self.typing.indices[&vars[implicit.quantifier]].role = IndexRole::Implicit(ty);
        }
        Ok(())
    }

    /// Matches the type of each operand field against its argument entry.
    fn arguments(
        &mut self,
        statement: Statement,
        entries: &[StaticTermId],
        witnesses: &[StaticTermId],
    ) -> Result<(), InferError<S>> {
        let definition = statement.definition(self.stage);
        let count = definition.argument_fields().count();
        Self::field_count(statement, Side::Argument, entries.len(), count)?;
        for (i, (&entry, field)) in entries.iter().zip(definition.argument_fields()).enumerate() {
            let entry = self.field_entry(statement, Side::Argument, i, &field, entry, witnesses)?;
            // a `Multiple` field's values are matched as one list
            let tys = self.types_of(field.values(), statement)?;
            let statics = self.cx.statics();
            let ty = match field {
                ValueField::Single(_) => tys[0],
                ValueField::Multiple(_) => statics.alloc(StaticTerm::Seq(BaseKind::Type, tys)),
            };
            Self::match_shape(statics, &mut self.typing.constraints, statement, ty, entry)?;
        }
        Ok(())
    }

    /// Matches `actual`, the type of the values filling a field, against
    /// `expected`, the signature's entry for that field. The two must have
    /// the same shape: the same constructors, and lists of the same length.
    /// Where a constructor takes an index, e.g. the `a` and `n` of `int(a)`
    /// against `int(n)`, the two indices must be equal, which becomes an
    /// `Equal` constraint, pushed onto `constraints`.
    fn match_shape(
        statics: &Statics<S, C>,
        constraints: &mut Vec<Constraint>,
        statement: Statement,
        actual: StaticTermId,
        expected: StaticTermId,
    ) -> Result<(), InferError<S>> {
        use StaticTerm::*;
        match (&*statics.terms[actual], &*statics.terms[expected]) {
            (Constructor(c, xs), Constructor(d, ys)) if c == d && xs.len() == ys.len() => {
                for ((&x, &y), kind) in xs.iter().zip(ys).zip(c.signature().args) {
                    match kind {
                        // types nest: match their shapes in turn
                        Kind::Base(BaseKind::Type) | Kind::Seq(BaseKind::Type) => {
                            Self::match_shape(statics, constraints, statement, x, y)?
                        }
                        // anything else is an index, which simplification equates
                        _ => constraints.push(Constraint::Equal {
                            lhs: x,
                            rhs: y,
                            origin: statement,
                        }),
                    }
                }
                Ok(())
            }
            (Seq(_, xs), Seq(_, ys)) if xs.len() == ys.len() => {
                for (&x, &y) in xs.iter().zip(ys) {
                    Self::match_shape(statics, constraints, statement, x, y)?;
                }
                Ok(())
            }
            _ => Err(InferError::Clash {
                statement,
                left: statics.display(actual, 0).to_string(),
                right: statics.display(expected, 0).to_string(),
            }),
        }
    }

    /// Gives each result its type: its annotation, matched against its
    /// entry, or the entry itself for an unannotated result.
    fn results(
        &mut self,
        statement: Statement,
        entries: &[StaticTermId],
        witnesses: &[StaticTermId],
    ) -> Result<(), InferError<S>> {
        let definition = statement.definition(self.stage);
        let count = definition.result_fields().count();
        Self::field_count(statement, Side::Result, entries.len(), count)?;
        for (i, (&entry, field)) in entries.iter().zip(definition.result_fields()).enumerate() {
            let entry = self.field_entry(statement, Side::Result, i, &field, entry, witnesses)?;
            // one entry per value: a `[type]` entry is a written-out list
            // here, as no quantifier ranges over types
            let value_entries = match field {
                ValueField::Single(_) => vec![entry],
                ValueField::Multiple(values) => match &*self.cx.statics().terms[entry] {
                    StaticTerm::Seq(_, elems) if elems.len() == values.len() => elems.clone(),
                    _ => return Err(self.field_mismatch(statement, Side::Result, i, entry)),
                },
            };
            for (&result, entry) in field.values().iter().zip(value_entries) {
                self.result(statement, result, entry)?;
            }
        }
        Ok(())
    }

    /// Types one result whose signature entry is `entry`.
    fn result(
        &mut self,
        statement: Statement,
        result: ResultValue,
        entry: StaticTermId,
    ) -> Result<(), InferError<S>> {
        let value = SSAValue::from(result);
        // an index variable an annotation names first is the body's to choose
        let ty = match self.annotation(value, IndexRole::Determine, statement)? {
            Some(ty) => {
                Self::match_shape(
                    self.cx.statics(),
                    &mut self.typing.constraints,
                    statement,
                    ty,
                    entry,
                )?;
                ty
            }
            None => entry,
        };
        self.typing.values.insert(value, ty);
        Ok(())
    }

    /// The signature's entry for field `index` on `side`, instantiated at
    /// this statement. Its kind must fit the field: `type` for a `Single`
    /// field, `[type]` for a `Multiple` one.
    fn field_entry<V>(
        &mut self,
        statement: Statement,
        side: Side,
        index: usize,
        field: &ValueField<'_, V>,
        entry: StaticTermId,
        witnesses: &[StaticTermId],
    ) -> Result<StaticTermId, InferError<S>> {
        let statics = self.cx.statics();
        let entry = statics.instantiate(entry, witnesses);
        let kind = statics
            .check_kind(entry)
            .map_err(|source| InferError::IllFormedSig { statement, source })?;
        let expected = match field {
            ValueField::Single(_) => Kind::Base(BaseKind::Type),
            ValueField::Multiple(_) => Kind::Seq(BaseKind::Type),
        };
        if kind != expected {
            return Err(self.field_mismatch(statement, side, index, entry));
        }
        Ok(entry)
    }

    fn field_mismatch(
        &mut self,
        statement: Statement,
        side: Side,
        field: usize,
        entry: StaticTermId,
    ) -> InferError<S> {
        InferError::FieldMismatch {
            statement,
            side: side.name(),
            field,
            entry: self.cx.statics().display(entry, 0).to_string(),
        }
    }

    /// A statement has one field per signature entry on each side.
    fn field_count(
        statement: Statement,
        side: Side,
        expected: usize,
        found: usize,
    ) -> Result<(), InferError<S>> {
        if expected == found {
            return Ok(());
        }
        Err(InferError::FieldCount {
            statement,
            side: side.name(),
            expected,
            found,
        })
    }
}

/// One side of a statement, for error messages.
#[derive(Clone, Copy)]
enum Side {
    Argument,
    Result,
}

impl Side {
    fn name(self) -> &'static str {
        match self {
            Self::Argument => "argument",
            Self::Result => "result",
        }
    }
}
