//! Code generation for type enum derives.
//!
//! An enum without `#[kirin(type = ...)]` whose variants have only plain value
//! fields (no `#[wraps]` or IR fields) is treated as a type enum and gets
//! `Display`, `HasParser`, `DirectlyParsable`, and `PrettyPrintViaDisplay`.
//! Variant formats use literal tokens and `{field}` interpolations, with
//! braces reserved for statement bodies. Recursive types are unsupported.
//! A variant with exactly one unnamed field may
//! omit its format, which defaults to `{0}`. `Display` prints each variant's
//! format with its fields' own `Display`, so a value round-trips through the
//! parser only if its fields print text their parsers accept.

use std::cmp::Reverse;

use proc_macro2::TokenStream;
use quote::quote;
use syn::visit::{self, Visit};

use kirin_derive_toolkit::ir::fields::FieldCategory;
use kirin_derive_toolkit::ir::{Data, Input, Layout, Statement};
use kirin_lexer::Token;

use crate::ChumskyLayout;
use crate::ChumskyStatementAttrs;
use crate::PrettyPrintLayout;
use crate::codegen::format_for_statement;
use crate::codegen::helpers::HasGlobalFormat;
use crate::codegen::parser::{ParserChain, ParserPart, token_parser};
use crate::codegen::pretty_print::statement::tokens_to_string_with_spacing;
use crate::format::{Format, FormatElement, FormatOption};
use crate::input::declares_ir_type;

// ---------------------------------------------------------------------------
// Variant layout
// ---------------------------------------------------------------------------

/// One element of a type enum variant's format.
#[derive(Debug, Clone)]
enum Piece<'src> {
    /// Literal tokens in the format, including bracket escapes.
    Literal(Vec<Token<'src>>),
    /// An interpolated field, by its position in [`VariantFormat::fields`].
    Field(usize),
}

/// A field of a type enum variant.
#[derive(Debug, Clone)]
struct VariantField {
    /// The field name, or `None` for a tuple field.
    ident: Option<syn::Ident>,
    /// The field's Rust type.
    ty: syn::Type,
    /// The identifier the field is bound to in generated code.
    binding: syn::Ident,
}

/// The format of one type enum variant, split into literals and fields.
#[derive(Debug, Clone)]
struct VariantFormat<'src> {
    name: syn::Ident,
    pieces: Vec<Piece<'src>>,
    /// The variant's fields in declaration order.
    fields: Vec<VariantField>,
}

impl<'src> VariantFormat<'src> {
    /// Validates and splits a type enum variant's format into pieces.
    fn of<L: Layout>(
        enum_name: &syn::Ident,
        stmt: &Statement<L>,
        format: Option<&'src str>,
    ) -> syn::Result<Self> {
        let span = stmt.name.span();
        let name = &stmt.name;
        let mut collected = stmt.collect_fields();
        let format = match format {
            Some(format) => format,
            None if matches!(collected.as_slice(), [field] if field.ident.is_none()) => "{0}",
            None => {
                return Err(syn::Error::new(
                    span,
                    "a type enum variant needs a format attribute (`#[chumsky(format = \"...\")]`)",
                ));
            }
        };
        collected.sort_by_key(|field| field.index);
        let mut fields = Vec::with_capacity(collected.len());
        for field in &collected {
            let ty = field
                .value_type()
                .expect("type enums have plain value fields");
            let mut recursion = RecursiveField {
                enum_name,
                reference: None,
            };
            recursion.visit_type(ty);
            if let Some(span) = recursion.reference {
                return Err(syn::Error::new(
                    span,
                    "recursive type enums are not supported",
                ));
            }
            fields.push(VariantField {
                ident: field.ident.clone(),
                ty: ty.clone(),
                binding: quote::format_ident!("__field{}", field.index),
            });
        }

        let parsed = Format::parse(format, Some(span))?;
        let mut used = vec![false; fields.len()];
        let mut pieces = Vec::new();
        for element in parsed.elements() {
            match element {
                FormatElement::Token { tokens, .. } => {
                    for token in tokens {
                        let message = match token {
                            Token::LBrace
                            | Token::RBrace
                            | Token::EscapedLBrace
                            | Token::EscapedRBrace => {
                                "contains literal braces reserved for statement bodies. Use `[[` and `]]` for brackets"
                            }
                            Token::Error => "contains text the lexer can't read",
                            _ => continue,
                        };
                        return Err(syn::Error::new(
                            span,
                            format!("the format of `{name}` {message}"),
                        ));
                    }
                    pieces.push(Piece::Literal(tokens.clone()));
                }
                FormatElement::Field(field_ref, FormatOption::Default) => {
                    let position = collected
                        .iter()
                        .position(|field| {
                            field.index.to_string() == *field_ref
                                || field.ident.as_ref().is_some_and(|ident| ident == field_ref)
                        })
                        .ok_or_else(|| {
                            syn::Error::new(
                                span,
                                format!("`{field_ref}` is not a field of `{name}`"),
                            )
                        })?;
                    if used[position] {
                        return Err(syn::Error::new(
                            span,
                            format!(
                                "field `{field_ref}` is used more than once in the format of `{name}`"
                            ),
                        ));
                    }
                    used[position] = true;
                    pieces.push(Piece::Field(position));
                }
                _ => {
                    return Err(syn::Error::new(
                        span,
                        format!(
                            "the format of `{name}` may only contain literal tokens and `{{field}}` interpolations"
                        ),
                    ));
                }
            }
        }

        if let Some((field, _)) = collected.iter().zip(used).find(|(_, used)| !used) {
            let field_name = field
                .ident
                .as_ref()
                .map_or_else(|| field.index.to_string(), ToString::to_string);
            return Err(syn::Error::new(
                span,
                format!("field `{field_name}` is not used in the format of `{name}`"),
            ));
        }
        if pieces.is_empty() {
            return Err(syn::Error::new(
                span,
                format!("the format of `{name}` is empty"),
            ));
        }

        Ok(Self {
            name: name.clone(),
            pieces,
            fields,
        })
    }

