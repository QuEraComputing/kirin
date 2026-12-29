use kirin_derive_toolkit::ir::{Statement, fields::FieldInfo};
use kirin_lexer::Token;
use proc_macro2::{Span, TokenStream};
use quote::{ToTokens, format_ident, quote};
use syn::{Ident, Type};

use crate::{
    ChumskyLayout,
    attribute::{Attribute, uses_generics},
    codegen::{StatementSyntax, value_recursion::independent_types},
    format::{FormatElement, FormatOption},
    validation::validate_format,
};

use super::super::literal_field::LiteralField;
use super::super::statement::{Leading, Trailing, tokens_to_string_with_spacing};

pub(super) struct ValuePrinter<'a> {
    span: Span,
    pretty_path: &'a syn::Path,
    generics: &'a syn::Generics,
    value_name: &'a Ident,
    recursive: &'a std::collections::HashSet<usize>,
    fields: std::collections::HashMap<String, &'a FieldInfo<ChumskyLayout>>,
    bounds: &'a mut Vec<Type>,
}

impl ValuePrinter<'_> {
    pub(super) fn arm(
        value_name: &Ident,
        stmt: &Statement<ChumskyLayout>,
        syntax: &StatementSyntax<'_>,
        target: TokenStream,
        pretty_path: &syn::Path,
        generics: &syn::Generics,
        bounds: &mut Vec<Type>,
    ) -> syn::Result<TokenStream> {
        let span = stmt.name.span();
        let format = syntax
            .format
            .as_ref()
            .ok_or_else(|| syn::Error::new(span, "missing chumsky format attribute"))?;
        let validation = validate_format(stmt, format, &syntax.fields)?;
        if syntax.fields.iter().any(|field| {
            !validation
                .occurrences
                .iter()
                .any(|occ| occ.field.index == field.index)
        }) {
            return Err(syn::Error::new(
                span,
                "generated value printing requires every field to appear in the format",
            ));
        }

        let mut fields: Vec<_> = syntax.fields.iter().collect();
        fields.sort_by_key(|field| field.index);
        let bindings = fields.iter().map(|field| {
            let binding = format_ident!("__field{}", field.index);
            match &field.ident {
                Some(name) => quote! { #name: #binding },
                None => quote! { #binding },
            }
        });
        let pattern = if stmt.is_tuple_style() && !fields.is_empty() {
            quote! { #target(#(#bindings),*) }
        } else {
            quote! { #target { #(#bindings),* } }
        };

        let mut printer = ValuePrinter {
            span,
            pretty_path,
            generics,
            value_name,
            recursive: &syntax.recursive,
            fields: crate::visitor::build_field_map(stmt, &syntax.fields),
            bounds,
        };
        let (body, optional) = match format.elements() {
            [body @ .., FormatElement::Optional(inner)] => (body, Some(inner.as_slice())),
            body => (body, None),
        };
        let output = printer.render(body, false)?;
        let optional = optional
            .map(|inner| printer.optional(inner, !body.is_empty()))
            .transpose()?;
        Ok(quote! { #pattern => { #output #optional ::core::result::Result::Ok(()) }, })
    }

    fn optional(
        &mut self,
        elements: &[FormatElement<'_>],
        separates: bool,
    ) -> syn::Result<TokenStream> {
        let fields: Vec<_> = elements
            .iter()
            .filter_map(|element| match element {
                FormatElement::Field(name, _) => Some(*name),
                _ => None,
            })
            .collect();
        let [name] = fields.as_slice() else {
            return Err(syn::Error::new(
                self.span,
                "generated value printing needs one Option<T> field in the trailing optional section",
            ));
        };
        let index = self.fields[*name].index;
        let binding = format_ident!("__field{index}");
        let separator = separates.then(|| quote! { __formatter.write_str(" ")?; });
        let body = self.render(elements, true)?;
        Ok(quote! {
            if let ::core::option::Option::Some(#binding) = #binding {
                #separator
                #body
            }
        })
    }

    fn render(
        &mut self,
        elements: &[FormatElement<'_>],
        optional: bool,
    ) -> syn::Result<TokenStream> {
        let mut output = TokenStream::new();
        for (index, element) in elements.iter().enumerate() {
            let previous = index.checked_sub(1).map(|index| &elements[index]);
            let next = elements.get(index + 1);
            let leading = match previous {
                Some(FormatElement::Token { tokens, .. }) => {
                    tokens.last().map_or(Leading::Nothing, Leading::Token)
                }
                _ if self.is_quoted_field(previous, optional) => Leading::NonNumeric,
                Some(FormatElement::Field(..)) => Leading::FieldLike,
                _ => Leading::Nothing,
            };
            let next_is_field = matches!(next, Some(FormatElement::Field(..)));
            match element {
                FormatElement::Token { tokens, attached } => {
                    let previous_is_field = matches!(leading, Leading::FieldLike);
                    let trailing = if self.is_quoted_field(next, optional) {
                        Trailing::NonNumeric
                    } else if next_is_field {
                        Trailing::FieldLike
                    } else {
                        Trailing::Nothing
                    };
                    let opaque_next = matches!(trailing, Trailing::FieldLike);
                    let mut text =
                        tokens_to_string_with_spacing(tokens, attached, leading, trailing);
                    // An opaque field might start or end in a slash or star.
                    let separator = |token: &Token| *token == Token::Slash;
                    if previous_is_field
                        && tokens.first().is_some_and(separator)
                        && !text.starts_with(' ')
                    {
                        text.insert(0, ' ');
                    }
                    if opaque_next && tokens.last().is_some_and(separator) && !text.ends_with(' ') {
                        text.push(' ');
                    }
                    if !text.is_empty() {
                        output.extend(quote! { __formatter.write_str(#text)?; });
                    }
                }
                FormatElement::Field(name, FormatOption::Default) => {
                    let field = self.fields[*name];
                    let attribute = Attribute::of(field).expect("value field");
                    if attribute.with.is_some() {
                        return Err(syn::Error::new(
                            self.span,
                            "generated value printing does not support custom field adapters",
                        ));
                    }
                    let ty = if optional {
                        LiteralField::option_item(attribute.ty).ok_or_else(|| {
                        syn::Error::new(self.span, "generated value printing needs an Option<T> field in the trailing optional section")
                    })?
                    } else {
                        attribute.ty
                    };
                    self.record_bounds(ty, self.recursive.contains(&field.index));
                    let binding = format_ident!("__field{}", field.index);
                    if matches!(leading, Leading::FieldLike | Leading::NonNumeric) {
                        output.extend(quote! { __formatter.write_str(" ")?; });
                    }
                    let path = self.pretty_path;
                    let write = match self.literal_field(ty) {
                        Some(LiteralField::String) => quote! {
                            __formatter.write_str(&#path::value_literals::escape_string_literal(#binding))?;
                        },
                        Some(LiteralField::F64) => quote! {
                            __formatter.write_str(&#path::value_literals::format_f64(*#binding))?;
                        },
                        None => quote! { ::core::write!(__formatter, "{}", #binding)?; },
                    };
                    output.extend(write);
                }
                _ => {
                    return Err(syn::Error::new(
                        self.span,
                        "generated value printing supports literals, field interpolations, and one trailing optional section",
                    ));
                }
            }
        }
        Ok(output)
    }

    fn record_bounds(&mut self, ty: &Type, recursive: bool) {
        let mut types = Vec::new();
        if recursive {
            independent_types(self.value_name, self.generics, ty, &mut types);
            types.retain(|ty| uses_generics(ty.to_token_stream(), self.generics));
        } else {
            types.push(ty);
        }
        for ty in types {
            if !self.bounds.contains(ty) {
                self.bounds.push(ty.clone());
            }
        }
    }

    fn literal_field(&self, ty: &Type) -> Option<LiteralField> {
        if let Type::Path(ty) = ty
            && let Some(name) = ty.path.get_ident()
            && self
                .generics
                .type_params()
                .any(|param| param.ident == *name)
        {
            return None;
        }
        LiteralField::of(ty)
    }

    fn is_quoted_field(&self, field: Option<&FormatElement<'_>>, optional: bool) -> bool {
        let Some(FormatElement::Field(name, FormatOption::Default)) = field else {
            return false;
        };
        let Some(attribute) = Attribute::of(self.fields[*name]) else {
            return false;
        };
        let ty = if optional {
            LiteralField::option_item(attribute.ty)
        } else {
            Some(attribute.ty)
        };
        attribute.with.is_none()
            && matches!(
                ty.and_then(|ty| self.literal_field(ty)),
                Some(LiteralField::String)
            )
    }
}
