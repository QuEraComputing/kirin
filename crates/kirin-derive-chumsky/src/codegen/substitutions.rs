//! Propagate the value's actual field predicates through recursive argument
//! permutations. A scalar parser bound alone cannot express e.g. map ordering.
use indexmap::IndexSet;
use kirin_derive_toolkit::ir::{Data, Input};
use syn::{
    Expr, GenericArgument, GenericParam, Generics, Ident, Type,
    visit_mut::{self, VisitMut},
};

use super::{
    Syntax,
    value_recursion::{generic_arguments, names_self, plain_path, unwrap, visit_children},
};
use crate::{ChumskyLayout, attribute::Attribute};

#[derive(PartialEq)]
struct Substitution {
    renames: Vec<(Ident, Ident)>,
    value: syn::Path,
}

impl Substitution {
    // syn parses a bare N as a type and { N } as a const expression.
    // Only peel grouping around a single identifier, never evaluate expressions.
    fn const_ident(expr: &Expr) -> Option<&Ident> {
        match expr {
            Expr::Path(path) if path.qself.is_none() => path.path.get_ident(),
            Expr::Group(group) => Self::const_ident(&group.expr),
            Expr::Paren(paren) => Self::const_ident(&paren.expr),
            Expr::Block(block) => match block.block.stmts.as_slice() {
                [syn::Stmt::Expr(inner, None)] => Self::const_ident(inner),
                _ => None,
            },
            _ => None,
        }
    }

    fn collect(input: &Input<ChumskyLayout>, ty: &Type, substitutions: &mut Vec<Self>) {
        let Some(path) = plain_path(unwrap(ty)).filter(|p| names_self(&input.name, p).is_some())
        else {
            visit_children(ty, |child| Self::collect(input, child, substitutions));
            return;
        };
        // Keep const positions, even when syn parses a bare const as a type.
        let params = input
            .generics
            .params
            .iter()
            .filter(|p| !matches!(p, GenericParam::Lifetime(_)));
        let mut args =
            generic_arguments(path).filter(|a| !matches!(a, GenericArgument::Lifetime(_)));
        let mut renames = Vec::new();
        // Only substitute complete parameter lists. Applying a partial swap
        // to e.g. Value<B, A, Vec<C>> would infer unrelated predicates.
        for param in params {
            let id = match args.next() {
                Some(GenericArgument::Type(arg)) => {
                    plain_path(unwrap(arg)).and_then(syn::Path::get_ident)
                }
                Some(GenericArgument::Const(expr)) if matches!(param, GenericParam::Const(_)) => {
                    Self::const_ident(expr)
                }
                _ => None,
            };
            let Some(id) = id else { return };
            match param {
                GenericParam::Type(param) if param.ident == *id => {}
                GenericParam::Type(param)
                    if input.generics.type_params().any(|other| other.ident == *id) =>
                {
                    renames.push((param.ident.clone(), id.clone()));
                }
                GenericParam::Const(param) if param.ident == *id => {}
                _ => return,
            }
        }
        if !renames.is_empty() {
            let substitution = Self {
                renames,
                value: path.clone(),
            };
            if !substitutions.contains(&substitution) {
                substitutions.push(substitution);
            }
        }
    }
}

impl VisitMut for Substitution {
    fn visit_type_path_mut(&mut self, ty: &mut syn::TypePath) {
        if ty.path.is_ident("Self") {
            ty.path = self.value.clone();
            return;
        }
        if ty.qself.is_none()
            && ty.path.leading_colon.is_none()
            && let Some(first) = ty.path.segments.first_mut()
            && let Some((_, replacement)) = self.renames.iter().find(|(old, _)| first.ident == *old)
        {
            first.ident = replacement.clone();
        }
        visit_mut::visit_type_path_mut(self, ty);
    }
}

impl Syntax<'_> {
    pub(super) fn expand_recursive_bounds(
        &self,
        input: &Input<ChumskyLayout>,
        generics: &mut Generics,
    ) -> syn::Result<()> {
        if input.generics.type_params().count() < 2 {
            return Ok(());
        }
        let mut substitutions = Vec::new();
        let statements = match &input.data {
            Data::Struct(data) => std::slice::from_ref(&data.0),
            Data::Enum(data) => data.variants.as_slice(),
        };
        for stmt in statements {
            let Some(syntax) = self.statements.get(&stmt.name) else {
                continue;
            };
            for field in &syntax.fields {
                if syntax.recursive.contains(&field.index)
                    && let Some(attr) = Attribute::of(field)
                {
                    Substitution::collect(input, attr.ty, &mut substitutions);
                }
            }
        }
        if substitutions.is_empty() {
            return Ok(());
        }
        // A three-way rotation needs two rounds. Visit each distinct predicate
        // once, including predicates introduced by other recursive variants.
        let predicates = &mut generics.make_where_clause().predicates;
        let mut known: IndexSet<_> = predicates.iter().cloned().collect();
        let original_len = known.len();
        let mut index = 0;
        while index < known.len() {
            for substitution in &mut substitutions {
                let mut next = known[index].clone();
                substitution.visit_where_predicate_mut(&mut next);
                known.insert(next);
                // Independent permutations can generate factorially many predicates.
                if known.len() - original_len > 4096 {
                    return Err(syn::Error::new(
                        input.name.span(),
                        "too many recursive type argument permutations",
                    ));
                }
            }
            index += 1;
        }
        predicates.extend(known.into_iter().skip(original_len));
        Ok(())
    }
}
