//! A small language for testing signature inference in `kirin-types`. Its
//! types are indexed integers and booleans, `int(n)` and `bool(p)`, plus a
//! plain `float`, so expected answers can be worked out by hand.

use std::fmt;

use kirin_function::{Function, Return};
use kirin_ir::{Dialect, Placeholder, ResultValue, SSAValue, Symbol};
use kirin_types::{
    BaseKind, BoolStaticCon, Callee, HasTypeSig, IntKind, IntKindT, IntStaticCon, Kind, KindValue,
    SigContext, SigError, StatementSig, StaticCon, StaticRole, StaticSig, StaticTerm, StaticTermId,
    Statics, TypeExpr, TypeSig,
};

/// The IR type of [`InferLanguage`]: every SSA value is annotated with its
/// full type, e.g. `%x: int(a)`.
pub type InferType = TypeExpr<IntKind, InferCon>;

/// The type constructors of [`InferLanguage`]: the indexed `int(n)` and
/// `bool(p)`, whose values are exactly their index, and the plain `float`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InferTypeCon {
    /// `int : (int) ⇒ type`
    Int,
    /// `bool : (bool) ⇒ type`
    Bool,
    /// `float : () ⇒ type`
    Float,
}

impl fmt::Display for InferTypeCon {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        InferCon::Ty(*self).fmt(f)
    }
}

impl StaticSig<IntKind> for InferTypeCon {
    fn signature(&self) -> StaticCon<IntKind> {
        let args = match self {
            InferTypeCon::Int => vec![Kind::Base(BaseKind::Index(IntKind))],
            InferTypeCon::Bool => vec![Kind::Base(BaseKind::Bool)],
            InferTypeCon::Float => vec![],
        };
        StaticCon {
            args,
            result: BaseKind::Type,
        }
    }

    fn eval(&self, _: &[KindValue<IntKindT>]) -> Option<KindValue<IntKindT>> {
        None
    }
}

/// The static constructors of [`InferLanguage`]: its type constructors, the
/// integer and boolean index constructors, and the objective `minimize`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum InferCon {
    Ty(InferTypeCon),
    Int(IntStaticCon),
    Bool(BoolStaticCon<IntKind>),
    /// `minimize : (int) ⇒ bool`, an objective for a resolver. It has no
    /// evaluation rule, so it stays in the constraints until a resolver
    /// consumes it.
    Minimize,
}

impl From<InferTypeCon> for InferCon {
    fn from(ty: InferTypeCon) -> Self {
        Self::Ty(ty)
    }
}

impl From<IntStaticCon> for InferCon {
    fn from(con: IntStaticCon) -> Self {
        Self::Int(con)
    }
}

impl From<BoolStaticCon<IntKind>> for InferCon {
    fn from(con: BoolStaticCon<IntKind>) -> Self {
        Self::Bool(con)
    }
}

impl StaticSig<IntKind> for InferCon {
    fn signature(&self) -> StaticCon<IntKind> {
        match self {
            Self::Ty(ty) => ty.signature(),
            Self::Int(con) => con.signature(),
            Self::Bool(con) => con.signature(),
            Self::Minimize => StaticCon {
                args: vec![Kind::Base(BaseKind::Index(IntKind))],
                result: BaseKind::Bool,
            },
        }
    }

    fn eval(&self, args: &[KindValue<IntKindT>]) -> Option<KindValue<IntKindT>> {
        match self {
            Self::Ty(ty) => ty.eval(args),
            Self::Int(con) => StaticSig::<IntKind>::eval(con, args),
            Self::Bool(con) => con.eval(args),
            Self::Minimize => None,
        }
    }

    fn is_solver_objective(&self) -> bool {
        matches!(self, Self::Minimize)
    }

    fn as_bool_con(&self) -> Option<&BoolStaticCon<IntKind>> {
        match self {
            Self::Bool(con) => Some(con),
            _ => None,
        }
    }
}