    /// Returns whether the variant has no fields.
    fn is_unit(&self) -> bool {
        self.fields.is_empty()
    }

    /// Returns whether the variant has named fields.
    fn is_named(&self) -> bool {
        self.fields.iter().any(|field| field.ident.is_some())
    }

    /// Returns the identifier a unit variant's format consists of, if it is a
    /// single identifier token.
    fn single_identifier(&self) -> Option<&'src str> {
        match self.pieces.as_slice() {
            [Piece::Literal(tokens)] if self.is_unit() => match tokens.as_slice() {
                [Token::Identifier(name)] => Some(name),
                _ => None,
            },
            _ => None,
        }
    }

    /// Returns a pattern or constructor expression for the variant, with each
    /// field bound to its [`VariantField::binding`].
    fn constructor(&self, enum_name: &syn::Ident) -> proc_macro2::TokenStream {
        let name = &self.name;
        let bindings = self.fields.iter().map(|field| &field.binding);
        if self.is_unit() {
            quote::quote! { #enum_name::#name }
        } else if self.is_named() {
            let idents = self.fields.iter().map(|field| &field.ident);
            quote::quote! { #enum_name::#name { #(#idents: #bindings),* } }
        } else {
            quote::quote! { #enum_name::#name(#(#bindings),*) }
        }
    }
}

/// Finds direct references to the enum in a field type, including in generic arguments.
struct RecursiveField<'a> {
    enum_name: &'a syn::Ident,
    reference: Option<proc_macro2::Span>,
}

impl<'ast> Visit<'ast> for RecursiveField<'_> {
    fn visit_type_path(&mut self, ty: &'ast syn::TypePath) {
        let path = &ty.path;
        if ty.qself.is_none() && path.leading_colon.is_none() {
            let last = &path.segments.last().expect("type paths are nonempty").ident;
            let refers_to_enum = match path.segments.len() {
                1 => last == "Self" || last == self.enum_name,
                2 => path.segments[0].ident == "self" && last == self.enum_name,
                _ => false,
            };
            if refers_to_enum {
                self.reference = Some(last.span());
                return;
            }
        }
        visit::visit_type_path(self, ty);
    }
}

/// Validates the formats of a type enum's variants, in declaration order.
fn split_variants<L>(ir_input: &Input<L>) -> syn::Result<Vec<VariantFormat<'_>>>
where
    L: Layout<ExtraStatementAttrs = ChumskyStatementAttrs>,
    L::ExtraGlobalAttrs: HasGlobalFormat,
{
    let Data::Enum(data) = &ir_input.data else {
        unreachable!("is_type_enum verified this is an enum");
    };
    data.variants
        .iter()
        .map(|variant| {
            VariantFormat::of(
                &ir_input.name,
                variant,
                format_for_statement(ir_input, variant),
            )
        })
        .collect()
}

