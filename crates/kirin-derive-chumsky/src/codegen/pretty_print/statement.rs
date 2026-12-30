use indexmap::IndexMap;
use proc_macro2::TokenStream;
use quote::quote;

use crate::PrettyPrintLayout;
use kirin_derive_toolkit::ir::fields::{Collection, FieldCategory, FieldInfo};
use kirin_lexer::Token;

use crate::attribute::Attribute;
use crate::field_kind;
use crate::format::{BodyProjection, Format, FormatElement, FormatOption};

use crate::codegen::{MatchTarget, generate_enum_match};

use super::{GeneratePrettyPrint, literal_field::LiteralField};

fn build_field_map(
    collected: &[FieldInfo<PrettyPrintLayout>],
) -> IndexMap<String, (usize, &FieldInfo<PrettyPrintLayout>)> {
    let mut map = IndexMap::new();
    for (idx, field) in collected.iter().enumerate() {
        map.insert(field.index.to_string(), (idx, field));

        if let Some(ident) = &field.ident {
            map.insert(ident.to_string(), (idx, field));
        }
    }
    map
}

/// What precedes a run of literal tokens in the printed output.
#[derive(Clone, Copy)]
pub(in crate::codegen) enum Leading<'a, 'src> {
    /// Nothing, or a piece that never takes a space after it.
    Nothing,
    /// A field, keyword, context projection, or optional section.
    FieldLike,
    /// A field-like piece that cannot join a dot to form a number.
    NonNumeric,
    /// The last token of the previous literal run.
    Token(&'a Token<'src>),
}

/// What follows a run of literal tokens in the printed output.
#[derive(Clone, Copy)]
pub(in crate::codegen) enum Trailing {
    Nothing,
    FieldLike,
    NonNumeric,
}

/// Whether a space separates `next` from the token or field before it. No
/// space goes before `,`, `.`, `/`, an angle bracket, or a closing bracket;
/// after `.`, `/`, `<`, or an opening bracket; or before an opening bracket the
/// format attaches, as in `{source}[[{index}]]` or `{callee}({args})`. `//` and
/// `/*` stay apart because they would reparse as a comment. An attached
/// dimension separator stays compact, as in `array<2x?xi64>`.
fn space_before(
    previous: Option<&Token>,
    next: &Token,
    attached: bool,
    separate_numeric_dot: bool,
) -> bool {
    let separator = Token::Identifier("x");
    let compact_dimension = attached
        && previous.is_some_and(|previous| {
            *previous == separator
                || (matches!(previous, Token::Int(_) | Token::QuestionMark) && *next == separator)
        });
    if compact_dimension {
        return false;
    }
    let opening = |token: &Token| {
        matches!(
            token,
            Token::LParen | Token::LBracket | Token::EscapedLBracket
        )
    };
    let opens_comment =
        previous == Some(&Token::Slash) && matches!(next, Token::Slash | Token::Asterisk);
    let adjacent_dots =
        previous.is_some_and(|previous| is_dot_literal(previous) && is_dot_literal(next));
    opens_comment
        || adjacent_dots
        || separate_numeric_dot
        || (!matches!(
            next,
            Token::Comma
                | Token::Dot
                | Token::Slash
                | Token::LAngle
                | Token::RAngle
                | Token::RParen
                | Token::RBracket
                | Token::EscapedRBracket
        ) && !previous.is_some_and(|previous| {
            opening(previous) || matches!(previous, Token::LAngle | Token::Dot | Token::Slash)
        }) && !(attached && opening(next)))
}

fn is_numeric(token: &Token) -> bool {
    matches!(token, Token::Int(_) | Token::Float(_) | Token::Unsigned(_))
}

fn is_dot_literal(token: &Token) -> bool {
    matches!(token, Token::Dot | Token::DotDot | Token::Ellipsis)
}

fn is_brace(token: &Token) -> bool {
    matches!(
        token,
        Token::LBrace | Token::RBrace | Token::EscapedLBrace | Token::EscapedRBrace
    )
}