impl InferCon {
    /// The constructor's name in the text format, which the parser reads
    /// back. Operators are named, since the lexer has no `+` or `≥` token.
    fn name(&self) -> String {
        let name = match self {
            Self::Ty(InferTypeCon::Int) => "int",
            Self::Ty(InferTypeCon::Bool) => "bool",
            Self::Ty(InferTypeCon::Float) => "float",
            Self::Int(IntStaticCon::Add) => "add",
            Self::Int(IntStaticCon::Sub) => "sub",
            Self::Int(IntStaticCon::Mul(k)) => return format!("mul_{k}"),
            Self::Int(IntStaticCon::Geq) => "ge",
            Self::Int(IntStaticCon::IntOf) => "int_of",
            Self::Bool(BoolStaticCon::Not) => "not",
            Self::Bool(BoolStaticCon::And) => "and",
            Self::Bool(BoolStaticCon::Or) => "or",
            Self::Bool(BoolStaticCon::Implies) => "implies",
            Self::Bool(BoolStaticCon::Equal(BaseKind::Index(IntKind))) => "eq",
            Self::Bool(BoolStaticCon::Equal(BaseKind::Bool)) => "iff",
            Self::Bool(BoolStaticCon::Equal(BaseKind::Type)) => "type_eq",
            Self::Bool(BoolStaticCon::BoolOf) => "bool_of",
            Self::Minimize => "minimize",
        };
        name.to_string()
    }

    /// The constructor named `name`, the inverse of [`name`](Self::name).
    fn from_name(name: &str) -> Option<Self> {
        if let Some(k) = name.strip_prefix("mul_") {
            return k.parse().ok().map(|k| Self::Int(IntStaticCon::Mul(k)));
        }
        Some(match name {
            "int" => Self::Ty(InferTypeCon::Int),
            "bool" => Self::Ty(InferTypeCon::Bool),
            "float" => Self::Ty(InferTypeCon::Float),
            "add" => Self::Int(IntStaticCon::Add),
            "sub" => Self::Int(IntStaticCon::Sub),
            "ge" => Self::Int(IntStaticCon::Geq),
            "int_of" => Self::Int(IntStaticCon::IntOf),
            "not" => Self::Bool(BoolStaticCon::Not),
            "and" => Self::Bool(BoolStaticCon::And),
            "or" => Self::Bool(BoolStaticCon::Or),
            "implies" => Self::Bool(BoolStaticCon::Implies),
            "eq" => Self::Bool(BoolStaticCon::Equal(BaseKind::Index(IntKind))),
            "iff" => Self::Bool(BoolStaticCon::Equal(BaseKind::Bool)),
            "type_eq" => Self::Bool(BoolStaticCon::Equal(BaseKind::Type)),
            "bool_of" => Self::Bool(BoolStaticCon::BoolOf),
            "minimize" => Self::Minimize,
            _ => return None,
        })
    }
}

impl fmt::Display for InferCon {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name())
    }
}

mod parser {
    use kirin_chumsky::{BoxedParser, HasParser, Token, TokenInput, chumsky::prelude::*};

    use super::InferCon;

    impl<'t> HasParser<'t> for InferCon {
        type Output = Self;

        fn parser<I>() -> BoxedParser<'t, I, Self>
        where
            I: TokenInput<'t>,
        {
            select! { Token::Identifier(name) => name }
                .try_map(|name, span| {
                    InferCon::from_name(name).ok_or_else(|| Rich::custom(span, "not a constructor"))
                })
                .labelled("constructor")
                .boxed()
        }
    }
}

