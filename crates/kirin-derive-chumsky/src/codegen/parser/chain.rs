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

use crate::codegen::Syntax;

fn named_field(name: &syn::Ident, value: TokenStream) -> TokenStream {
    if syn::parse2::<syn::Ident>(value.clone()).is_ok_and(|var| var == *name) {
        quote! { #name }
    } else {
        quote! { #name: #value }
    }
}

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

impl Syntax<'_> {
    /// Builds a parser chain from the format string and field occurrences.
    pub(super) fn build_parser_chain(
        &self,
        format: &Format<'_>,
        occurrences: &[FieldOccurrence<'_>],
        crate_path: &syn::Path,
        ir_type: &syn::Path,
    ) -> ParserChain {
        let mut occurrence_iter = occurrences.iter();
        let mut parser_parts: Vec<ParserPart> = Vec::new();

        let mut optional_bindings = TokenStream::new();
        self.collect_parser_parts(
            format.elements(),
            None,
            &mut occurrence_iter,
            &mut parser_parts,
            crate_path,
            ir_type,
        );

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
    ///
    /// A body region captures its own braces, so the `{{` before it and the
    /// `}}` after it are dropped. An ordered body is captured whole: its
    /// statements, literal tail and yields.
    fn collect_parser_parts<'a, 'b>(
        &self,
        elements: &[FormatElement<'_>],
        after: Option<&FormatElement<'_>>,
        occurrence_iter: &mut impl Iterator<Item = &'b FieldOccurrence<'a>>,
        parser_parts: &mut Vec<ParserPart>,
        crate_path: &syn::Path,
        ir_type: &syn::Path,
    ) where
        'a: 'b,
    {
        use kirin_lexer::Token as T;
        let mut after_region = false;
        let mut index = 0;
        while index < elements.len() {
            let elem = &elements[index];
            index += 1;
            match elem {
                FormatElement::Token { tokens, .. } => {
                    let mut tokens = tokens.as_slice();
                    if after_region {
                        tokens = tokens.strip_prefix(&[T::EscapedRBrace]).unwrap_or(tokens);
                    }
                    if elements.get(index).is_some_and(opens_region) {
                        tokens = tokens.strip_suffix(&[T::EscapedLBrace]).unwrap_or(tokens);
                    }
                    if !tokens.is_empty() {
                        parser_parts.push(ParserPart::Token(self.token_parser(tokens)));
                    }
                    after_region = false;
                }
                FormatElement::Keyword(name) => {
                    parser_parts.push(ParserPart::Token(
                        quote!(#crate_path::namespaced_keyword(namespace, #name)),
                    ));
                    after_region = false;
                }
                FormatElement::Field(_, FormatOption::Body(BodyProjection::Statements)) => {
                    let occurrence = occurrence_iter
                        .next()
                        .expect("occurrence sequence mismatch");
                    // Validation leaves only literal tokens before the yields.
                    let mut tail = Vec::new();
                    while let Some(FormatElement::Token { tokens, .. }) = elements.get(index) {
                        tail.extend(tokens.iter().cloned());
                        index += 1;
                    }
                    // The yields belong to the ordered body's content.
                    index += 1;
                    occurrence_iter
                        .next()
                        .expect("validation pairs :statements with :yields");
                    let tail = tail.iter().map(|token| self.runtime_token(token));
                    parser_parts.push(ParserPart::Field(
                        quote! { #crate_path::ordered_region(&[#(#tail),*]) },
                        occurrence.var_name.clone(),
                    ));
                    after_region = true;
                }
                FormatElement::Field(_, _) => {
                    let occurrence = occurrence_iter
                        .next()
                        .expect("occurrence sequence mismatch");
                    after_region = opens_region(elem);
                    // An operand that ends a statement is not followed by `=`,
                    // directly or at the start of an optional section.
                    let starts_with_equal = |element: Option<&FormatElement<'_>>| {
                        matches!(
                            element,
                            Some(FormatElement::Token { tokens, .. })
                                if tokens.first() == Some(&kirin_lexer::Token::Equal)
                        )
                    };
                    // Optional sections may be absent, so look past them.
                    let mut rest = elements[index..].iter().chain(after);
                    let followed_by_equal = loop {
                        match rest.next() {
                            Some(FormatElement::Optional(inner)) => {
                                if starts_with_equal(inner.first()) {
                                    break true;
                                }
                            }
                            next => break starts_with_equal(next),
                        }
                    };
                    let ends_statement = !followed_by_equal;
                    parser_parts.push(ParserPart::Field(
                        self.field_parser(crate_path, occurrence, ir_type, ends_statement),
                        occurrence.var_name.clone(),
                    ));
                }
                FormatElement::Context(proj) => {
                    match proj {
                        crate::format::ContextProjection::Name => {
                            parser_parts.push(ParserPart::Token(quote! { #crate_path::symbol() }));
                        }
                    }
                    after_region = false;
                }
                FormatElement::Optional(inner) => {
                    let mut inner_parts = Vec::new();
                    self.collect_parser_parts(
                        inner,
                        elements.get(index).or(after),
                        occurrence_iter,
                        &mut inner_parts,
                        crate_path,
                        ir_type,
                    );
                    parser_parts.push(ParserPart::OptionalSection(inner_parts));
                    after_region = false;
                }
            }
        }
    }

    fn field_parser(
        &self,
        crate_path: &syn::Path,
        occurrence: &FieldOccurrence<'_>,
        ir_type: &syn::Path,
        ends_statement: bool,
    ) -> TokenStream {
        let field = occurrence.field;
        let mut base = field_kind::parser_expr(
            field,
            crate_path,
            &occurrence.option,
            ir_type,
            occurrence.in_optional,
        );
        // A fixed list takes at most its length, so a later field can follow
        // it after the same separator. A shorter list reaches the emit-time
        // arity check, which names the field.
        let max = match &field.collection {
            Collection::Storage(storage) => storage.fixed_count(),
            _ => None,
        };
        // A trailing operand sequence can be followed immediately by
        // the next statement's result names in an ordered body.
        if field.category() == FieldCategory::Argument
            && matches!(occurrence.option, FormatOption::Default)
        {
            if field.collection.is_list() {
                let max = max.map_or_else(|| quote!(None), |n| quote!(Some(#n)));
                return quote! { #crate_path::ssa_values::<_, #ir_type>(#ends_statement, #max) };
            }
            if ends_statement && occurrence.in_optional {
                base = quote! {
                    #crate_path::result_name_list().not().ignore_then(#base)
                };
            }
        }
        let separator = quote!(#crate_path::chumsky::prelude::just(#crate_path::Token::Comma));
        match &field.collection {
            // Validation requires Option fields to be inside an optional section.
            // The section parser supplies the Option for the entire group.
            Collection::Single | Collection::Option => base,
            Collection::Vec | Collection::Storage(_) => {
                let repeat =
                    max.map_or_else(|| quote!(.allow_trailing()), |n| quote!(.at_most(#n)));
                quote! {
                    #base
                        .separated_by(#separator)
                        #repeat
                        .collect::<::std::vec::Vec<_>>()
                }
            }
        }
    }

    pub(super) fn ast_constructor(
        &self,
        ast_name: &syn::Ident,
        variant: Option<&syn::Ident>,
        syntax: &crate::codegen::StatementSyntax<'_>,
        tuple: bool,
        occurrences: &[FieldOccurrence<'_>],
        crate_path: &syn::Path,
    ) -> TokenStream {
        let mut field_occurrences: HashMap<usize, Vec<&FieldOccurrence>> = HashMap::new();
        for occ in occurrences {
            field_occurrences
                .entry(occ.field.index)
                .or_default()
                .push(occ);
        }

        // Named and positional fields use the same result numbering.
        let mut result_index = 0;
        let mut fields = syntax.ast_fields();
        if tuple {
            fields.sort_by_key(|field| field.index);
        }
        let values = fields.into_iter().map(|field| {
            let value = match (field.category(), &field.collection) {
                (FieldCategory::Result, collection) if collection.is_list() => {
                    // A fixed list takes its own names; a variadic one is last.
                    let len = match collection {
                        Collection::Storage(storage) => storage.fixed_count(),
                        _ => None,
                    };
                    let value = self.build_vec_result_values(
                        field,
                        &field_occurrences,
                        crate_path,
                        result_index,
                        len,
                    );
                    result_index += len.unwrap_or_default();
                    value
                }
                (FieldCategory::Result, _) => {
                    let value = self.build_result_value(
                        field,
                        &field_occurrences,
                        crate_path,
                        result_index,
                    );
                    result_index += 1;
                    value
                }
                _ => self.build_field_value(field, &field_occurrences, crate_path, None),
            };
            match &field.ident {
                Some(name) => named_field(name, value),
                None => value,
            }
        });
        let constructor = match variant {
            Some(name) => quote!(#ast_name::#name),
            None => quote!(#ast_name),
        };
        if tuple {
            quote!(#constructor(#(#values),*))
        } else {
            quote!(#constructor { #(#values),* })
        }
    }

    /// Builds a fixed ResultValue AST field.
    ///
    /// The name comes from `__result_names[idx]` and the type comes from
    /// the `:type` occurrence in the format string (if present). When no
    /// `:type` projection is in the format, falls back to the `#[kirin(type = expr)]`
    /// annotation to ensure the SSA always gets a type during emission.
    fn build_result_value(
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
    /// A list of fixed length `len` takes only its own names.
    fn build_vec_result_values(
        &self,
        field: &FieldInfo<ChumskyLayout>,
        field_occurrences: &HashMap<usize, Vec<&FieldOccurrence>>,
        crate_path: &syn::Path,
        base_idx: usize,
        len: Option<usize>,
    ) -> TokenStream {
        let take = len.map(|n| quote!(.take(#n)));
        let type_occ = field_occurrences
            .get(&field.index)
            .and_then(|occs| occs.iter().find(|o| matches!(o.option, FormatOption::Type)));

        if let Some(type_occ) = type_occ {
            // Has :type occurrence — zip type list with result names
            let var = &type_occ.var_name;
            quote! {
                __result_names.iter().skip(#base_idx) #take .zip(#var.iter()).enumerate().map(|(i, (name, ty_val))| {
                    #crate_path::ResultValue {
                        name: name.clone(),
                        ty: Some(ty_val.ty.clone()),
                        result_index: #base_idx + i,
                    }
                }).collect::<::std::vec::Vec<_>>()
            }
        } else {
            let ty = field
                .ssa_type()
                .map_or_else(|| quote!(None), |ty| quote!(Some(#ty)));
            quote! {
                __result_names.iter().enumerate().skip(#base_idx) #take .map(|(result_index, name)| {
                    #crate_path::ResultValue { name: name.clone(), ty: #ty, result_index }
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

        let list = |projection| {
            find_var(projection)
                .map(|v| quote! { #v })
                .unwrap_or_else(|| quote! { ::std::vec::Vec::new() })
        };
        // Validation requires the body or the ordered statements.
        let body = find_var(BodyProjection::Body)
            .or_else(|| find_var(BodyProjection::Statements))
            .expect("validation requires a body projection");
        match field.category() {
            FieldCategory::DiGraph => {
                let (ports, captures) =
                    (list(BodyProjection::Ports), list(BodyProjection::Captures));
                quote! {
                    #crate_path::DiGraph {
                        name: ::core::option::Option::None,
                        ports: #ports,
                        captures: #captures,
                        body: #body,
                    }
                }
            }
            FieldCategory::UnGraph => {
                let (ports, captures) =
                    (list(BodyProjection::Ports), list(BodyProjection::Captures));
                quote! {
                    #crate_path::UnGraph {
                        name: ::core::option::Option::None,
                        ports: #ports,
                        captures: #captures,
                        body: #body,
                    }
                }
            }
            FieldCategory::Block => {
                let arguments = list(BodyProjection::Args);
                // Block fields are Spanned<Block>.
                quote! {
                    #crate_path::Spanned {
                        value: #crate_path::Block {
                            label: ::core::option::Option::None,
                            arguments: #arguments,
                            body: #body,
                        },
                        span: #body.span,
                    }
                }
            }
            // The projection parses the whole braced CFG.
            FieldCategory::CFG => quote! { #body },
            _ => unreachable!("body projections only valid on body field types"),
        }
    }

    /// Reconstruct a `Signature` from its `{sig:inputs}` and `{sig:return}` projection variables.
    fn build_projected_signature_value(&self, occs: &[&FieldOccurrence]) -> TokenStream {
        use crate::format::SignatureProjection;
        let ir_path = &self.ir_path;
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

    /// The runtime token a format token matches. In the format string `{{`
    /// is `EscapedLBrace`, but input text lexes a literal `{` as `LBrace`;
    /// `[[` likewise stands for a literal `[`.
    fn runtime_token(&self, token: &kirin_lexer::Token<'_>) -> TokenStream {
        use kirin_lexer::Token as T;
        let crate_path = &self.crate_path;
        match token {
            T::EscapedLBrace => quote! { #crate_path::Token::LBrace },
            T::EscapedRBrace => quote! { #crate_path::Token::RBrace },
            T::EscapedLBracket => quote! { #crate_path::Token::LBracket },
            T::EscapedRBracket => quote! { #crate_path::Token::RBracket },
            other => quote! { #other },
        }
    }

    pub(super) fn token_parser(&self, tokens: &[kirin_lexer::Token<'_>]) -> TokenStream {
        let crate_path = &self.crate_path;
        let map_token = |tok: &kirin_lexer::Token<'_>| self.runtime_token(tok);

        match tokens {
            [] => quote! { #crate_path::chumsky::prelude::empty().ignored() },
            [token] => {
                let token = map_token(token);
                quote! { #crate_path::chumsky::prelude::just(#token) }
            }
            _ => {
                let tokens = tokens.iter().map(map_token);
                quote! { #crate_path::chumsky::prelude::just([#(#tokens),*]) }
            }
        }
    }
}

/// Whether `element` is a body projection, which captures its own braces:
/// the statements of a block or graph, the blocks of a CFG, or an ordered
/// graph.
fn opens_region(element: &FormatElement<'_>) -> bool {
    matches!(
        element,
        FormatElement::Field(
            _,
            FormatOption::Body(BodyProjection::Body | BodyProjection::Statements)
        )
    )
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
