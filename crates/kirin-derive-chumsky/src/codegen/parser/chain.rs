//! Parser chain building and AST constructor generation.

use std::collections::HashMap;

use proc_macro2::TokenStream;
use quote::{format_ident, quote};

use crate::ChumskyLayout;
use kirin_derive_toolkit::ir::fields::{Collection, FieldInfo};

use kirin_derive_toolkit::ir::fields::FieldCategory;

use crate::field_kind;
use crate::format::{BodyProjection, Format, FormatElement, FormatOption};
use crate::validation::FieldOccurrence;

use super::GenerateHasDialectParser;

/// Represents a part of the parser chain.
enum ParserPart {
    /// A token parser (literal tokens to match)
    Token(TokenStream),
    /// A field parser (parses a field value)
    Field(TokenStream, syn::Ident),
    /// An optional section — inner parts wrapped in `.or_not()`
    OptionalSection(Vec<ParserPart>),
}

pub(super) struct ParserChain {
    pub parser: TokenStream,
    pub pattern: TokenStream,
    pub optional_bindings: TokenStream,
}

impl GenerateHasDialectParser {
    /// Builds a parser chain from the format string and field occurrences.
    pub(super) fn build_parser_chain(
        &self,
        format: &Format<'_>,
        occurrences: &[FieldOccurrence<'_>],
        crate_path: &syn::Path,
        ast_name: &syn::Ident,
        ir_type: &syn::Path,
        type_params: &[TokenStream],
    ) -> ParserChain {
        let mut occurrence_iter = occurrences.iter();
        let mut parser_parts: Vec<ParserPart> = Vec::new();

        self.collect_parser_parts(
            format.elements(),
            &mut occurrence_iter,
            &mut parser_parts,
            crate_path,
            ast_name,
            ir_type,
            type_params,
        );

        let mut optional_bindings = TokenStream::new();
        let parts =
            Self::flatten_optional_sections(parser_parts, crate_path, &mut optional_bindings);
        ParserChain {
            parser: Self::build_chain_from_flat_parts(&parts, crate_path),
            pattern: build_pattern(&Self::field_names(&parts)),
            optional_bindings,
        }
    }

    fn field_names(parts: &[ParserPart]) -> Vec<syn::Ident> {
        parts
            .iter()
            .filter_map(|part| match part {
                ParserPart::Field(_, name) => Some(name.clone()),
                _ => None,
            })
            .collect()
    }

    /// An optional group yields one outer Option, regardless of its field count.
    fn flatten_optional_sections(
        parts: Vec<ParserPart>,
        path: &syn::Path,
        bindings: &mut TokenStream,
    ) -> Vec<ParserPart> {
        parts
            .into_iter()
            .enumerate()
            .map(|(index, part)| {
                let ParserPart::OptionalSection(inner) = part else {
                    return part;
                };
                // Validation rejects nested optional sections.
                let inner_parser = Self::build_chain_from_flat_parts(&inner, path);
                let fields = Self::field_names(&inner);
                let parser = quote! { (#inner_parser).or_not() };
                match fields.as_slice() {
                    [] => ParserPart::Token(quote! { #parser.ignored() }),
                    [field] => ParserPart::Field(parser, field.clone()),
                    fields => {
                        let name = format_ident!("__optional_section_{index}");
                        let pattern = build_pattern(fields);
                        let absent = fields.iter().map(|_| quote! { None });
                        bindings.extend(quote! {
                            let (#(#fields),*) = match #name {
                                Some(#pattern) => (#(Some(#fields)),*),
                                None => (#(#absent),*),
                            };
                        });
                        ParserPart::Field(parser, name)
                    }
                }
            })
            .collect()
    }

    /// Builds a chained parser expression from a flat list of Token/Field parts.
    fn build_chain_from_flat_parts(
        parser_parts: &[ParserPart],
        crate_path: &syn::Path,
    ) -> TokenStream {
        if parser_parts.is_empty() {
            return quote! { #crate_path::chumsky::prelude::empty() };
        }

        let first_field_idx = parser_parts
            .iter()
            .position(|p| matches!(p, ParserPart::Field(..)));

        let mut parser_expr: Option<TokenStream> = None;

        for (i, part) in parser_parts.iter().enumerate() {
            match part {
                ParserPart::Token(tok_parser) => match &parser_expr {
                    Some(expr) => {
                        parser_expr = Some(quote! { #expr.then_ignore(#tok_parser) });
                    }
                    None => {
                        if first_field_idx.is_some() && i < first_field_idx.unwrap() {
                            continue;
                        } else {
                            parser_expr = Some(quote! { #tok_parser });
                        }
                    }
                },
                ParserPart::Field(field_parser, _) => match &parser_expr {
                    Some(expr) => {
                        parser_expr = Some(quote! { #expr.then(#field_parser) });
                    }
                    None => {
                        let preceding_tokens: Vec<_> = parser_parts[..i]
                            .iter()
                            .filter_map(|p| match p {
                                ParserPart::Token(t) => Some(t.clone()),
                                _ => None,
                            })
                            .collect();

                        if !preceding_tokens.is_empty() {
                            let mut combined = preceding_tokens[0].clone();
                            for tok in &preceding_tokens[1..] {
                                combined = quote! { #combined.then_ignore(#tok) };
                            }
                            parser_expr = Some(quote! { #combined.ignore_then(#field_parser) });
                        } else {
                            parser_expr = Some(field_parser.clone());
                        }
                    }
                },
                ParserPart::OptionalSection(_) => {
                    unreachable!("OptionalSection should have been flattened before building chain")
                }
            }
        }

        parser_expr.unwrap_or_else(|| quote! { #crate_path::chumsky::prelude::empty() })
    }

    /// Collects parser parts from format elements, recursing into optional sections.
    fn collect_parser_parts<'a, 'b>(
        &self,
        elements: &[FormatElement<'_>],
        occurrence_iter: &mut impl Iterator<Item = &'b FieldOccurrence<'a>>,
        parser_parts: &mut Vec<ParserPart>,
        crate_path: &syn::Path,
        ast_name: &syn::Ident,
        ir_type: &syn::Path,
        type_params: &[TokenStream],
    ) where
        'a: 'b,
    {
        for elem in elements {
            match elem {
                FormatElement::Token(tokens) => {
                    parser_parts.push(ParserPart::Token(self.token_parser(tokens)));
                }
                FormatElement::Keyword(name) => {
                    parser_parts.push(ParserPart::Token(self.keyword_parser(name)));
                }
                FormatElement::Field(_, _) => {
                    let occurrence = occurrence_iter
                        .next()
                        .expect("occurrence sequence mismatch");
                    parser_parts.push(ParserPart::Field(
                        self.field_parser(crate_path, occurrence, ast_name, ir_type, type_params),
                        occurrence.var_name.clone(),
                    ));
                }
                FormatElement::Context(proj) => match proj {
                    crate::format::ContextProjection::Name => {
                        parser_parts.push(ParserPart::Token(quote! { #crate_path::symbol() }));
                    }
                },
                FormatElement::Optional(inner) => {
                    let mut inner_parts = Vec::new();
                    self.collect_parser_parts(
                        inner,
                        occurrence_iter,
                        &mut inner_parts,
                        crate_path,
                        ast_name,
                        ir_type,
                        type_params,
                    );
                    parser_parts.push(ParserPart::OptionalSection(inner_parts));
                }
            }
        }
    }

    fn field_parser(
        &self,
        crate_path: &syn::Path,
        occurrence: &FieldOccurrence<'_>,
        ast_name: &syn::Ident,
        ir_type: &syn::Path,
        type_params: &[TokenStream],
    ) -> TokenStream {
        let field = occurrence.field;
        let base = field_kind::parser_expr(
            field,
            crate_path,
            &occurrence.option,
            ast_name,
            ir_type,
            type_params,
            occurrence.in_optional,
        );
        match field.collection {
            // Validation requires Option fields to be inside an optional section.
            // The section parser supplies the Option for the entire group.
            Collection::Single | Collection::Option => base,
            Collection::Vec => quote! {
                #base
                    .separated_by(#crate_path::chumsky::prelude::just(#crate_path::Token::Comma))
                    .allow_trailing()
                    .collect::<::std::vec::Vec<_>>()
            },
        }
    }

    pub(super) fn ast_constructor(
        &self,
        ast_name: &syn::Ident,
        variant: Option<&syn::Ident>,
        collected: &[FieldInfo<ChumskyLayout>],
        occurrences: &[FieldOccurrence<'_>],
        crate_path: &syn::Path,
        type_params: &[TokenStream],
    ) -> TokenStream {
        let mut field_occurrences: HashMap<usize, Vec<&FieldOccurrence>> = HashMap::new();
        for occ in occurrences {
            field_occurrences
                .entry(occ.field.index)
                .or_default()
                .push(occ);
        }

        let ast_fields: Vec<_> = collected
            .iter()
            .filter(|f| field_occurrences.contains_key(&f.index) || !f.has_default())
            .collect();

        let has_named = collected.iter().any(|f| f.ident.is_some());

        let phantom_data = if type_params.is_empty() {
            quote! { ::core::marker::PhantomData::<fn() -> (&'t (), __TypeOutput, __LanguageOutput)> }
        } else {
            quote! { ::core::marker::PhantomData::<fn() -> (&'t (), #(#type_params,)* __TypeOutput, __LanguageOutput)> }
        };

        // Track result index for multi-result support
        let mut result_idx = 0usize;

        if has_named {
            let assigns: Vec<_> = ast_fields
                .iter()
                .map(|field| {
                    let name = field.ident.as_ref().unwrap();
                    let ri = if field.category() == FieldCategory::Result {
                        let idx = result_idx;
                        result_idx += 1;
                        Some(idx)
                    } else {
                        None
                    };
                    let value = self.build_field_value(field, &field_occurrences, crate_path, ri);
                    quote! { #name: #value }
                })
                .collect();
            match variant {
                Some(v) => quote! { #ast_name::#v { #(#assigns),* } },
                None => quote! { #ast_name { #(#assigns,)* _marker: #phantom_data } },
            }
        } else {
            let mut sorted_ast_fields: Vec<_> = ast_fields.clone();
            sorted_ast_fields.sort_by_key(|f| f.index);

            let values: Vec<_> = sorted_ast_fields
                .iter()
                .map(|field| {
                    let ri = if field.category() == FieldCategory::Result {
                        let idx = result_idx;
                        result_idx += 1;
                        Some(idx)
                    } else {
                        None
                    };
                    self.build_field_value(field, &field_occurrences, crate_path, ri)
                })
                .collect();
            match variant {
                Some(v) => quote! { #ast_name::#v ( #(#values),* ) },
                None => quote! { #ast_name ( #(#values,)* #phantom_data ) },
            }
        }
    }

    /// Builds an AST constructor for new-format mode where result names
    /// come from the generic `result_name_list()` parser.
    ///
    /// The `__result_names` variable is a `Vec<Spanned<&'t str>>` available
    /// in the generated code, containing the parsed result names in order.
    pub(super) fn ast_constructor_new_format(
        &self,
        ast_name: &syn::Ident,
        variant: Option<&syn::Ident>,
        collected: &[FieldInfo<ChumskyLayout>],
        occurrences: &[FieldOccurrence<'_>],
        crate_path: &syn::Path,
        type_params: &[TokenStream],
    ) -> TokenStream {
        let mut field_occurrences: HashMap<usize, Vec<&FieldOccurrence>> = HashMap::new();
        for occ in occurrences {
            field_occurrences
                .entry(occ.field.index)
                .or_default()
                .push(occ);
        }

        let ast_fields: Vec<_> = collected
            .iter()
            .filter(|f| {
                // In new-format, result fields are always included (even without occurrences)
                f.category() == FieldCategory::Result
                    || field_occurrences.contains_key(&f.index)
                    || !f.has_default()
            })
            .collect();

        let has_named = collected.iter().any(|f| f.ident.is_some());

        let phantom_data = if type_params.is_empty() {
            quote! { ::core::marker::PhantomData::<fn() -> (&'t (), __TypeOutput, __LanguageOutput)> }
        } else {
            quote! { ::core::marker::PhantomData::<fn() -> (&'t (), #(#type_params,)* __TypeOutput, __LanguageOutput)> }
        };

        // Count result fields to generate index-based access into __result_names
        let mut result_idx = 0usize;

        if has_named {
            let assigns: Vec<_> = ast_fields
                .iter()
                .map(|field| {
                    let name = field.ident.as_ref().unwrap();
                    if field.category() == FieldCategory::Result {
                        let value = match field.collection {
                            Collection::Vec => {
                                // Don't increment result_idx — Vec consumes all remaining results
                                self.build_vec_result_values(
                                    field,
                                    &field_occurrences,
                                    crate_path,
                                    result_idx,
                                )
                            }
                            _ => {
                                let v = self.build_new_format_result_value(
                                    field,
                                    &field_occurrences,
                                    crate_path,
                                    result_idx,
                                );
                                result_idx += 1;
                                v
                            }
                        };
                        quote! { #name: #value }
                    } else {
                        let value =
                            self.build_field_value(field, &field_occurrences, crate_path, None);
                        quote! { #name: #value }
                    }
                })
                .collect();
            match variant {
                Some(v) => quote! { #ast_name::#v { #(#assigns),* } },
                None => quote! { #ast_name { #(#assigns,)* _marker: #phantom_data } },
            }
        } else {
            let mut sorted_ast_fields: Vec<_> = ast_fields.clone();
            sorted_ast_fields.sort_by_key(|f| f.index);

            let values: Vec<_> = sorted_ast_fields
                .iter()
                .map(|field| {
                    if field.category() == FieldCategory::Result {
                        match field.collection {
                            Collection::Vec => self.build_vec_result_values(
                                field,
                                &field_occurrences,
                                crate_path,
                                result_idx,
                            ),
                            _ => {
                                let v = self.build_new_format_result_value(
                                    field,
                                    &field_occurrences,
                                    crate_path,
                                    result_idx,
                                );
                                result_idx += 1;
                                v
                            }
                        }
                    } else {
                        self.build_field_value(field, &field_occurrences, crate_path, None)
                    }
                })
                .collect();
            match variant {
                Some(v) => quote! { #ast_name::#v ( #(#values),* ) },
                None => quote! { #ast_name ( #(#values,)* #phantom_data ) },
            }
        }
    }

    /// Builds a ResultValue AST field for new-format mode.
    ///
    /// The name comes from `__result_names[idx]` and the type comes from
    /// the `:type` occurrence in the format string (if present). When no
    /// `:type` projection is in the format, falls back to the `#[kirin(type = expr)]`
    /// annotation to ensure the SSA always gets a type during emission.
    fn build_new_format_result_value(
        &self,
        field: &FieldInfo<ChumskyLayout>,
        field_occurrences: &HashMap<usize, Vec<&FieldOccurrence>>,
        crate_path: &syn::Path,
        result_idx: usize,
    ) -> TokenStream {
        let type_occ = field_occurrences
            .get(&field.index)
            .and_then(|occs| occs.iter().find(|o| matches!(o.option, FormatOption::Type)));

        let ty_expr = if let Some(type_occ) = type_occ {
            let var = &type_occ.var_name;
            quote! { Some(#var.ty.clone()) }
        } else if let Some(ssa_type) = field.ssa_type() {
            // No :type in format string — use the #[kirin(type = expr)] annotation
            // to ensure the ResultValue SSA gets a type during emission.
            quote! { Some(#ssa_type) }
        } else {
            quote! { None }
        };

        quote! {
            #crate_path::ResultValue {
                name: __result_names[#result_idx].clone(),
                ty: #ty_expr,
                result_index: #result_idx,
            }
        }
    }

    /// Builds a `Vec<ResultValue>` AST field for new-format mode.
    ///
    /// For `Vec<ResultValue>` fields, each element gets its name from
    /// `__result_names[base + i]` and its type from the `:type` occurrence
    /// (if present). When there's a `:type` occurrence, the type list is
    /// zipped with the result names. When absent, all results get auto-placeholder types.
    fn build_vec_result_values(
        &self,
        field: &FieldInfo<ChumskyLayout>,
        field_occurrences: &HashMap<usize, Vec<&FieldOccurrence>>,
        crate_path: &syn::Path,
        base_idx: usize,
    ) -> TokenStream {
        let type_occ = field_occurrences
            .get(&field.index)
            .and_then(|occs| occs.iter().find(|o| matches!(o.option, FormatOption::Type)));

        if let Some(type_occ) = type_occ {
            // Has :type occurrence — zip type list with result names
            let var = &type_occ.var_name;
            quote! {
                #var.iter().enumerate().map(|(i, ty_val)| {
                    #crate_path::ResultValue {
                        name: __result_names[#base_idx + i].clone(),
                        ty: Some(ty_val.ty.clone()),
                        result_index: #base_idx + i,
                    }
                }).collect::<::std::vec::Vec<_>>()
            }
        } else if let Some(ssa_type) = field.ssa_type() {
            // No :type in format, but has #[kirin(type = expr)]
            quote! {
                (0..__result_names.len()).map(|i| {
                    #crate_path::ResultValue {
                        name: __result_names[#base_idx + i].clone(),
                        ty: Some(#ssa_type),
                        result_index: #base_idx + i,
                    }
                }).collect::<::std::vec::Vec<_>>()
            }
        } else {
            // No type info — use None (auto-placeholder will be applied by builder)
            quote! {
                (0..__result_names.len()).map(|i| {
                    #crate_path::ResultValue {
                        name: __result_names[#base_idx + i].clone(),
                        ty: None,
                        result_index: #base_idx + i,
                    }
                }).collect::<::std::vec::Vec<_>>()
            }
        }
    }

    fn build_field_value(
        &self,
        field: &FieldInfo<ChumskyLayout>,
        field_occurrences: &HashMap<usize, Vec<&FieldOccurrence>>,
        crate_path: &syn::Path,
        result_index: Option<usize>,
    ) -> TokenStream {
        let occs = field_occurrences.get(&field.index);
        match occs {
            None => {
                unreachable!(
                    "field '{}' not in format string - this should have been caught earlier",
                    field
                )
            }
            // Check for body projection occurrences — reconstruct flat AST from pieces
            Some(occs)
                if occs
                    .iter()
                    .any(|o| matches!(o.option, FormatOption::Body(_))) =>
            {
                self.build_projected_field_value(field, occs, crate_path)
            }
            // Check for signature projection occurrences — reconstruct Signature from pieces
            Some(occs)
                if occs
                    .iter()
                    .any(|o| matches!(o.option, FormatOption::Signature(_))) =>
            {
                self.build_projected_signature_value(occs)
            }
            Some(occs) if occs.len() == 1 => {
                let occ = occs[0];
                let var = &occ.var_name;

                match &occ.option {
                    FormatOption::Name => {
                        field_kind::construct_from_name_only(field, crate_path, var, result_index)
                            .unwrap_or_else(|| quote! { #var })
                    }
                    FormatOption::Type if field.category().is_ssa_like() => {
                        unreachable!(
                            "field '{}' has only :type occurrence - this should have been caught by validation",
                            field
                        )
                    }
                    _ => quote! { #var },
                }
            }
            Some(occs) => {
                let name_occ = occs.iter().find(|o| matches!(o.option, FormatOption::Name));
                let type_occ = occs.iter().find(|o| matches!(o.option, FormatOption::Type));

                match (name_occ, type_occ) {
                    (Some(name), Some(ty)) => field_kind::construct_from_name_and_type(
                        field,
                        crate_path,
                        &name.var_name,
                        &ty.var_name,
                        result_index,
                    )
                    .unwrap_or_else(|| {
                        let var = &occs[0].var_name;
                        quote! { #var }
                    }),
                    _ => {
                        let var = &occs[0].var_name;
                        quote! { #var }
                    }
                }
            }
        }
    }

    /// Reconstructs a flat AST type from individually-parsed projection pieces.
    fn build_projected_field_value(
        &self,
        field: &FieldInfo<ChumskyLayout>,
        occs: &[&FieldOccurrence],
        crate_path: &syn::Path,
    ) -> TokenStream {
        // Helper: find the variable for a specific body projection
        let find_var = |proj: BodyProjection| -> Option<&syn::Ident> {
            occs.iter()
                .find(|o| matches!(&o.option, FormatOption::Body(p) if *p == proj))
                .map(|o| &o.var_name)
        };

        match field.category() {
            FieldCategory::DiGraph => {
                let ports_expr = find_var(BodyProjection::Ports)
                    .map(|v| quote! { #v })
                    .unwrap_or_else(|| quote! { ::std::vec::Vec::new() });
                let captures_expr = find_var(BodyProjection::Captures)
                    .map(|v| quote! { #v })
                    .unwrap_or_else(|| quote! { ::std::vec::Vec::new() });
                // digraph_body_statements returns (Vec<Spanned<S>>, Vec<Spanned<&str>>)
                let (stmts_expr, yields_expr) = if let Some(body) = find_var(BodyProjection::Body) {
                    (quote! { #body.0 }, quote! { #body.1 })
                } else {
                    (
                        quote! { ::std::vec::Vec::new() },
                        quote! { ::std::vec::Vec::new() },
                    )
                };

                quote! {
                    #crate_path::DiGraph {
                        name: ::core::option::Option::None,
                        ports: #ports_expr,
                        captures: #captures_expr,
                        statements: #stmts_expr,
                        yields: #yields_expr,
                    }
                }
            }
            FieldCategory::UnGraph => {
                let ports_expr = find_var(BodyProjection::Ports)
                    .map(|v| quote! { #v })
                    .unwrap_or_else(|| quote! { ::std::vec::Vec::new() });
                let captures_expr = find_var(BodyProjection::Captures)
                    .map(|v| quote! { #v })
                    .unwrap_or_else(|| quote! { ::std::vec::Vec::new() });
                let stmts_expr = find_var(BodyProjection::Body)
                    .map(|v| quote! { #v })
                    .unwrap_or_else(|| quote! { ::std::vec::Vec::new() });

                quote! {
                    #crate_path::UnGraph {
                        name: ::core::option::Option::None,
                        ports: #ports_expr,
                        captures: #captures_expr,
                        statements: #stmts_expr,
                    }
                }
            }
            FieldCategory::Block => {
                let args_expr = find_var(BodyProjection::Args)
                    .map(|v| quote! { #v })
                    .unwrap_or_else(|| quote! { ::std::vec::Vec::new() });
                let stmts_expr = find_var(BodyProjection::Body)
                    .map(|v| quote! { #v })
                    .unwrap_or_else(|| quote! { ::std::vec::Vec::new() });

                // Block fields are Spanned<Block>, so we wrap in Spanned
                quote! {
                    #crate_path::Spanned {
                        value: #crate_path::Block {
                            label: ::core::option::Option::None,
                            arguments: #args_expr,
                            statements: #stmts_expr,
                        },
                        span: #crate_path::chumsky::span::SimpleSpan::from(0..0),
                    }
                }
            }
            FieldCategory::CFG => {
                // cfg_body returns Vec<Spanned<Block>>
                let blocks_expr = find_var(BodyProjection::Body)
                    .map(|v| quote! { #v })
                    .unwrap_or_else(|| quote! { ::std::vec::Vec::new() });

                quote! {
                    #crate_path::CFG {
                        blocks: #blocks_expr,
                    }
                }
            }
            _ => unreachable!("body projections only valid on body field types"),
        }
    }

    /// Reconstruct a `Signature` from its `{sig:inputs}` and `{sig:return}` projection variables.
    fn build_projected_signature_value(&self, occs: &[&FieldOccurrence]) -> TokenStream {
        use crate::format::SignatureProjection;
        let ir_path = &self.config.ir_path;
        let find_sig_var = |proj: SignatureProjection| -> Option<&syn::Ident> {
            occs.iter()
                .find(|o| matches!(&o.option, FormatOption::Signature(p) if *p == proj))
                .map(|o| &o.var_name)
        };
        let inputs_var = find_sig_var(SignatureProjection::Inputs)
            .expect("validation ensures {sig:inputs} is present");
        let return_var = find_sig_var(SignatureProjection::Return)
            .expect("validation ensures {sig:return} is present");
        quote! { #ir_path::Signature::new().takes(#inputs_var).returns_each(#return_var) }
    }

    pub(super) fn token_parser(&self, tokens: &[kirin_lexer::Token<'_>]) -> TokenStream {
        use kirin_lexer::Token as T;
        let crate_path = &self.config.crate_path;

        // Map format-string escape tokens to their runtime equivalents.
        // In the format string, {{ produces EscapedLBrace, but at runtime
        // the input lexer produces LBrace for literal {.
        // Similarly, [[ produces EscapedLBracket, but at runtime
        // the input lexer produces LBracket for literal [.
        let map_token = |tok: &kirin_lexer::Token<'_>| -> TokenStream {
            match tok {
                T::EscapedLBrace => quote! { #crate_path::Token::LBrace },
                T::EscapedRBrace => quote! { #crate_path::Token::RBrace },
                T::EscapedLBracket => quote! { #crate_path::Token::LBracket },
                T::EscapedRBracket => quote! { #crate_path::Token::RBracket },
                other => quote! { #other },
            }
        };

        let mut iter = tokens.iter();
        let Some(first) = iter.next() else {
            return quote! { #crate_path::chumsky::prelude::empty().ignored() };
        };
        let first_tok = map_token(first);
        let mut parser = quote! { #crate_path::chumsky::prelude::just(#first_tok) };
        for tok in iter {
            let mapped = map_token(tok);
            parser = quote! { #parser.then_ignore(#crate_path::chumsky::prelude::just(#mapped)) };
        }
        parser
    }

    fn keyword_parser(&self, name: &str) -> TokenStream {
        let crate_path = &self.config.crate_path;
        quote! {
            {
                let __keyword_parser: #crate_path::BoxedParser<'t, I, _> = if namespace.is_empty() {
                    #crate_path::chumsky::prelude::just(#crate_path::Token::Identifier(#name)).boxed()
                } else {
                    let mut __parts: ::std::vec::Vec<&'static str> = namespace.to_vec();
                    __parts.push(#name);
                    let mut __p: #crate_path::BoxedParser<'t, I, _> = #crate_path::chumsky::prelude::just(
                        #crate_path::Token::Identifier(__parts[0])
                    ).boxed();
                    for &__part in &__parts[1..] {
                        __p = __p
                            .then_ignore(#crate_path::chumsky::prelude::just(#crate_path::Token::Dot))
                            .then_ignore(#crate_path::chumsky::prelude::just(
                                #crate_path::Token::Identifier(__part)
                            ))
                            .boxed();
                    }
                    __p
                };
                __keyword_parser
            }
        }
    }
}

/// Builds a nested tuple pattern for field variables.
fn build_pattern(var_names: &[syn::Ident]) -> TokenStream {
    if var_names.is_empty() {
        return quote! { _ };
    }

    let mut iter = var_names.iter();
    let first = iter.next().unwrap();
    let mut pattern = quote! { #first };

    for ident in iter {
        pattern = quote! { (#pattern, #ident) };
    }

    pattern
}