/// A language for testing inference. Each statement exists to exercise one
/// part of the framework; its signature is in [`HasTypeSig::type_sig`].
#[derive(
    Clone,
    Debug,
    PartialEq,
    Eq,
    Hash,
    Dialect,
    kirin_chumsky::HasParser,
    kirin_derive_chumsky::PrettyPrint,
)]
#[kirin(builders, type = InferType, crate = kirin_ir)]
#[chumsky(crate = kirin_chumsky)]
#[pretty(crate = kirin_prettyless)]
pub enum InferLanguage {
    /// `constant k : [] ⇒ [int(k)]`
    #[kirin(pure)]
    #[chumsky(format = "$constant {value} -> {result:type}")]
    Constant { value: i64, result: ResultValue },
    /// `add : ∀n m:int. [int(n), int(m)] ⇒ [int(n + m)]`
    #[kirin(pure)]
    #[chumsky(format = "$add {lhs}, {rhs} -> {result:type}")]
    Add {
        lhs: SSAValue,
        rhs: SSAValue,
        result: ResultValue,
    },
    /// `sub : ∀n m:int. [int(n), int(m)] ⇒ [int(n - m)]`
    #[kirin(pure)]
    #[chumsky(format = "$sub {lhs}, {rhs} -> {result:type}")]
    Sub {
        lhs: SSAValue,
        rhs: SSAValue,
        result: ResultValue,
    },
    /// `ge : ∀n m:int. [int(n), int(m)] ⇒ [bool(n ≥ m)]`
    #[kirin(pure)]
    #[chumsky(format = "$ge {lhs}, {rhs} -> {result:type}")]
    Ge {
        lhs: SSAValue,
        rhs: SSAValue,
        result: ResultValue,
    },
    /// `eq : ∀n m:int. [int(n), int(m)] ⇒ [bool(n = m)]`
    #[kirin(pure)]
    #[chumsky(format = "$eq {lhs}, {rhs} -> {result:type}")]
    Eq {
        lhs: SSAValue,
        rhs: SSAValue,
        result: ResultValue,
    },
    /// `pred : ∀n:int. n ≥ 1 ⊃ [int(n)] ⇒ [int(n - 1)]`: a primitive with
    /// a guard, which flows up or becomes a check.
    #[kirin(pure)]
    #[chumsky(format = "$pred {value} -> {result:type}")]
    Pred {
        value: SSAValue,
        result: ResultValue,
    },
    /// `same : ∀n:int. [int(n), int(n)] ⇒ []`: an equation between two
    /// values, with no runtime effect.
    #[chumsky(format = "$same {lhs}, {rhs}")]
    Same { lhs: SSAValue, rhs: SSAValue },
    /// `unknown : ∀n:int. [] ⇒ [int(n)]`: a local unknown.
    #[chumsky(format = "$unknown -> {result:type}")]
    Unknown { result: ResultValue },
    /// `require : ∀p:bool. p ⊃ [bool(p)] ⇒ []`: a constraint for simplification,
    /// with no runtime effect.
    #[chumsky(format = "$require {condition}")]
    Require { condition: SSAValue },
    /// `minimize : ∀n:int. minimize(n) ⊃ [int(n)] ⇒ []`: an objective for
    /// a resolver, with no runtime effect.
    #[chumsky(format = "$minimize {value}")]
    Minimize { value: SSAValue },
    /// `check : ∀p:bool. [bool(p)] ⇒ p ∧ []`: a runtime test, after which
    /// `p` holds.
    #[chumsky(format = "$check {condition}")]
    Check { condition: SSAValue },
    /// A plain call, typed by its callee's signature
    /// ([`SigContext::call_sig`]).
    #[chumsky(format = "$call {target}({args})[ -> {results:type}]")]
    Call {
        target: Symbol,
        args: Vec<SSAValue>,
        results: Vec<ResultValue>,
    },
    #[wraps]
    Function(Function<InferType>),
    #[wraps]
    Return(Return<InferType>),
}