/// Renders literal format runs for statements and type enums.
pub(in crate::codegen) fn tokens_to_string_with_spacing(
    tokens: &[Token],
    attached: &[bool],
    leading: Leading<'_, '_>,
    trailing: Trailing,
) -> String {
    let dot_can_form_float = |index: usize| {
        let has_integer_before = match index.checked_sub(1) {
            Some(previous) => matches!(tokens[previous], Token::Int(_)),
            None => matches!(leading, Leading::FieldLike | Leading::Token(Token::Int(_))),
        };
        let has_digit_after = match tokens.get(index + 1) {
            Some(Token::Int(number) | Token::Float(number)) => !number.starts_with('-'),
            Some(Token::Unsigned(_)) => true,
            Some(_) => false,
            None => matches!(trailing, Trailing::FieldLike),
        };
        has_integer_before && has_digit_after
    };
    let mut result = String::new();

    if let Some(first) = tokens.first() {
        let needs_leading_space = match leading {
            Leading::Nothing => false,
            Leading::FieldLike | Leading::NonNumeric if matches!(first, Token::Dot) => {
                dot_can_form_float(0)
            }
            Leading::FieldLike | Leading::NonNumeric => {
                !matches!(first, Token::RBrace) && space_before(None, first, attached[0], false)
            }
            // Keep braces from adjacent runs together, as before.
            Leading::Token(previous) => {
                !is_brace(previous)
                    && !is_brace(first)
                    && space_before(
                        Some(previous),
                        first,
                        attached[0],
                        matches!(first, Token::Dot) && dot_can_form_float(0),
                    )
            }
        };
        if needs_leading_space {
            result.push(' ');
        }
    }

    for (i, token) in tokens.iter().enumerate() {
        if let Some(previous) = i.checked_sub(1) {
            let separate_dot = (matches!(token, Token::Dot) && dot_can_form_float(i))
                || (matches!(tokens[previous], Token::Dot) && dot_can_form_float(previous));
            if space_before(Some(&tokens[previous]), token, attached[i], separate_dot) {
                result.push(' ');
            }
        }
        match token {
            Token::StringLit(spelling) => result.push_str(spelling),
            Token::EscapedLBrace => result.push('{'),
            Token::EscapedRBrace => result.push('}'),
            Token::EscapedLBracket => result.push('['),
            Token::EscapedRBracket => result.push(']'),
            other => result.push_str(&other.to_string()),
        }
    }

    let needs_trailing_space = if matches!(tokens.last(), Some(Token::Dot)) {
        dot_can_form_float(tokens.len() - 1)
    } else {
        tokens_need_trailing_space(tokens)
    };
    if !matches!(trailing, Trailing::Nothing) && needs_trailing_space {
        result.push(' ');
    }

    result
}

fn tokens_need_trailing_space(tokens: &[Token]) -> bool {
    let [leading @ .., last] = tokens else {
        return false;
    };
    match last {
        Token::Dot => leading.last().is_none_or(is_numeric),
        Token::LBrace
        | Token::Slash
        | Token::LParen
        | Token::LBracket
        | Token::EscapedLBracket
        | Token::LAngle => false,
        _ => true,
    }
}

fn prints_non_numeric(
    element: Option<&FormatElement<'_>>,
    fields: &IndexMap<String, (usize, &FieldInfo<PrettyPrintLayout>)>,
) -> bool {
    let (name, option) = match element {
        Some(FormatElement::Keyword(_) | FormatElement::Context(_)) => return true,
        Some(FormatElement::Field(name, option)) => (name, option),
        _ => return false,
    };
    let Some((_, field)) = fields.get(*name) else {
        return false;
    };
    if field.category() == FieldCategory::Argument
        && field.collection == Collection::Single
        && matches!(option, FormatOption::Default | FormatOption::Name)
    {
        return true;
    }
    matches!(option, FormatOption::Default)
        && Attribute::of(field).is_some_and(|attribute| {
            attribute.with.is_none()
                && matches!(
                    LiteralField::of(
                        LiteralField::option_item(attribute.ty).unwrap_or(attribute.ty)
                    ),
                    Some(LiteralField::String)
                )
        })
}

