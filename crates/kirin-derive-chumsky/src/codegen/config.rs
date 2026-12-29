//! One analysis per HasParser or HasAST invocation. All generators read the
//! same field selection, region scopes, generic parameters and trait bounds.
use std::collections::{HashMap, HashSet};

use super::value_recursion::{can_be_empty, leading_self_reference, self_reference};
use super::{AstShape, ImplBounds, filter_ast_fields, format_for_statement};
use crate::{
    ChumskyLayout,
    attribute::Attribute,
    format::{BodyProjection, Format, FormatOption},
};
use kirin_derive_toolkit::ir::{
    Data, Input, Statement,
    fields::{Collection, FieldCategory, FieldInfo},
};

pub(crate) struct StatementSyntax<'a> {
    pub format: Option<Format<'a>>,
    pub fields: Vec<FieldInfo<ChumskyLayout>>,
    pub isolated: HashSet<usize>,
    /// Parsed fields of a value whose type names the value itself.
    pub recursive: HashSet<usize>,
    pub fixed_results: usize,
    pub variadic: bool,
    mentioned: HashSet<usize>,
}

impl StatementSyntax<'_> {
    pub fn ast_fields(&self) -> Vec<&FieldInfo<ChumskyLayout>> {
        filter_ast_fields(&self.fields, &self.mentioned)
    }
}

pub(crate) type Statements<'a> = HashMap<syn::Ident, StatementSyntax<'a>>;

pub(crate) struct Syntax<'a> {
    pub crate_path: syn::Path,
    pub ir_path: syn::Path,
    pub ir_type: syn::Path,
    pub shape: AstShape,
    pub statements: Statements<'a>,
    pub bounds: ImplBounds,
}

impl<'a> Syntax<'a> {
    pub fn new(input: &'a Input<ChumskyLayout>) -> syn::Result<Self> {
        let crate_path = input.extra_crate_path(|| syn::parse_quote!(::kirin::parsers));
        let ir_path = input
            .attrs
            .crate_path
            .clone()
            .unwrap_or_else(|| syn::parse_quote!(::kirin::ir));
        let ir_type = input.attrs.ir_type.clone();
        let mut statements = HashMap::new();
        let items = match &input.data {
            Data::Struct(data) => std::slice::from_ref(&data.0),
            Data::Enum(data) => data.variants.as_slice(),
        };
        for stmt in items {
            if stmt.wraps.is_some() {
                continue;
            }
            let syntax = Self::analyze_statement(input, stmt)?;
            statements.insert(stmt.name.clone(), syntax);
        }
        let shape = AstShape::of(input, &crate_path, &statements);
        let bounds = ImplBounds::from_input(input, &crate_path, &ir_path, &statements);
        Ok(Self {
            crate_path,
            ir_path,
            ir_type,
            shape,
            statements,
            bounds,
        })
    }

    fn analyze_statement(
        input: &'a Input<ChumskyLayout>,
        stmt: &'a Statement<ChumskyLayout>,
    ) -> syn::Result<StatementSyntax<'a>> {
        let format = format_for_statement(input, stmt)
            .map(|text| Format::parse(text, Some(stmt.name.span())))
            .transpose()?;
        let fields = stmt.collect_fields();
        let mut mentioned = HashSet::new();
        let mut isolated = HashSet::new();
        let mut recursive = HashSet::new();
        if input.extra_attrs.isolated {
            isolated.extend(stmt.digraphs().map(|f| f.index));
        }
        if let Some(format) = &format {
            let names = crate::visitor::build_field_map(stmt, &fields);
            if input.extra_attrs.value {
                format.check_value_literals(stmt.name.span())?;
            }
            for (name, option, _) in format.fields() {
                if let Some(field) = names.get(name) {
                    if mentioned.insert(field.index)
                        && input.extra_attrs.value
                        && let Some(attribute) = Attribute::of(field)
                        && self_reference(&input.name, attribute.ty).is_some()
                    {
                        recursive.insert(field.index);
                    }
                    if matches!(option, FormatOption::Body(BodyProjection::Statements)) {
                        isolated.insert(field.index);
                    }
                } else if input.extra_attrs.value {
                    return Err(syn::Error::new(
                        stmt.name.span(),
                        format!("`{name}` is not a field of `{}`", stmt.name),
                    ));
                }
            }
            if input.extra_attrs.value {
                let attribute = |name: &str| names.get(name).and_then(|field| Attribute::of(field));
                let can_be_empty = |name: &str| {
                    attribute(name)
                        .is_some_and(|attribute| can_be_empty(attribute.ty, attribute.with))
                };
                for attribute in format
                    .leading_fields(can_be_empty)
                    .into_iter()
                    .filter_map(attribute)
                    // An explicit adapter may parse its own tokens first.
                    .filter(|attribute| attribute.with.is_none())
                {
                    if let Some(span) = leading_self_reference(&input.name, attribute.ty) {
                        return Err(syn::Error::new(
                            span,
                            "a value cannot start with a value of its own type. Put a token \
                             before this field",
                        ));
                    }
                }
            }
        }
        let mut fixed_results = 0;
        let mut variadic = false;
        for field in fields
            .iter()
            .filter(|f| f.category() == FieldCategory::Result)
        {
            if field.collection == Collection::Vec {
                variadic = true;
            } else {
                fixed_results += 1;
            }
        }
        Ok(StatementSyntax {
            format,
            fields,
            mentioned,
            isolated,
            recursive,
            fixed_results,
            variadic,
        })
    }
}