impl HasTypeSig<IntKind, InferCon> for InferLanguage {
    fn type_sig(
        &self,
        cx: &mut SigContext<'_, IntKind, InferCon>,
    ) -> Result<StatementSig<IntKind>, SigError> {
        if let Self::Call { target, .. } = self {
            return cx.call_sig(Callee::Named(*target));
        }
        let t = &mut Terms(cx.statics());
        let int = Kind::Base(BaseKind::Index(IntKind));
        let boolean = Kind::Base(BaseKind::Bool);
        let sig = match self {
            Self::Constant { value, .. } => {
                let k = t.lit(*value);
                let int_k = t.int(k);
                universal(vec![], vec![], vec![], vec![int_k])
            }
            Self::Add { .. } | Self::Sub { .. } | Self::Ge { .. } | Self::Eq { .. } => {
                // `n` is the outer quantifier, `m` the inner
                let (n, m) = (t.bound(1), t.bound(0));
                let (int_n, int_m) = (t.int(n), t.int(m));
                let result = match self {
                    Self::Add { .. } => t.int_op(IntStaticCon::Add, n, m),
                    Self::Sub { .. } => t.int_op(IntStaticCon::Sub, n, m),
                    Self::Ge { .. } => t.bool_op(InferCon::Int(IntStaticCon::Geq), n, m),
                    _ => t.bool_op(BoolStaticCon::Equal(BaseKind::Index(IntKind)).into(), n, m),
                };
                universal(vec![int, int], vec![], vec![int_n, int_m], vec![result])
            }
            Self::Pred { .. } => {
                let (n, one) = (t.bound(0), t.lit(1));
                let guard = t.con(IntStaticCon::Geq.into(), vec![n, one]);
                let int_n = t.int(n);
                let result = t.int_op(IntStaticCon::Sub, n, one);
                universal(vec![int], vec![guard], vec![int_n], vec![result])
            }
            Self::Same { .. } => {
                let n = t.bound(0);
                let int_n = t.int(n);
                universal(vec![int], vec![], vec![int_n, int_n], vec![])
            }
            Self::Unknown { .. } => {
                let n = t.bound(0);
                let int_n = t.int(n);
                universal(vec![int], vec![], vec![], vec![int_n])
            }
            Self::Require { .. } => {
                let p = t.bound(0);
                let bool_p = t.boolean(p);
                universal(vec![boolean], vec![p], vec![bool_p], vec![])
            }
            Self::Minimize { .. } => {
                let n = t.bound(0);
                let objective = t.con(InferCon::Minimize, vec![n]);
                let int_n = t.int(n);
                universal(vec![int], vec![objective], vec![int_n], vec![])
            }
            Self::Check { .. } => {
                let p = t.bound(0);
                let bool_p = t.boolean(p);
                TypeSig {
                    asserts: vec![p],
                    ..universal(vec![boolean], vec![], vec![bool_p], vec![])
                }
            }
            // `ret : ∀τ̄:[type]. [τ̄] ⇒ []`. Inference reads a body's
            // terminator directly, but every statement has a signature.
            Self::Return(_) => {
                let values = t.bound(0);
                universal(
                    vec![Kind::Seq(BaseKind::Type)],
                    vec![],
                    vec![values],
                    vec![],
                )
            }
            // A definition has no operands, results or blocks.
            Self::Function(_) => universal(vec![], vec![], vec![], vec![]),
            Self::Call { .. } => unreachable!("handled above"),
        };
        Ok(StatementSig {
            sig,
            blocks: vec![],
            implicit: vec![],
        })
    }

    fn role(&self) -> StaticRole {
        match self {
            Self::Unknown { .. } => StaticRole::LocalUnknown,
            Self::Same { .. } | Self::Require { .. } | Self::Minimize { .. } => {
                StaticRole::StaticOnly
            }
            _ => StaticRole::Runtime,
        }
    }
}

/// A signature with no existentials or asserts.
fn universal(
    quantifiers: Vec<Kind<IntKind>>,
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

/// Shorthands for building [`InferLanguage`]'s signature terms.
struct Terms<'a>(&'a mut Statics<IntKind, InferCon>);

