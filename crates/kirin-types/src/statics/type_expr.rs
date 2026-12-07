use std::{collections::HashMap, fmt};

use kirin_ir::{Placeholder, TypeResolution};

use super::{BaseKind, IndexKind, Kind, KindValue, StaticSig, StaticTerm, StaticTermId, Statics};
use crate::{StaticVarId, TypeExprError};

/// A type written out as an expression tree, the way it appears in the IR:
/// self-contained, with no arena and no binders. It is used to annotate the
/// IR's SSA values with a type without having to point into any [`Statics`].
/// For example, `%s: int(add(a, 1))`.
///
/// [`Statics::term_from_expr`] turns it into a [`StaticTerm`], the form
/// inference works on, and [`Statics::expr_from_term`] turns a term back
/// into one.
///
/// Equality and hashing are structural, so two annotations of the same type
/// are equal wherever they come from.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum TypeExpr<S: IndexKind, C> {
    /// An index variable, by the name it is written with. Within one
    /// function, equal names are the same variable.
    Var(String),
    /// A literal value: a `bool`, or a value of an index kind.
    Lit(KindValue<S::T>),
    /// A constructor applied to its arguments, e.g. `int(n)`.
    Con(C, Vec<TypeExpr<S, C>>),
    /// A list, e.g. the argument of `Tuple : ([type]) ⇒ type`.
    Seq(Vec<TypeExpr<S, C>>),
    /// A type not known yet, e.g. a result's type before inference.
    Placeholder,
}

impl<S, C> fmt::Display for TypeExpr<S, C>
where
    S: IndexKind,
    S::T: fmt::Display,
    C: fmt::Display,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let list = |f: &mut fmt::Formatter<'_>, items: &[TypeExpr<S, C>]| {
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    f.write_str(", ")?;
                }
                item.fmt(f)?;
            }
            Ok(())
        };
        match self {
            Self::Var(name) => f.write_str(name),
            Self::Lit(value) => value.fmt(f),
            Self::Con(con, args) if args.is_empty() => con.fmt(f),
            Self::Con(con, args) => {
                write!(f, "{con}(")?;
                list(f, args)?;
                f.write_str(")")
            }
            Self::Seq(items) => {
                f.write_str("[")?;
                list(f, items)?;
                f.write_str("]")
            }
            Self::Placeholder => f.write_str("_"),
        }
    }
}

impl<S, C> Placeholder for TypeExpr<S, C>
where
    S: IndexKind,
    S::T: fmt::Display,
    C: Clone + fmt::Debug + fmt::Display + std::hash::Hash + PartialEq,
{
    fn placeholder() -> Self {
        Self::Placeholder
    }
}

/// A type is resolved when no part of it is the placeholder, so builders
/// skip their type-equality checks until inference has run.
impl<S: IndexKind, C> TypeResolution for TypeExpr<S, C> {
    fn is_resolved(&self) -> bool {
        match self {
            Self::Placeholder => false,
            Self::Var(_) | Self::Lit(_) => true,
            Self::Con(_, items) | Self::Seq(items) => items.iter().all(Self::is_resolved),
        }
    }
}

impl<S: IndexKind, C: StaticSig<S>> Statics<S, C> {
    /// Allocates the type expression `expr` as a static term, checking its
    /// kinds as it goes.
    ///
    /// Each variable name becomes one free variable of that name, recorded
    /// in `vars` and reused when the name occurs again. The kind of a new
    /// variable is the kind its position expects. Keep one `vars` per
    /// function, so that `%x: int(a)` and `%y: int(a)` share `a`.
    ///
    /// The placeholder is an error: what an unknown type means is the
    /// caller's decision.
    pub fn term_from_expr(
        &mut self,
        expr: &TypeExpr<S, C>,
        vars: &mut HashMap<String, StaticVarId>,
    ) -> Result<StaticTermId, TypeExprError<S>> {
        self.term_from_expr_at(expr, BaseKind::Type.into(), vars)
    }

    /// [`term_from_expr`](Self::term_from_expr) at a position that expects kind `expected`.
    fn term_from_expr_at(
        &mut self,
        expr: &TypeExpr<S, C>,
        expected: Kind<S>,
        vars: &mut HashMap<String, StaticVarId>,
    ) -> Result<StaticTermId, TypeExprError<S>> {
        let mismatch = |found: Kind<S>| TypeExprError::KindMismatch {
            shown: expr.shape(),
            expected,
            found,
        };
        let node = match expr {
            TypeExpr::Var(name) => {
                let var = match vars.get(name) {
                    Some(var) => *var,
                    None => {
                        let var = self.fresh_var(expected, Some(name.clone()));
                        vars.insert(name.clone(), var);
                        var
                    }
                };
                let found = self.vars[var].kind;
                if found != expected {
                    return Err(mismatch(found));
                }
                StaticTerm::Free(var)
            }
            TypeExpr::Lit(value) => {
                let found = Kind::Base(value.kind());
                if found != expected {
                    return Err(mismatch(found));
                }
                StaticTerm::Lit(value.clone())
            }
            TypeExpr::Con(con, args) => {
                let sig = con.signature();
                let found = Kind::Base(sig.result);
                if found != expected {
                    return Err(mismatch(found));
                }
                if args.len() != sig.args.len() {
                    return Err(TypeExprError::ArityMismatch {
                        shown: expr.shape(),
                        expected: sig.args.len(),
                        found: args.len(),
                    });
                }
                let args = args
                    .iter()
                    .zip(sig.args)
                    .map(|(arg, kind)| self.term_from_expr_at(arg, kind, vars))
                    .collect::<Result<_, _>>()?;
                StaticTerm::Constructor(con.clone(), args)
            }
            TypeExpr::Seq(items) => {
                let Kind::Seq(element) = expected else {
                    return Err(TypeExprError::UnexpectedList {
                        shown: expr.shape(),
                        expected,
                    });
                };
                let items = items
                    .iter()
                    .map(|item| self.term_from_expr_at(item, Kind::Base(element), vars))
                    .collect::<Result<_, _>>()?;
                StaticTerm::Seq(element, items)
            }
            TypeExpr::Placeholder => return Err(TypeExprError::Placeholder),
        };
        Ok(self.alloc(node))
    }
}