impl GeneratePrettyPrint {
    pub(super) fn generate_pretty_print(
        &self,
        ir_input: &kirin_derive_toolkit::ir::Input<PrettyPrintLayout>,
    ) -> TokenStream {
        let dialect_name = &ir_input.name;
        let (_, ty_generics, where_clause) = ir_input.generics.split_for_impl();
        let prettyless_path = &self.prettyless_path;
        let ir_path = Self::ir_path(ir_input);

        // A variant wrapping a bare type parameter `L` only has the impls its
        // bounds promise, so printing it requires `L: PrettyPrint`.
        let mut where_clause = where_clause.cloned();
        if let kirin_derive_toolkit::ir::Data::Enum(e) = &ir_input.data {
            for wrapper in e.variants.iter().filter_map(|v| v.wraps.as_ref()) {
                if wrapper.wraps_bare_type_param(&ir_input.generics) {
                    let ty = &wrapper.ty;
                    where_clause
                        .get_or_insert_with(|| syn::parse_quote!(where))
                        .predicates
                        .push(syn::parse_quote! { #ty: #prettyless_path::PrettyPrint });
                }
            }
        }

        let print_body = match &ir_input.data {
            kirin_derive_toolkit::ir::Data::Struct(s) => {
                self.generate_struct_print(ir_input, &s.0, dialect_name, None)
            }
            kirin_derive_toolkit::ir::Data::Enum(e) => {
                self.generate_enum_print(ir_input, e, dialect_name)
            }
        };

        let (impl_generics, _, _) = ir_input.generics.split_for_impl();

        // Generate prints_result_names override for new-format dialects
        let prints_result_names = self.generate_prints_result_names(ir_input);

        quote! {
            #[automatically_derived]
            impl #impl_generics #prettyless_path::PrettyPrint
                for #dialect_name #ty_generics
            #where_clause
            {
                fn namespaced_pretty_print<'a, __L: #ir_path::Dialect + #prettyless_path::PrettyPrint>(
                    &self,
                    doc: &'a #prettyless_path::Document<'a, __L>,
                    namespace: &[&str],
                ) -> #prettyless_path::ArenaDoc<'a>
                where
                    __L::Type: ::core::fmt::Display,
                {
                    use #prettyless_path::DocAllocator;
                    #print_body
                }

                #prints_result_names
            }
        }
    }

    pub(super) fn generate_wrapper_struct_pretty_print(
        &self,
        ir_input: &kirin_derive_toolkit::ir::Input<PrettyPrintLayout>,
        wrapper: &kirin_derive_toolkit::ir::fields::Wrapper,
    ) -> TokenStream {
        let dialect_name = &ir_input.name;
        let wrapped_ty = &wrapper.ty;
        let field = match &wrapper.field.ident {
            Some(name) => syn::Member::Named(name.clone()),
            None => syn::Member::Unnamed(syn::Index::from(wrapper.field.index)),
        };
        let inner = wrapper.borrow(quote!(&self.#field));
        let prettyless_path = &self.prettyless_path;
        let ir_path = Self::ir_path(ir_input);

        let (_, ty_generics, where_clause) = ir_input.generics.split_for_impl();
        let (impl_generics, _, _) = ir_input.generics.split_for_impl();

        let wrapped_bound: syn::WherePredicate =
            syn::parse_quote! { #wrapped_ty: #prettyless_path::PrettyPrint };

        let final_where = match where_clause {
            Some(wc) => {
                let mut combined = wc.clone();
                combined.predicates.push(wrapped_bound);
                quote! { #combined }
            }
            None => {
                quote! { where #wrapped_bound }
            }
        };

        quote! {
            #[automatically_derived]
            impl #impl_generics #prettyless_path::PrettyPrint
                for #dialect_name #ty_generics
            #final_where
            {
                fn namespaced_pretty_print<'a, __L: #ir_path::Dialect + #prettyless_path::PrettyPrint>(
                    &self,
                    doc: &'a #prettyless_path::Document<'a, __L>,
                    namespace: &[&str],
                ) -> #prettyless_path::ArenaDoc<'a>
                where
                    __L::Type: ::core::fmt::Display,
                {
                    <#wrapped_ty as #prettyless_path::PrettyPrint>::namespaced_pretty_print(
                        #inner, doc, namespace,
                    )
                }

                fn prints_result_names(&self) -> bool {
                    <#wrapped_ty as #prettyless_path::PrettyPrint>::prints_result_names(#inner)
                }
            }
        }
    }

    fn generate_struct_print(
        &self,
        ir_input: &kirin_derive_toolkit::ir::Input<PrettyPrintLayout>,
        stmt: &kirin_derive_toolkit::ir::Statement<PrettyPrintLayout>,
        dialect_name: &syn::Ident,
        variant_name: Option<&syn::Ident>,
    ) -> TokenStream {
        let (pattern, print_expr) =
            self.build_print_components(ir_input, stmt, dialect_name, variant_name);

        quote! {
            let #pattern = self;
            #print_expr
        }
    }

    fn build_print_components(
        &self,
        ir_input: &kirin_derive_toolkit::ir::Input<PrettyPrintLayout>,
        stmt: &kirin_derive_toolkit::ir::Statement<PrettyPrintLayout>,
        dialect_name: &syn::Ident,
        variant_name: Option<&syn::Ident>,
    ) -> (TokenStream, TokenStream) {
        let format_str = crate::codegen::format_for_statement(ir_input, stmt)
            .expect("Statement must have format string");

        let format = Format::parse(format_str, None).expect("Format string should be valid");

        let collected = stmt.collect_fields();
        let field_map = build_field_map(&collected);
        let bindings = stmt.field_bindings("f");
        let fields = &bindings.field_idents;

        let ir_path = Self::ir_path(ir_input);
        // Validate that ir_path is available if any DiGraph/UnGraph field uses body projections.
        crate::validation::validate_ir_path_for_body_projections(
            &format,
            &collected,
            Some(&ir_path),
            stmt.name.span(),
        )
        .expect("ir_path validation failed");
        let print_expr = self.generate_format_print(
            format.elements(),
            &field_map,
            fields,
            &ir_path,
            Leading::Nothing,
        );

        let pattern = if bindings.is_empty() {
            match variant_name {
                Some(v) if bindings.is_tuple => quote! { #dialect_name::#v },
                Some(v) => quote! { #dialect_name::#v {} },
                None if bindings.is_tuple => quote! { #dialect_name },
                None => quote! { #dialect_name {} },
            }
        } else if bindings.is_tuple {
            match variant_name {
                Some(v) => quote! { #dialect_name::#v(#(#fields),*) },
                None => quote! { #dialect_name(#(#fields),*) },
            }
        } else {
            let orig_fields = &bindings.original_field_names;
            let pat: Vec<_> = orig_fields
                .iter()
                .zip(fields)
                .map(|(f, b)| quote! { #f: #b })
                .collect();
            match variant_name {
                Some(v) => quote! { #dialect_name::#v { #(#pat),* } },
                None => quote! { #dialect_name { #(#pat),* } },
            }
        };

        (pattern, print_expr)
    }

    fn generate_enum_print(
        &self,
        ir_input: &kirin_derive_toolkit::ir::Input<PrettyPrintLayout>,
        data: &kirin_derive_toolkit::ir::DataEnum<PrettyPrintLayout>,
        dialect_name: &syn::Ident,
    ) -> TokenStream {
        let prettyless_path = &self.prettyless_path;
        generate_enum_match(
            dialect_name,
            data,
            |_name, wrapper, stmt| {
                let ty = &wrapper.ty;
                let inner = wrapper.borrow(quote!(inner));
                let printer = quote!(<#ty as #prettyless_path::PrettyPrint>);
                let namespace_prefix = crate::codegen::format_for_statement(ir_input, stmt);
                if let Some(ns) = namespace_prefix {
                    quote! {
                        {
                            let mut __ns: ::std::vec::Vec<&str> = namespace.to_vec();
                            __ns.push(#ns);
                            #printer::namespaced_pretty_print(#inner, doc, &__ns)
                        }
                    }
                } else {
                    quote! {
                        #printer::namespaced_pretty_print(#inner, doc, namespace)
                    }
                }
            },
            |name, variant| self.generate_variant_print(ir_input, variant, dialect_name, name),
            MatchTarget::Ir,
        )
    }

    fn generate_variant_print(
        &self,
        ir_input: &kirin_derive_toolkit::ir::Input<PrettyPrintLayout>,
        variant: &kirin_derive_toolkit::ir::Statement<PrettyPrintLayout>,
        dialect_name: &syn::Ident,
        variant_name: &syn::Ident,
    ) -> TokenStream {
        let (pattern, print_expr) =
            self.build_print_components(ir_input, variant, dialect_name, Some(variant_name));

        quote! {
            #pattern => {
                #print_expr
            }
        }
    }

    fn generate_format_print(
        &self,
        elements: &[FormatElement<'_>],
        field_map: &IndexMap<String, (usize, &FieldInfo<PrettyPrintLayout>)>,
        field_vars: &[syn::Ident],
        ir_path: &syn::Path,
        leading_before_first: Leading<'_, '_>,
    ) -> TokenStream {
        let prettyless_path = &self.prettyless_path;

        let mut parts: Vec<TokenStream> = Vec::new();

        let mut block_start = None;
        for (i, elem) in elements.iter().enumerate() {
            let previous = i.checked_sub(1).map(|index| &elements[index]);
            let prev_is_field_like = match previous {
                Some(
                    FormatElement::Token { .. }
                    | FormatElement::Field(_, FormatOption::Body(BodyProjection::Statements)),
                ) => false,
                Some(_) => true,
                None => !matches!(leading_before_first, Leading::Nothing),
            };
            // An optional section adds its own spacing when printed.
            let next_is_field_like = matches!(
                elements.get(i + 1),
                Some(
                    FormatElement::Field(_, _)
                        | FormatElement::Keyword(_)
                        | FormatElement::Context(_)
                )
            );

            let before_yields = matches!(
                elements.get(i + 1),
                Some(FormatElement::Field(
                    _,
                    FormatOption::Body(BodyProjection::Yields)
                ))
            );
            match elem {
                FormatElement::Token { tokens, attached } => {
                    if tokens.as_slice() == [Token::EscapedLBrace]
                        && matches!(
                            elements.get(i + 1),
                            Some(FormatElement::Field(
                                _,
                                FormatOption::Body(BodyProjection::Statements)
                            ))
                        )
                    {
                        parts.push(quote! {doc.text(" ")});
                        block_start = Some(parts.len());
                        continue;
                    }
                    if tokens.as_slice() == [Token::EscapedRBrace]
                        && let Some(start) = block_start.take()
                    {
                        let inner = parts.split_off(start);
                        parts.push(quote! { doc.print_ordered_block(doc.nil() #(+ #inner)*) });
                        continue;
                    }
                    if matches!(previous,Some(FormatElement::Token { tokens: t, .. }) if t.as_slice()==[Token::EscapedRBrace])
                        && matches!(tokens.first(), Some(Token::Identifier(_)))
                    {
                        parts.push(quote! {doc.space()});
                    }
                    // An attached opening bracket stays on what precedes it, so
                    // a call like {callee}({args}) differs from a separate
                    // parenthesized argument list like {tag} ({args}).
                    let leading = match previous {
                        Some(FormatElement::Token {
                            tokens: previous, ..
                        }) => previous.last().map_or(Leading::Nothing, Leading::Token),
                        Some(FormatElement::Context(_))
                            if tokens.first() == Some(&Token::LParen) =>
                        {
                            Leading::Nothing
                        }
                        None => leading_before_first,
                        _ if prints_non_numeric(previous, field_map) => Leading::NonNumeric,
                        _ if prev_is_field_like => Leading::FieldLike,
                        _ => Leading::Nothing,
                    };
                    let trailing = if !next_is_field_like || before_yields {
                        Trailing::Nothing
                    } else if prints_non_numeric(elements.get(i + 1), field_map) {
                        Trailing::NonNumeric
                    } else {
                        Trailing::FieldLike
                    };
                    let text = tokens_to_string_with_spacing(tokens, attached, leading, trailing);
                    parts.push(quote! { doc.text(#text) });
                }
                FormatElement::Keyword(name) => {
                    let keyword_expr = quote!(doc.print_keyword(namespace, #name));
                    // Add spacing like fields do
                    if prev_is_field_like {
                        parts.push(quote! { doc.text(" ") });
                    }

                    parts.push(keyword_expr);
                }
                FormatElement::Field(name, opt) => {
                    let name_str = name.to_string();
                    if let Some((idx, field)) = field_map.get(&name_str) {
                        let var = &field_vars[*idx];
                        let var_ref = quote! { #var };

                        let print_expr = field_kind::print_expr(
                            field,
                            prettyless_path,
                            &var_ref,
                            opt,
                            Some(ir_path),
                        );

                        if prev_is_field_like
                            && !matches!(opt, FormatOption::Body(BodyProjection::Yields))
                        {
                            // An empty list prints nothing, so it leaves no
                            // trailing space either.
                            let list = field.collection
                                == kirin_derive_toolkit::ir::fields::Collection::Vec
                                && matches!(opt, FormatOption::Default);
                            parts.push(if list {
                                quote! { (if #var_ref.is_empty() { doc.nil() } else { doc.text(" ") }) }
                            } else {
                                quote! { doc.text(" ") }
                            });
                        }

                        parts.push(print_expr);
                    }
                }
                FormatElement::Context(proj) => {
                    if prev_is_field_like {
                        parts.push(quote! { doc.text(" ") });
                    }
                    match proj {
                        crate::format::ContextProjection::Name => {
                            parts.push(quote! { doc.print_function_name() });
                        }
                    }
                }
                FormatElement::Optional(inner_elements) => {
                    let inner_print = self.generate_optional_section_print(
                        inner_elements,
                        field_map,
                        field_vars,
                        ir_path,
                        previous,
                        &elements[i + 1..],
                    );
                    if let Some(inner_print) = inner_print {
                        parts.push(inner_print);
                    }
                }
            }
        }

        if parts.is_empty() {
            quote! { doc.nil() }
        } else {
            let first = &parts[0];
            let rest = &parts[1..];
            quote! {
                #first #(+ #rest)*
            }
        }
    }

    /// An optional section is printed when any of its fields is present, so a
    /// later field's data survives an empty earlier field.
    fn optional_section_condition(
        &self,
        inner_elements: &[FormatElement<'_>],
        field_map: &IndexMap<String, (usize, &FieldInfo<PrettyPrintLayout>)>,
        field_vars: &[syn::Ident],
    ) -> Option<TokenStream> {
        use kirin_derive_toolkit::ir::fields::Collection;

        let mut seen = std::collections::HashSet::new();
        inner_elements
            .iter()
            .filter_map(|e| match e {
                FormatElement::Field(name, _) => field_map.get(&name.to_string()),
                _ => None,
            })
            .filter(|(idx, _)| seen.insert(*idx))
            .map(|(idx, field)| {
                let var = &field_vars[*idx];
                if let Some(attribute) = Attribute::of(field) {
                    let ty = attribute.ty;
                    let adapter = attribute.adapter();
                    let path = &self.prettyless_path;
                    return quote! { <#adapter as #path::OptionalPrintField<#ty>>::is_present(#var) };
                }
                // The IR supplies the presence of structural fields.
                match field.collection {
                    Collection::Option => quote! { #var.is_some() },
                    Collection::Vec => quote! { !#var.is_empty() },
                    Collection::Single => quote! { true }, // shouldn't happen after validation
                }
            })
            .reduce(|any, present| quote! { #any || #present })
    }

    fn generate_optional_section_print(
        &self,
        inner_elements: &[FormatElement<'_>],
        field_map: &IndexMap<String, (usize, &FieldInfo<PrettyPrintLayout>)>,
        field_vars: &[syn::Ident],
        ir_path: &syn::Path,
        previous: Option<&FormatElement<'_>>,
        following: &[FormatElement<'_>],
    ) -> Option<TokenStream> {
        let condition = self.optional_section_condition(inner_elements, field_map, field_vars)?;
        let starts_with_dot = matches!(inner_elements.first(),
            Some(FormatElement::Token { tokens, .. }) if matches!(tokens.first(), Some(Token::Dot))
        );
        let leading = match previous {
            Some(FormatElement::Token { tokens, .. }) if starts_with_dot => {
                tokens.last().map_or(Leading::Nothing, Leading::Token)
            }
            Some(FormatElement::Token { tokens, .. }) if tokens_need_trailing_space(tokens) => {
                Leading::FieldLike
            }
            Some(FormatElement::Token { .. }) | None => Leading::Nothing,
            _ if prints_non_numeric(previous, field_map) => Leading::NonNumeric,
            _ => Leading::FieldLike,
        };
        let starts_with_closing_brace = |element: Option<&FormatElement<'_>>| {
            matches!(
                element,
                Some(FormatElement::Token { tokens, .. }) if matches!(tokens.first(), Some(Token::RBrace))
            )
        };
        let previous_is_closing_brace = matches!(
            previous,
            Some(FormatElement::Token { tokens, .. })
                if matches!(tokens.last(), Some(Token::RBrace | Token::EscapedRBrace))
        );

        let inner_print =
            self.generate_format_print(inner_elements, field_map, field_vars, ir_path, leading);
        // Keep consecutive braces separate because the lexer recognizes `}}` as one token.
        let inner_print = if starts_with_closing_brace(inner_elements.first())
            && (previous_is_closing_brace
                || previous.is_some_and(|element| !matches!(element, FormatElement::Token { .. })))
        {
            quote! { doc.text(" ") + #inner_print }
        } else {
            inner_print
        };
        // Omitting every section between two literal braces still needs a separator.
        let mut absent_print = quote! { doc.nil() };
        if previous_is_closing_brace
            && let Some(next_required) = following
                .iter()
                .position(|element| !matches!(element, FormatElement::Optional(_)))
            && starts_with_closing_brace(following.get(next_required))
        {
            absent_print = quote! { doc.text(" ") };
            let later_sections_print = following[..next_required]
                .iter()
                .filter_map(|element| match element {
                    FormatElement::Optional(inner) => {
                        self.optional_section_condition(inner, field_map, field_vars)
                    }
                    _ => None,
                })
                .reduce(|any, condition| quote! { #any || #condition });
            if let Some(later_sections_print) = later_sections_print {
                absent_print = quote! {
                    (if #later_sections_print { doc.nil() } else { #absent_print })
                };
            }
        }

        Some(quote! {
            (if #condition {
                #inner_print
            } else {
                #absent_print
            })
        })
    }

    /// Generates the `prints_result_names` method override for the PrettyPrint impl.
    ///
    /// All dialects now use new-format mode where result names are printed by the
    /// statement-level printer. For wrapper types, we delegate to the inner type.
    fn generate_prints_result_names(
        &self,
        ir_input: &kirin_derive_toolkit::ir::Input<PrettyPrintLayout>,
    ) -> TokenStream {
        use kirin_derive_toolkit::ir::VariantRef;
        let prettyless_path = &self.prettyless_path;

        match &ir_input.data {
            // Wrapper structs take the dedicated printer path before this method.
            kirin_derive_toolkit::ir::Data::Struct(_) => {
                quote! { fn prints_result_names(&self) -> bool { false } }
            }
            kirin_derive_toolkit::ir::Data::Enum(e) => {
                let has_wrappers = e
                    .iter_variants()
                    .any(|v| matches!(v, VariantRef::Wrapper { .. }));

                if !has_wrappers {
                    // All regular variants use new-format
                    quote! { fn prints_result_names(&self) -> bool { false } }
                } else {
                    // Generate per-variant dispatch for wrapper variants
                    let dialect_name = &ir_input.name;
                    let arms: Vec<_> = e
                        .iter_variants()
                        .map(|variant| match variant {
                            VariantRef::Wrapper { name, wrapper, .. } => {
                                let fields = wrapper.single_field(quote!(inner));
                                let ty = &wrapper.ty;
                                let inner = wrapper.borrow(quote!(inner));
                                quote! {
                                    #dialect_name::#name #fields => {
                                        <#ty as #prettyless_path::PrettyPrint>::prints_result_names(#inner)
                                    }
                                }
                            }
                            VariantRef::Regular { name, .. } => {
                                quote! {
                                    #dialect_name::#name { .. } => { false }
                                }
                            }
                        })
                        .collect();

                    let wildcard = if e.has_hidden_variants {
                        quote! { _ => false }
                    } else {
                        quote! {}
                    };

                    quote! {
                        fn prints_result_names(&self) -> bool {
                            match self {
                                #(#arms)*
                                #wildcard
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::parse_pretty_derive_input;
    use kirin_test_utils::rustfmt;

    /// Helper: parse DeriveInput, run pretty-print codegen, rustfmt the output.
    fn generate_pretty_print_code(input: syn::DeriveInput) -> String {
        let ir_input = parse_pretty_derive_input(&input).expect("Failed to parse derive input");
        let generator = GeneratePrettyPrint::new(&ir_input);
        let tokens = generator.generate(&ir_input);
        rustfmt(tokens.to_string())
    }

    #[test]
    fn test_keyword_struct_pretty_print() {
        let input: syn::DeriveInput = syn::parse_quote! {
            #[kirin(type = SimpleType)]
            #[chumsky(format = "$ret {value}")]
            struct Return {
                value: Value,
            }
        };
        insta::assert_snapshot!(generate_pretty_print_code(input));
    }

    #[test]
    fn test_keyword_enum_pretty_print() {
        let input: syn::DeriveInput = syn::parse_quote! {
            #[kirin(type = SimpleType)]
            enum ArithOps {
                #[chumsky(format = "$add {lhs}, {rhs} -> {result:type}")]
                Add {
                    result: ResultValue,
                    lhs: Value,
                    rhs: Value,
                },
                #[chumsky(format = "$sub {lhs}, {rhs} -> {result:type}")]
                Sub {
                    result: ResultValue,
                    lhs: Value,
                    rhs: Value,
                },
            }
        };
        insta::assert_snapshot!(generate_pretty_print_code(input));
    }

    #[test]
    fn test_wrapper_namespace_pretty_print() {
        let input: syn::DeriveInput = syn::parse_quote! {
            #[kirin(type = SimpleType)]
            enum MyLanguage {
                #[wraps]
                #[chumsky(format = "arith")]
                Arith(ArithOps),
                #[wraps]
                Cf(CfOps),
            }
        };
        insta::assert_snapshot!(generate_pretty_print_code(input));
    }

    /// Literal brackets keep the format's spacing: a space between `]]` and
    /// `->`, none before `,` or inside the brackets, and none before an opening
    /// bracket or parenthesis that the format attaches.
    #[test]
    fn test_bracket_spacing_pretty_print() {
        let input: syn::DeriveInput = syn::parse_quote! {
            #[kirin(type = SimpleType)]
            enum ArrayOps {
                #[chumsky(format = "$from_elements [[{elements}]] -> {ty}")]
                FromElements {
                    elements: Vec<SSAValue>,
                    result: ResultValue,
                    ty: SimpleType,
                },
                #[chumsky(format = "$set {source}[[{indices}]], {value} -> {result:type}")]
                Set {
                    source: SSAValue,
                    indices: Vec<SSAValue>,
                    value: SSAValue,
                    result: ResultValue,
                },
                #[chumsky(format = "$reshape {source}[ shape({extents})] -> {ty}")]
                Reshape {
                    source: SSAValue,
                    extents: Vec<SSAValue>,
                    result: ResultValue,
                    ty: SimpleType,
                },
            }
        };
        insta::assert_snapshot!(generate_pretty_print_code(input));
    }
}