impl Terms<'_> {
    fn bound(&mut self, i: usize) -> StaticTermId {
        self.0.alloc(StaticTerm::Bound(i))
    }

    fn lit(&mut self, k: i64) -> StaticTermId {
        self.0.alloc(StaticTerm::Lit(KindValue::Index(IntKindT(k))))
    }

    fn con(&mut self, con: InferCon, args: Vec<StaticTermId>) -> StaticTermId {
        self.0.alloc(StaticTerm::Constructor(con, args))
    }

    /// `int(n)`
    fn int(&mut self, n: StaticTermId) -> StaticTermId {
        self.con(InferTypeCon::Int.into(), vec![n])
    }

    /// `bool(p)`
    fn boolean(&mut self, p: StaticTermId) -> StaticTermId {
        self.con(InferTypeCon::Bool.into(), vec![p])
    }

    /// `int(op(n, m))`
    fn int_op(&mut self, op: IntStaticCon, n: StaticTermId, m: StaticTermId) -> StaticTermId {
        let value = self.con(op.into(), vec![n, m]);
        self.int(value)
    }

    /// `bool(op(n, m))`
    fn bool_op(&mut self, op: InferCon, n: StaticTermId, m: StaticTermId) -> StaticTermId {
        let value = self.con(op, vec![n, m]);
        self.boolean(value)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use kirin_chumsky::ParseProgramText;
    use kirin_ir::{
        HasArgumentFields, HasBlocks, HasResultFields, IsPure, Program, StageInfo, Symbol,
        ValueField,
    };
    use kirin_prettyless::ProgramPrintExt;
    use kirin_types::{
        BaseKind, FunctionSig, HasTypeSig, IntKind, Kind, SigContext, StatementSig, StaticRole,
        StaticTerm, StaticTermId, Statics, TypeSig,
    };

    use super::{InferCon, InferLanguage, InferTypeCon};

    type InferProgram = Program<StageInfo<InferLanguage>>;

    /// One function using every statement of the language, and the callee of
    /// its call.
    const PROGRAM: &str = "
stage @source fn @callee(int(n), float) -> int(n);
stage @source fn @all(int(a), int(b), float) -> int(c);

specialize @source fn @callee(int(n), float) -> int(n) {
  ^entry(%x: int(n), %z: float) {
    ret %x;
  }
}

specialize @source fn @all(int(a), int(b), float) -> int(c) {
  ^entry(%x: int(a), %y: int(b), %z: float) {
    %one = constant 1 -> int(1);
    %s = add %x, %one -> int(add(a, 1));
    %d = sub %s, %y -> _;
    %g = ge %x, %y -> bool(ge(a, b));
    %e = eq %x, %y -> _;
    %p = pred %x -> _;
    same %x, %y;
    %u = unknown -> int(u);
    require %g;
    minimize %u;
    check %e;
    %r = call @callee(%x, %z) -> _;
    ret %d;
  }
}
";

    fn parse(source: &str) -> InferProgram {
        let mut program = InferProgram::new();
        program.parse(source).expect("program parses");
        program
    }

    /// `callee : ∀n:int. [int(n), float] ⇒ [int(n)]`
    fn callee_sig(statics: &mut Statics<IntKind, InferCon>) -> FunctionSig<IntKind> {
        let n = statics.alloc(StaticTerm::Bound(0));
        let int_n = statics.alloc(StaticTerm::Constructor(InferTypeCon::Int.into(), vec![n]));
        let float = statics.alloc(StaticTerm::Constructor(InferTypeCon::Float.into(), vec![]));
        FunctionSig {
            sig: TypeSig {
                quantifiers: vec![Kind::Base(BaseKind::Index(IntKind))],
                guards: vec![],
                args: vec![int_n, float],
                existentials: vec![],
                asserts: vec![],
                results: vec![int_n],
            },
            implicit: vec![],
        }
    }

    /// Every statement of `program` with its signature.
    fn signatures(
        program: &InferProgram,
        statics: &mut Statics<IntKind, InferCon>,
    ) -> Vec<(InferLanguage, StatementSig<IntKind>)> {
        let stage = program.stages().next().expect("one stage");
        let callee = program.lookup_function_by_name("callee").unwrap();
        let known = HashMap::from([(callee, callee_sig(statics))]);
        let resolve = |symbol: Symbol| program.resolve_function(stage, symbol);
        stage
            .statement_arena()
            .iter()
            .map(|statement| {
                let definition = statement.definition().clone();
                let sig = definition
                    .type_sig(&mut SigContext::new(statics, &known, &resolve))
                    .expect("every statement has a signature");
                (definition, sig)
            })
            .collect()
    }

    /// The kind of each argument (or result) entry, opened with fresh
    /// variables for the quantifiers (and the existentials, for results).
    fn entry_kinds(
        statics: &mut Statics<IntKind, InferCon>,
        sig: &TypeSig<IntKind>,
        results: bool,
    ) -> Vec<Kind<IntKind>> {
        let mut kinds = sig.quantifiers.clone();
        let entries = if results {
            kinds.extend(sig.existentials.iter().copied());
            &sig.results
        } else {
            &sig.args
        };
        let witnesses: Vec<StaticTermId> = kinds
            .iter()
            .map(|kind| {
                let var = statics.fresh_var(*kind, None);
                statics.alloc(StaticTerm::Free(var))
            })
            .collect();
        entries
            .iter()
            .map(|entry| {
                let opened = statics.instantiate(*entry, &witnesses);
                statics.check_kind(opened).expect("entries are well kinded")
            })
            .collect()
    }

    /// The entry kind each field needs: `type` for one value, `[type]` for
    /// many.
    fn field_kinds<'a, V: 'a>(
        fields: impl Iterator<Item = ValueField<'a, V>>,
    ) -> Vec<Kind<IntKind>> {
        fields
            .map(|field| match field {
                ValueField::Single(_) => Kind::Base(BaseKind::Type),
                ValueField::Multiple(_) => Kind::Seq(BaseKind::Type),
            })
            .collect()
    }

    #[test]
    fn the_program_roundtrips_through_text() {
        let printed = parse(PROGRAM).sprint();
        assert_eq!(parse(&printed).sprint(), printed);
    }

    #[test]
    fn every_signature_is_well_formed_and_fits_its_fields() {
        let program = parse(PROGRAM);
        let mut statics = Statics::default();
        let statements = signatures(&program, &mut statics);
        // two functions, their bodies' statements, and their terminators
        assert_eq!(statements.len(), 2 + 1 + 13);

        for (statement, sig) in &statements {
            assert_eq!(
                statics.check_statement_sig(sig),
                Ok(()),
                "{statement:?} has an ill-formed signature"
            );
            assert_eq!(
                entry_kinds(&mut statics, &sig.sig, false),
                field_kinds(statement.argument_fields()),
                "{statement:?}: one argument entry per operand field"
            );
            assert_eq!(
                entry_kinds(&mut statics, &sig.sig, true),
                field_kinds(statement.result_fields()),
                "{statement:?}: one result entry per result field"
            );
            assert_eq!(sig.blocks.len(), statement.blocks().count());
        }
    }

    #[test]
    fn the_signatures_are_the_documented_ones() {
        let program = parse(PROGRAM);
        let mut statics = Statics::default();
        let rendered: Vec<String> = signatures(&program, &mut statics)
            .into_iter()
            .filter(|(statement, _)| !matches!(statement, InferLanguage::Function(_)))
            .map(|(statement, sig)| {
                let name = format!("{statement:?}");
                let name = name.split([' ', '(', '{']).next().unwrap().to_string();
                format!("{name}: {}", statics.display_sig(&sig.sig))
            })
            .collect();
        assert_eq!(
            rendered,
            [
                "Return: ∀a0: [type]. [a0] ⇒ []",
                "Constant: [] ⇒ [int(Index(IntKindT(1)))]",
                "Add: ∀a0: int, a1: int. [int(a0), int(a1)] ⇒ [int(add(a0, a1))]",
                "Sub: ∀a0: int, a1: int. [int(a0), int(a1)] ⇒ [int(sub(a0, a1))]",
                "Ge: ∀a0: int, a1: int. [int(a0), int(a1)] ⇒ [bool(ge(a0, a1))]",
                "Eq: ∀a0: int, a1: int. [int(a0), int(a1)] ⇒ [bool(eq(a0, a1))]",
                "Pred: ∀a0: int. ge(a0, Index(IntKindT(1))) ⊃ [int(a0)] ⇒ \
                 [int(sub(a0, Index(IntKindT(1))))]",
                "Same: ∀a0: int. [int(a0), int(a0)] ⇒ []",
                "Unknown: ∀a0: int. [] ⇒ [int(a0)]",
                "Require: ∀a0: bool. a0 ⊃ [bool(a0)] ⇒ []",
                "Minimize: ∀a0: int. minimize(a0) ⊃ [int(a0)] ⇒ []",
                "Check: ∀a0: bool. [bool(a0)] ⇒ a0 ∧ []",
                "Call: ∀a0: int. [[int(a0), float]] ⇒ [[int(a0)]]",
                "Return: ∀a0: [type]. [a0] ⇒ []",
            ]
        );
    }

    #[test]
    fn roles_mark_local_unknowns_and_static_only_statements() {
        let program = parse(PROGRAM);
        let stage = program.stages().next().unwrap();
        for statement in stage.statement_arena().iter() {
            let definition = statement.definition();
            let expected = match definition {
                InferLanguage::Unknown { .. } => StaticRole::LocalUnknown,
                InferLanguage::Same { .. }
                | InferLanguage::Require { .. }
                | InferLanguage::Minimize { .. } => StaticRole::StaticOnly,
                _ => StaticRole::Runtime,
            };
            assert_eq!(HasTypeSig::<IntKind, InferCon>::role(definition), expected);
        }
    }

    /// The statements that compute a value and do nothing else are pure:
    /// one whose results nothing uses can be erased.
    #[test]
    fn computations_are_pure() {
        let program = parse(PROGRAM);
        let stage = program.stages().next().unwrap();
        for statement in stage.statement_arena().iter() {
            let definition = statement.definition();
            let expected = matches!(
                definition,
                InferLanguage::Constant { .. }
                    | InferLanguage::Add { .. }
                    | InferLanguage::Sub { .. }
                    | InferLanguage::Ge { .. }
                    | InferLanguage::Eq { .. }
                    | InferLanguage::Pred { .. }
            );
            assert_eq!(definition.is_pure(), expected, "{definition:?}");
        }
    }
}