/// Detects type enums from their structure, before validating any format.
///
/// A type enum is nonempty, lacks `#[kirin(type = ...)]`, and has only plain
/// value fields without defaults. No variant delegates through `#[wraps]`.
pub fn is_type_enum<L: Layout>(ir_input: &Input<L>) -> bool {
    let Data::Enum(data) = &ir_input.data else {
        return false;
    };
    !declares_ir_type(ir_input)
        && !data.variants.is_empty()
        && data.variants.iter().all(|variant| {
            variant.wraps.is_none()
                && variant
                    .collect_fields()
                    .iter()
                    .all(|field| field.category() == FieldCategory::Value && !field.has_default())
        })
}

// ---------------------------------------------------------------------------
// Display
// ---------------------------------------------------------------------------

/// A piece of a variant's printed text.
enum Output {
    /// Text known when the macro expands.
    Text(String),
    /// A field printed with its `Display` impl.
    Field(syn::Ident),
}

impl VariantFormat<'_> {
    /// Lays out the printed text, following the statement printer's spacing.
    fn output(&self) -> Vec<Output> {
        let mut output: Vec<Output> = Vec::new();
        let mut push = |piece: Output| match (output.last_mut(), piece) {
            (Some(Output::Text(previous)), Output::Text(text)) => previous.push_str(&text),
            (_, piece) => output.push(piece),
        };

        for (i, piece) in self.pieces.iter().enumerate() {
            let prev_is_field = i > 0 && matches!(self.pieces[i - 1], Piece::Field(_));
            let next_is_field = matches!(self.pieces.get(i + 1), Some(Piece::Field(_)));
            match piece {
                Piece::Literal(tokens) => {
                    let mut text =
                        tokens_to_string_with_spacing(tokens, prev_is_field, next_is_field);
                    // A field can print a slash or star, forming a comment with a literal slash.
                    if prev_is_field && tokens.first() == Some(&Token::Slash) {
                        text.insert(0, ' ');
                    }
                    if next_is_field && tokens.last() == Some(&Token::Slash) {
                        text.push(' ');
                    }
                    push(Output::Text(text));
                }
                Piece::Field(position) => {
                    if prev_is_field {
                        push(Output::Text(" ".to_string()));
                    }
                    push(Output::Field(self.fields[*position].binding.clone()));
                }
            }
        }
        output
    }

    /// Generates the `Display` match arm for this variant.
    fn display_arm(&self, enum_name: &syn::Ident) -> TokenStream {
        let pattern = self.constructor(enum_name);
        let output = self.output();
        if let [Output::Text(text)] = output.as_slice() {
            return quote! { #pattern => f.write_str(#text), };
        }

        let (last, rest) = output
            .split_last()
            .expect("a type enum format is not empty");
        let write = |piece: &Output| match piece {
            Output::Text(text) => quote! { f.write_str(#text) },
            Output::Field(binding) => quote! { ::core::write!(f, "{}", #binding) },
        };
        let rest = rest.iter().map(write);
        let last = write(last);
        quote! {
            #pattern => {
                #(#rest?;)*
                #last
            }
        }
    }
}

/// Generates the body of `Display::fmt` for a type enum.
fn display_body(
    enum_name: &syn::Ident,
    variants: &[VariantFormat<'_>],
    has_hidden_variants: bool,
) -> TokenStream {
    let arms = variants
        .iter()
        .map(|variant| variant.display_arm(enum_name));
    let hidden_arm = has_hidden_variants.then(|| quote! { _ => unreachable!(), });
    quote! {
        match self {
            #(#arms)*
            #hidden_arm
        }
    }
}

// ---------------------------------------------------------------------------
// Parser
// ---------------------------------------------------------------------------

impl VariantFormat<'_> {
    /// The number of input tokens the variant matches, counting each field as
    /// one.
    fn length(&self) -> usize {
        self.pieces
            .iter()
            .map(|piece| match piece {
                Piece::Literal(tokens) => tokens.len(),
                Piece::Field(_) => 1,
            })
            .sum()
    }

    /// Returns whether the variant's format starts with a field.
    fn starts_with_field(&self) -> bool {
        matches!(self.pieces.first(), Some(Piece::Field(_)))
    }

    /// Generates a parser for this variant: each literal token is matched
    /// with `just`, each field with its type's `HasParser` impl.
    fn parser(&self, enum_name: &syn::Ident, crate_path: &syn::Path) -> TokenStream {
        let parts: Vec<_> = self
            .pieces
            .iter()
            .map(|piece| match piece {
                Piece::Literal(tokens) => {
                    let parser = token_parser(tokens, crate_path);
                    ParserPart::Token(quote! {{ use #crate_path::Token; #parser }})
                }
                Piece::Field(position) => {
                    let field = &self.fields[*position];
                    let ty = &field.ty;
                    ParserPart::Field(
                        quote! { <#ty as #crate_path::HasParser<'t>>::parser::<__I>() },
                        field.binding.clone(),
                    )
                }
            })
            .collect();
        let ParserChain {
            parser: chain,
            pattern,
            ..
        } = ParserChain::from_flat_parts(&parts, crate_path);

        let constructor = self.constructor(enum_name);
        if self.is_unit() {
            quote! { #chain.to(#constructor).boxed() }
        } else {
            quote! { #chain.map(|#pattern| #constructor).boxed() }
        }
    }
}

/// Generates the body of `HasParser::parser` for a type enum.
///
/// An enum whose variants are all single identifiers is parsed with one
/// `select!`. Otherwise every variant gets its own parser and the variants
/// are tried longest format first, so a variant whose format is a prefix of
/// another's (e.g. `Boxed` and `Boxed[[{0}]]`) can't shadow it. A field counts
/// as one token, and formats of equal length keep declaration order, so a
/// variant whose field may match more than one token (`{0}` over a field
/// printed as `tag[small]`) must be declared before a variant matching a
/// prefix of it (`tag`).
///
/// The enum's label replaces what the variants expect at its first token. If
/// a variant starts with a field, that field's own expectations are kept
/// instead, e.g. `expected arith value, or bool` rather than the enum's name.
fn parser_body(
    enum_name: &syn::Ident,
    variants: &[VariantFormat<'_>],
    crate_path: &syn::Path,
    label: &str,
) -> TokenStream {
    let identifiers: Option<Vec<&str>> = variants
        .iter()
        .map(VariantFormat::single_identifier)
        .collect();

    if let Some(identifiers) = identifiers {
        let select_arms = variants.iter().zip(identifiers).map(|(variant, ident)| {
            let variant_name = &variant.name;
            quote! {
                #crate_path::Token::Identifier(#ident) => #enum_name::#variant_name
            }
        });
        return quote! {
            use #crate_path::chumsky::prelude::Parser as _;
            #crate_path::chumsky::prelude::select! {
                #(#select_arms),*
            }
            .labelled(#label)
            .boxed()
        };
    }

    let mut ordered: Vec<&VariantFormat<'_>> = variants.iter().collect();
    ordered.sort_by_key(|variant| Reverse(variant.length()));
    let parsers = ordered
        .iter()
        .map(|variant| variant.parser(enum_name, crate_path));
    let label = (!variants.iter().any(VariantFormat::starts_with_field))
        .then(|| quote! { .labelled(#label) });
    quote! {
        use #crate_path::chumsky::prelude::Parser as _;
        #crate_path::chumsky::prelude::choice([#(#parsers),*])
            #label
            .boxed()
    }
}

// ---------------------------------------------------------------------------
// Code generation
// ---------------------------------------------------------------------------

/// Generates `Display`, `HasParser`, and `DirectlyParsable` impls for a type enum.
pub struct GenerateTypeEnum;

impl GenerateTypeEnum {
    /// Generates all impls for the `HasParser` derive on a type enum.
    pub fn generate(ir_input: &Input<ChumskyLayout>) -> TokenStream {
        let variants = match split_variants(ir_input) {
            Ok(variants) => variants,
            Err(error) => return error.into_compile_error(),
        };

        let display_impl = Self::generate_display(ir_input, &variants);
        let has_parser_impl = Self::generate_has_parser(ir_input, &variants);
        let directly_parsable_impl = Self::generate_directly_parsable(ir_input);

        quote! {
            #display_impl
            #has_parser_impl
            #directly_parsable_impl
        }
    }

    /// Generates the `PrettyPrintViaDisplay` marker impl for the `PrettyPrint` derive.
    pub fn generate_pretty_print_via_display(ir_input: &Input<PrettyPrintLayout>) -> TokenStream {
        let name = &ir_input.name;
        let variants = match split_variants(ir_input) {
            Ok(variants) => variants,
            Err(error) => return error.into_compile_error(),
        };
        let (impl_generics, ty_generics, _) = ir_input.generics.split_for_impl();
        let where_clause = field_bounds(ir_input, &variants, |_| quote! { ::core::fmt::Display });

        let prettyless_path: syn::Path = ir_input
            .extra_attrs
            .crate_path
            .as_ref()
            .cloned()
            .unwrap_or_else(|| syn::parse_quote!(::kirin::pretty));

        quote! {
            #[automatically_derived]
            impl #impl_generics #prettyless_path::PrettyPrintViaDisplay
                for #name #ty_generics
            #where_clause
            {}
        }
    }

    fn generate_display(
        ir_input: &Input<ChumskyLayout>,
        variants: &[VariantFormat<'_>],
    ) -> TokenStream {
        let name = &ir_input.name;
        let (impl_generics, ty_generics, _) = ir_input.generics.split_for_impl();
        let where_clause = field_bounds(ir_input, variants, |_| quote! { ::core::fmt::Display });
        let has_hidden_variants =
            matches!(&ir_input.data, Data::Enum(data) if data.has_hidden_variants);
        let body = display_body(name, variants, has_hidden_variants);

        quote! {
            #[automatically_derived]
            impl #impl_generics ::core::fmt::Display for #name #ty_generics
            #where_clause
            {
                fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
                    #body
                }
            }
        }
    }

    fn generate_has_parser(
        ir_input: &Input<ChumskyLayout>,
        variants: &[VariantFormat<'_>],
    ) -> TokenStream {
        let name = &ir_input.name;
        let (_, ty_generics, _) = ir_input.generics.split_for_impl();
        let crate_path = ir_input.extra_crate_path(|| syn::parse_quote!(::kirin::parsers));
        let mut where_clause = field_bounds(
            ir_input,
            variants,
            |ty| quote! { #crate_path::HasParser<'t, Output = #ty> + 't },
        );
        where_clause
            .get_or_insert_with(|| syn::parse_quote!(where))
            .predicates
            .push(syn::parse_quote! { Self: ::core::clone::Clone + ::core::cmp::PartialEq + ::core::fmt::Debug });

        // Build a label from the enum name in kebab-case
        let label = to_kebab_case(&name.to_string());
        let body = parser_body(name, variants, &crate_path, &label);

        // Add 't lifetime to impl generics
        let mut generics_with_lifetime = ir_input.generics.clone();
        let t_lt = syn::Lifetime::new("'t", proc_macro2::Span::call_site());
        if !generics_with_lifetime
            .params
            .iter()
            .any(|p| matches!(p, syn::GenericParam::Lifetime(l) if l.lifetime.ident == "t"))
        {
            generics_with_lifetime.params.insert(
                0,
                syn::GenericParam::Lifetime(syn::LifetimeParam::new(t_lt)),
            );
        }
        let (impl_generics, _, _) = generics_with_lifetime.split_for_impl();

        quote! {
            #[automatically_derived]
            impl #impl_generics #crate_path::HasParser<'t> for #name #ty_generics
            #where_clause
            {
                type Output = #name #ty_generics;

                fn parser<__I>() -> #crate_path::BoxedParser<'t, __I, Self::Output>
                where
                    __I: #crate_path::TokenInput<'t>,
                {
                    #body
                }
            }
        }
    }

    fn generate_directly_parsable(ir_input: &Input<ChumskyLayout>) -> TokenStream {
        let name = &ir_input.name;
        let (impl_generics, ty_generics, _) = ir_input.generics.split_for_impl();
        let mut where_clause = ir_input.generics.where_clause.clone();
        where_clause
            .get_or_insert_with(|| syn::parse_quote!(where))
            .predicates
            .push(syn::parse_quote! { Self: ::core::clone::Clone });

        let crate_path = ir_input.extra_crate_path(|| syn::parse_quote!(::kirin::parsers));

        quote! {
            #[automatically_derived]
            impl #impl_generics #crate_path::DirectlyParsable for #name #ty_generics
            #where_clause
            {}
        }
    }
}

/// Returns the input's where clause extended with `ty: bound(ty)` for every
/// distinct field type.
fn field_bounds<L: Layout>(
    ir_input: &Input<L>,
    variants: &[VariantFormat<'_>],
    bound: impl Fn(&syn::Type) -> TokenStream,
) -> Option<syn::WhereClause> {
    let mut where_clause = ir_input.generics.where_clause.clone();
    let mut seen: Vec<&syn::Type> = Vec::new();
    for field in variants.iter().flat_map(|variant| &variant.fields) {
        if seen.contains(&&field.ty) {
            continue;
        }
        seen.push(&field.ty);
        let ty = &field.ty;
        let bound = bound(ty);
        where_clause
            .get_or_insert_with(|| syn::parse_quote!(where))
            .predicates
            .push(syn::parse_quote! { #ty: #bound });
    }
    where_clause
}

/// Converts a PascalCase name to kebab-case.
fn to_kebab_case(s: &str) -> String {
    let mut result = String::new();
    for (i, ch) in s.chars().enumerate() {
        if ch.is_uppercase() {
            if i > 0 {
                result.push('-');
            }
            result.push(ch.to_lowercase().next().unwrap());
        } else {
            result.push(ch);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::to_kebab_case;
    use super::{GenerateTypeEnum, is_type_enum};
    use crate::input::{parse_derive_input, parse_pretty_derive_input};
    use kirin_test_utils::rustfmt;

    fn generate_type_enum_code(input: syn::DeriveInput) -> String {
        let ir_input = parse_derive_input(&input).expect("Failed to parse derive input");
        assert!(is_type_enum(&ir_input), "Expected type enum detection");
        let tokens = GenerateTypeEnum::generate(&ir_input);
        rustfmt(tokens.to_string())
    }

    fn generate_type_enum_pretty_print_code(input: syn::DeriveInput) -> String {
        let ir_input = parse_pretty_derive_input(&input).expect("Failed to parse derive input");
        assert!(is_type_enum(&ir_input), "Expected type enum detection");
        let tokens = GenerateTypeEnum::generate_pretty_print_via_display(&ir_input);
        rustfmt(tokens.to_string())
    }

    #[test]
    fn test_type_enum_display_and_parser() {
        let input: syn::DeriveInput = syn::parse_quote! {
            #[derive(Clone)]
            enum ArithType {
                #[chumsky(format = "i8")]
                I8,
                #[chumsky(format = "i16")]
                I16,
                #[chumsky(format = "i32")]
                I32,
                #[chumsky(format = "i64")]
                I64,
                #[chumsky(format = "f32")]
                F32,
                #[chumsky(format = "f64")]
                F64,
            }
        };
        insta::assert_snapshot!(generate_type_enum_code(input));
    }

    #[test]
    fn test_type_enum_pretty_print_via_display() {
        let input: syn::DeriveInput = syn::parse_quote! {
            #[derive(Clone)]
            enum ArithType {
                #[chumsky(format = "i8")]
                I8,
                #[chumsky(format = "i32")]
                I32,
                #[chumsky(format = "f64")]
                F64,
            }
        };
        insta::assert_snapshot!(generate_type_enum_pretty_print_code(input));
    }

    #[test]
    fn test_not_type_enum_with_fields() {
        let input: syn::DeriveInput = syn::parse_quote! {
            #[kirin(type = SimpleType)]
            #[chumsky(format = "$ret {value}")]
            struct Return {
                value: Value,
            }
        };
        let ir_input = parse_derive_input(&input).expect("Failed to parse derive input");
        assert!(!is_type_enum(&ir_input), "Struct should not be a type enum");
    }

    #[test]
    fn test_not_type_enum_with_wraps() {
        let input: syn::DeriveInput = syn::parse_quote! {
            #[kirin(type = SimpleType)]
            enum MyLanguage {
                #[wraps]
                #[chumsky(format = "arith")]
                Arith(ArithOps),
            }
        };
        let ir_input = parse_derive_input(&input).expect("Failed to parse derive input");
        assert!(
            !is_type_enum(&ir_input),
            "Enum with #[wraps] should not be a type enum"
        );
    }

    #[test]
    fn test_kebab_case() {
        assert_eq!(to_kebab_case("ArithType"), "arith-type");
        assert_eq!(to_kebab_case("SimpleType"), "simple-type");
        assert_eq!(to_kebab_case("ABC"), "a-b-c");
    }

    fn is_type_enum_input(input: syn::DeriveInput) -> bool {
        let ir_input = parse_derive_input(&input).expect("Failed to parse derive input");
        is_type_enum(&ir_input)
    }

    #[test]
    fn test_type_enum_with_fields_and_multi_token_formats() {
        let input: syn::DeriveInput = syn::parse_quote! {
            #[derive(Clone)]
            enum Shape {
                #[chumsky(format = "unit")]
                Unit,
                #[chumsky(format = "Boxed[[none]]")]
                BoxedNone,
                #[chumsky(format = "Boxed[[{0}]]")]
                Boxed(Inner),
                #[chumsky(format = "Pair[[{0}, {1}]]")]
                Pair(Inner, Inner),
                #[chumsky(format = "Named[[{first} -> {second}]]")]
                Named { first: Inner, second: Inner },
            }
        };
        insta::assert_snapshot!(generate_type_enum_code(input));
    }

    #[test]
    fn test_type_enum_with_fields_pretty_print_via_display() {
        let input: syn::DeriveInput = syn::parse_quote! {
            #[derive(Clone)]
            enum Shape<T> {
                #[chumsky(format = "unit")]
                Unit,
                #[chumsky(format = "Boxed[[{0}]]")]
                Boxed(T),
            }
        };
        insta::assert_snapshot!(generate_type_enum_pretty_print_code(input));
    }

    #[test]
    fn test_not_type_enum_with_ir_fields() {
        let input: syn::DeriveInput = syn::parse_quote! {
            #[kirin(type = SimpleType)]
            enum Ops {
                #[chumsky(format = "Boxed[[{0}]]")]
                Boxed(SSAValue),
            }
        };
        assert!(
            !is_type_enum_input(input),
            "SSA fields are not plain values"
        );

        let input: syn::DeriveInput = syn::parse_quote! {
            #[kirin(type = SimpleType)]
            enum Ops {
                #[chumsky(format = "{res:type}")]
                Make { res: ResultValue },
            }
        };
        assert!(
            !is_type_enum_input(input),
            "result fields are not plain values"
        );

        let input: syn::DeriveInput = syn::parse_quote! {
            #[kirin(type = SimpleType)]
            enum Ops {
                #[chumsky(format = "run {body}")]
                Run { body: Block },
            }
        };
        assert!(!is_type_enum_input(input), "blocks are not plain values");
    }

    fn assert_type_enum_error(input: syn::DeriveInput, expected: &str) {
        let ir_input = parse_derive_input(&input).expect("Failed to parse derive input");
        assert!(is_type_enum(&ir_input), "Expected type enum detection");
        let output = GenerateTypeEnum::generate(&ir_input).to_string();
        assert!(output.contains(expected), "{output}");

        let ir_input = parse_pretty_derive_input(&input).expect("Failed to parse derive input");
        assert!(is_type_enum(&ir_input), "Expected type enum detection");
        let output = GenerateTypeEnum::generate_pretty_print_via_display(&ir_input).to_string();
        assert!(output.contains(expected), "{output}");
    }

    #[test]
    fn test_type_enum_reports_unsupported_formats() {
        let input: syn::DeriveInput = syn::parse_quote! {
            enum Ops {
                #[chumsky(format = "$boxed {0}")]
                Boxed(Inner),
            }
        };
        assert_type_enum_error(input, "may only contain literal tokens");

        let input: syn::DeriveInput = syn::parse_quote! {
            enum Shape {
                #[chumsky(format = "Pair[[{0}]]")]
                Pair(Inner, Inner),
            }
        };
        assert_type_enum_error(input, "field `1` is not used");

        let input: syn::DeriveInput = syn::parse_quote! {
            enum Shape {
                #[chumsky(format = "Pair[[{0}, {0}]]")]
                Pair(Inner),
            }
        };
        assert_type_enum_error(input, "field `0` is used more than once");

        let input: syn::DeriveInput = syn::parse_quote! {
            enum Shape {
                #[chumsky(format = "Boxed {0} [{1}]")]
                Boxed(Inner, Option<Inner>),
            }
        };
        assert_type_enum_error(input, "may only contain literal tokens");

        let input: syn::DeriveInput = syn::parse_quote! {
            enum Shape {
                #[chumsky(format = "Pair {0")]
                Pair(Inner),
            }
        };
        assert_type_enum_error(input, "Format parse error");
    }

    #[test]
    fn test_unreadable_format_text_is_reported() {
        let input: syn::DeriveInput = syn::parse_quote! {
            enum Pointer {
                #[chumsky(format = "ptr~{0}")]
                Ptr(Inner),
            }
        };
        let ir_input = parse_derive_input(&input).expect("Failed to parse derive input");
        assert!(is_type_enum(&ir_input), "Expected type enum detection");
        let output = GenerateTypeEnum::generate(&ir_input).to_string();
        assert!(
            output.contains("the format of `Ptr` contains text the lexer can't read"),
            "{output}"
        );
        assert!(!output.contains("Unexpected token"), "{output}");
    }

    #[test]
    fn test_newtype_variants_default_to_their_field() {
        let input: syn::DeriveInput = syn::parse_quote! {
            enum Scalar {
                Int(i64),
                #[chumsky(format = "flag {0}")]
                Flag(bool),
            }
        };
        assert!(
            is_type_enum_input(input),
            "a single unnamed field defaults to {{0}}"
        );

        let input: syn::DeriveInput = syn::parse_quote! {
            enum Scalar {
                Int { value: i64 },
            }
        };
        assert_type_enum_error(input, "a type enum variant needs a format");

        let input: syn::DeriveInput = syn::parse_quote! {
            enum Scalar {
                Pair(i64, i64),
            }
        };
        assert_type_enum_error(input, "a type enum variant needs a format");

        let input: syn::DeriveInput = syn::parse_quote! {
            enum Scalar {
                #[chumsky(format = "unit")]
                Unit,
                Bare,
            }
        };
        assert_type_enum_error(input, "a type enum variant needs a format");
    }

    #[test]
    fn test_value_enum_ties_keep_declaration_order_and_field_labels() {
        let input: syn::DeriveInput = syn::parse_quote! {
            #[derive(Clone)]
            enum Marker {
                Labelled(Label),
                #[chumsky(format = "tag")]
                Bare,
                #[chumsky(format = "tag[[{0}]]")]
                Sized(Size),
            }
        };
        insta::assert_snapshot!(generate_type_enum_code(input));
    }

    #[test]
    fn test_generic_type_enum_with_fields() {
        let input: syn::DeriveInput = syn::parse_quote! {
            #[derive(Clone, PartialEq)]
            enum Slot<T> {
                #[chumsky(format = "empty")]
                Empty,
                #[chumsky(format = "Slot[[{0}]]")]
                Filled(T),
            }
        };
        insta::assert_snapshot!(generate_type_enum_code(input));
    }

    #[test]
    fn test_not_type_enum_with_explicit_ir_type() {
        let input: syn::DeriveInput = syn::parse_quote! {
            #[kirin(type = SimpleType)]
            enum Decls {
                #[chumsky(format = "barrier {n}")]
                Barrier { n: i64 },
            }
        };
        assert!(
            !is_type_enum_input(input.clone()),
            "a dialect of value fields is not a type enum"
        );
        let ir_input = parse_pretty_derive_input(&input).expect("Failed to parse derive input");
        assert!(
            !is_type_enum(&ir_input),
            "the printer derive agrees with the parser derive"
        );

        let input: syn::DeriveInput = syn::parse_quote! {
            #[kirin(crate = kirin_ir, type = SimpleType)]
            enum Decls {
                #[chumsky(format = "nop")]
                Nop,
            }
        };
        assert!(
            !is_type_enum_input(input),
            "`type` is found among other `#[kirin]` options"
        );

        let input: syn::DeriveInput = syn::parse_quote! {
            #[kirin(type = SimpleType)]
            enum Language {
                Arith(ArithOps),
                Cf(CfOps),
            }
        };
        assert!(
            !is_type_enum_input(input),
            "a language missing `#[wraps]` does not default its variants to `{{0}}`"
        );
    }
}