impl<S: IndexKind, C: Clone> Statics<S, C> {
    /// The type expression for the static term `term`, the inverse of
    /// [`term_from_expr`](Self::term_from_expr): a free variable becomes [`TypeExpr::Var`]
    /// of its name, or of `x` followed by its id if it has none.
    ///
    /// `None` if `term` has a bound variable, a binder or a proposition
    /// (`∀`, `∃`, `⊃`, `∧`), none of which a type expression can hold.
    pub fn expr_from_term(&self, term: StaticTermId) -> Option<TypeExpr<S, C>> {
        let all = |terms: &[StaticTermId]| -> Option<Vec<_>> {
            terms
                .iter()
                .map(|term| self.expr_from_term(*term))
                .collect()
        };
        Some(match &*self.terms[term] {
            StaticTerm::Free(var) => TypeExpr::Var(match &self.vars[*var].name {
                Some(name) => name.clone(),
                None => format!("x{}", kirin_ir::Id::from(*var).raw()),
            }),
            StaticTerm::Lit(value) => TypeExpr::Lit(value.clone()),
            StaticTerm::Constructor(con, args) => TypeExpr::Con(con.clone(), all(args)?),
            StaticTerm::Seq(_, items) => TypeExpr::Seq(all(items)?),
            StaticTerm::Bound(_)
            | StaticTerm::Guard(..)
            | StaticTerm::Assert(..)
            | StaticTerm::Forall(..)
            | StaticTerm::Exists(..) => return None,
        })
    }
}

impl<S: IndexKind, C> TypeExpr<S, C> {
    /// A short rendering for error messages, which needs no `Display` on
    /// the constructors or values.
    fn shape(&self) -> String {
        match self {
            Self::Var(name) => name.clone(),
            Self::Lit(_) => "a literal".to_string(),
            Self::Con(..) => "a constructor application".to_string(),
            Self::Seq(_) => "a list".to_string(),
            Self::Placeholder => "_".to_string(),
        }
    }
}

#[cfg(feature = "parser")]
mod parser {
    use kirin_chumsky::{
        BoxedParser, DirectlyParsable, HasParser, Token, TokenInput, chumsky::prelude::*,
    };

    use super::TypeExpr;
    use crate::{IndexKind, KindValue};

    /// Parses the form [`TypeExpr`]'s `Display` prints. A constructor or an
    /// index value is parsed by its own `HasParser`, since only the language
    /// knows how its constructors are spelled; any other identifier is a
    /// variable, `true` and `false` are literals, and `_` is the placeholder.
    impl<'t, S, C> HasParser<'t> for TypeExpr<S, C>
    where
        S: IndexKind + 't,
        S::T: HasParser<'t, Output = S::T> + 't,
        C: HasParser<'t, Output = C> + Clone + PartialEq + std::fmt::Debug + 't,
    {
        type Output = Self;

        fn parser<I>() -> BoxedParser<'t, I, Self>
        where
            I: TokenInput<'t>,
        {
            recursive(|expr| {
                let list = |open, close| {
                    expr.clone()
                        .separated_by(just(Token::Comma))
                        .allow_trailing()
                        .collect::<Vec<_>>()
                        .delimited_by(just(open), just(close))
                };
                let placeholder = just(Token::Identifier("_")).to(TypeExpr::Placeholder);
                let boolean = select! {
                    Token::Identifier("true") => true,
                    Token::Identifier("false") => false,
                }
                .map(|b| TypeExpr::Lit(KindValue::Bool(b)));
                let value = S::T::parser().map(|v| TypeExpr::Lit(KindValue::Index(v)));
                let con = C::parser()
                    .then(list(Token::LParen, Token::RParen).or_not())
                    .map(|(con, args)| TypeExpr::Con(con, args.unwrap_or_default()));
                let seq = list(Token::LBracket, Token::RBracket).map(TypeExpr::Seq);
                let var = select! { Token::Identifier(name) => TypeExpr::Var(name.to_string()) };
                choice((placeholder, boolean, value, con, seq, var))
            })
            .labelled("type")
            .boxed()
        }
    }

    impl<S: IndexKind, C: Clone> DirectlyParsable for TypeExpr<S, C> {}
}
