use proc_macro2::TokenStream;
use quote::quote;

use kirin_derive_toolkit::ir::fields::{Collection, FieldCategory};

use crate::ChumskyLayout;
use crate::attribute::Attribute;

use crate::validation::{FieldOccurrence, validate_format};

use crate::codegen::{Syntax, format_for_statement};

use super::chain;

impl Syntax<'_> {
    /// Generates the `HasDialectParser` implementation.
    pub fn generate_parser(
        &self,
        ir_input: &kirin_derive_toolkit::ir::Input<ChumskyLayout>,
    ) -> TokenStream {
        let ast_name = syn::Ident::new(&format!("{}AST", ir_input.name), ir_input.name.span());
        let crate_path = &self.crate_path;

        let dialect_parser_impl =
            self.generate_dialect_parser_impl(ir_input, &ast_name, crate_path);
        let support = self.generate_support(ir_input);
        quote! {#dialect_parser_impl #support}
    }

    /// Wiring common to generated and handwritten recursive parsers.
    pub fn generate_support(
        &self,
        ir_input: &kirin_derive_toolkit::ir::Input<ChumskyLayout>,
    ) -> TokenStream {
        let ast_name = syn::Ident::new(&format!("{}AST", ir_input.name), ir_input.name.span());
        let crate_path = &self.crate_path;
        let has_parser_impl = self.generate_has_parser_impl(ir_input, &ast_name, crate_path);
        let parse_emit_impl = self.generate_parse_emit_impl(ir_input, crate_path);
        let dialect_emit_ir_impl = self.generate_has_dialect_emit_ir_impl(ir_input, crate_path);

        quote! {
            #has_parser_impl
            #parse_emit_impl
            #dialect_emit_ir_impl
        }
    }

    /// Generates the parser body for the dialect type.
    pub(super) fn generate_dialect_parser_body(
        &self,
        ir_input: &kirin_derive_toolkit::ir::Input<ChumskyLayout>,
        ast_name: &syn::Ident,
        crate_path: &syn::Path,
    ) -> TokenStream {
        match &ir_input.data {
            kirin_derive_toolkit::ir::Data::Struct(s) => {
                self.generate_struct_parser_body(ir_input, &s.0, ast_name, crate_path)
            }
            kirin_derive_toolkit::ir::Data::Enum(e) => {
                self.generate_enum_parser_body(ir_input, e, ast_name, crate_path)
            }
        }
    }

    fn generate_struct_parser_body(
        &self,
        ir_input: &kirin_derive_toolkit::ir::Input<ChumskyLayout>,
        stmt: &kirin_derive_toolkit::ir::Statement<ChumskyLayout>,
        ast_name: &syn::Ident,
        crate_path: &syn::Path,
    ) -> TokenStream {
        match self.build_statement_parser(ir_input, stmt, ast_name, None, crate_path) {
            Ok(body) => body,
            Err(err) => err.to_compile_error(),
        }
    }

    fn generate_enum_parser_body(
        &self,
        ir_input: &kirin_derive_toolkit::ir::Input<ChumskyLayout>,
        data: &kirin_derive_toolkit::ir::DataEnum<ChumskyLayout>,
        ast_name: &syn::Ident,
        crate_path: &syn::Path,
    ) -> TokenStream {
        let mut variant_parsers = Vec::new();
        for variant in &data.variants {
            let parser = self.build_statement_parser(
                ir_input,
                variant,
                ast_name,
                Some(&variant.name),
                crate_path,
            );
            match parser {
                Ok(p) => variant_parsers.push(p),
                Err(err) => variant_parsers.push(err.to_compile_error()),
            }
        }

        let variant_parsers = self.keyword_groups(data, variant_parsers);

        // A left fold of `.or()` nests one type per variant, eventually
        // overflowing rustc's layout query depth. Chumsky tries a choice
        // in order. Keep small groups static, and erase each larger enum's
        // groups separately to bound the types rustc has to monomorphize.
        const GROUP_SIZE: usize = 8;
        let choice = quote! { #crate_path::chumsky::prelude::choice };
        let group = |parsers: &[TokenStream]| match parsers {
            [] => quote! { #crate_path::chumsky::prelude::empty().map(|_: ()| unreachable!()) },
            [one] => one.clone(),
            _ => quote! { #choice((#(#parsers,)*)) },
        };
        let alternatives = |parsers: &[TokenStream]| {
            if parsers.len() <= GROUP_SIZE {
                group(parsers)
            } else {
                let groups = parsers.chunks(GROUP_SIZE).map(group);
                quote! { #choice([#(#groups.boxed(),)*]) }
            }
        };
        if let [first, rest @ ..] = variant_parsers.as_slice()
            && !rest.is_empty()
            && data.variants[0].wraps.is_some()
        {
            // A leading wrapper can handle an entire input on its own.
            // Keep it direct and defer the other dialects as a single choice.
            let tail = alternatives(rest);
            quote! {
                #choice((#first, #crate_path::deferred_choice(namespace, |namespace| #tail)))
            }
        } else {
            alternatives(&variant_parsers)
        }
    }

    fn build_statement_parser(
        &self,
        ir_input: &kirin_derive_toolkit::ir::Input<ChumskyLayout>,
        stmt: &kirin_derive_toolkit::ir::Statement<ChumskyLayout>,
        ast_name: &syn::Ident,
        variant: Option<&syn::Ident>,
        crate_path: &syn::Path,
    ) -> syn::Result<TokenStream> {
        if let Some(wrapper) = &stmt.wraps {
            return self
                .build_wrapper_parser(ir_input, stmt, ast_name, variant, wrapper, crate_path);
        }

        let syntax = &self.statements[&stmt.name];
        let format = syntax
            .format
            .as_ref()
            .ok_or_else(|| syn::Error::new(stmt.name.span(), "missing chumsky format attribute"))?;
        let collected = &syntax.fields;
        let occurrences = validate_format(stmt, format, collected)?.occurrences;
        let ir_type = &ir_input.attrs.ir_type;

        let chain::ParserChain {
            parser: parser_expr,
            pattern,
            optional_bindings,
        } = self.build_parser_chain(format, &occurrences, crate_path, ir_type);
        let return_type = self.shape.reference(&ir_input.generics, ast_name);

        let fixed = syntax.fixed_results;
        let optional_fields = optional_rebindings(&occurrences, crate_path);
        let rebindings = quote! { #optional_bindings #optional_fields };

        let constructor = self.ast_constructor(
            ast_name,
            variant,
            syntax,
            stmt.is_tuple_style(),
            &occurrences,
            crate_path,
        );
        if fixed > 0 || syntax.variadic {
            let names = if fixed == 0 {
                quote!(#crate_path::result_name_list().or_not().map(::core::option::Option::unwrap_or_default))
            } else if !syntax.variadic {
                quote!(#crate_path::result_name_list().filter(|names| names.len() == #fixed))
            } else {
                quote!(#crate_path::result_name_list().filter(|names| names.len() >= #fixed))
            };
            // Count the actual types after optional sections have been unpacked.
            if let Some(types) = occurrences.iter().find(|occ| {
                occ.field.category() == FieldCategory::Result
                    && occ.field.collection == Collection::Vec
                    && matches!(occ.option, crate::format::FormatOption::Type)
            }) {
                // Check presence before an omitted section becomes an empty Vec.
                let optional = types.in_optional;
                let types = &types.var_name;
                let ir_path = &self.ir_path;
                let (infer_message, infer) = if optional {
                    let message = quote! {
                        const __INFER: &str = "result types are required: the IR type does not set \
                                               `HasParser::INFER_RESULT_TYPES`";
                    };
                    (
                        message,
                        quote! {
                            if #types.is_none() && __result_names.len() > #fixed {
                                if !<#ir_type as #crate_path::HasParser<'t>>::INFER_RESULT_TYPES {
                                    return Err(#crate_path::chumsky::error::Rich::custom(extra.span(), __INFER));
                                }
                                Some(<#ir_type as #ir_path::Placeholder>::placeholder())
                            } else {
                                None
                            }
                        },
                    )
                } else {
                    (TokenStream::new(), quote!(None))
                };
                let infer_matches = if optional {
                    quote!(message == __ARITY || message == __INFER)
                } else {
                    quote!(message == __ARITY)
                };
                Ok(quote! {{
                    use #crate_path::Token;
                    // An arity mismatch (or omitted types the IR type cannot
                    // infer) is a parser failure, so `choice` still
                    // tries later variants sharing this keyword. It fails where
                    // the statement ends and merges with the alt errors there,
                    // which keep their own span; restore the statement span.
                    // `map_err_with_state` also sets earlier alternatives' alt
                    // error aside, so their attribute diagnostics survive.
                    const __ARITY: &str = "result names and result types have different lengths";
                    #infer_message
                    #names.then(#parser_expr).try_map_with(|(__result_names, #pattern), extra| {
                        #optional_bindings
                        let __inferred_type: ::core::option::Option<#ir_type> = #infer;
                        #optional_fields
                        if __inferred_type.is_none() && __result_names.len() != #fixed + #types.len() {
                            return Err(#crate_path::chumsky::error::Rich::custom(extra.span(), __ARITY));
                        }
                        Ok(#constructor)
                    }).map_err_with_state(|error, span, _| match error.reason() {
                        #crate_path::chumsky::error::RichReason::Custom(message) if #infer_matches => {
                            #crate_path::chumsky::error::Rich::custom(span, message.clone())
                        }
                        _ => error,
                    })
                }})
            } else {
                Ok(quote! {{
                    use #crate_path::Token;
                    #names.then(#parser_expr).map(|(__result_names, #pattern)| -> #return_type {
                        #rebindings
                        #constructor
                    })
                }})
            }
        } else {
            Ok(quote! {{
                use #crate_path::Token;
                #parser_expr.map(|#pattern| -> #return_type { #rebindings #constructor })
            }})
        }
    }

    fn build_wrapper_parser(
        &self,
        ir_input: &kirin_derive_toolkit::ir::Input<ChumskyLayout>,
        stmt: &kirin_derive_toolkit::ir::Statement<ChumskyLayout>,
        ast_name: &syn::Ident,
        variant: Option<&syn::Ident>,
        wrapper: &kirin_derive_toolkit::ir::fields::Wrapper,
        crate_path: &syn::Path,
    ) -> syn::Result<TokenStream> {
        let wrapped_ty = &wrapper.ty;
        let namespace_prefix = format_for_statement(ir_input, stmt);

        let constructor = match variant {
            Some(v) => quote! { #ast_name::#v },
            None => quote! { #ast_name },
        };

        let return_type = self.shape.reference(&ir_input.generics, ast_name);

        let namespace_expr = if let Some(ns) = namespace_prefix {
            quote! {
                {
                    let mut __ns: ::std::vec::Vec<&'static str> = namespace.to_vec();
                    __ns.push(#ns);
                    <#wrapped_ty as #crate_path::HasDialectParser<'t>>::namespaced_parser::<I>(&__ns)
                        .map(|inner| -> #return_type { #constructor(inner) })
                }
            }
        } else {
            quote! {
                <#wrapped_ty as #crate_path::HasDialectParser<'t>>::namespaced_parser::<I>(namespace)
                    .map(|inner| -> #return_type { #constructor(inner) })
            }
        };

        Ok(namespace_expr)
    }
}

/// Converts the optional parse of a whole section into the AST field values.
fn optional_rebindings(occurrences: &[FieldOccurrence<'_>], path: &syn::Path) -> TokenStream {
    let rebindings = occurrences.iter().filter(|occ| occ.in_optional).filter_map(|occ| {
        let var = &occ.var_name;
        if let Some(attribute) = Attribute::of(occ.field) {
            let adapter = attribute.adapter();
            let ty = attribute.ty;
            Some(quote! {
                let #var = #var.unwrap_or_else(<#adapter as #path::OptionalField<'t, #ty>>::absent);
            })
        } else if occ.field.collection == Collection::Vec {
            Some(quote! { let #var = #var.unwrap_or_default(); })
        } else {
            None
        }
    });
    quote! { #(#rebindings)* }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::parse_derive_input;
    use kirin_test_utils::rustfmt;

    /// Helper: parse DeriveInput, run parser codegen, rustfmt the output.
    fn generate_parser_code(input: syn::DeriveInput) -> String {
        let ir_input = parse_derive_input(&input).expect("Failed to parse derive input");
        let generator = Syntax::new(&ir_input).unwrap();
        let tokens = generator.generate_parser(&ir_input);
        rustfmt(tokens.to_string())
    }

    #[test]
    fn test_keyword_struct_parser() {
        let input: syn::DeriveInput = syn::parse_quote! {
            #[kirin(type = SimpleType)]
            #[chumsky(crate = kirin_chumsky, format = "$ret {value}")]
            struct Return {
                value: Value,
            }
        };
        insta::assert_snapshot!(generate_parser_code(input));
    }

    /// A struct whose only field is defaulted parses no fields, but its AST
    /// still has named fields, so the parser must build it with braces.
    #[test]
    fn test_struct_without_parsed_fields_parser() {
        let input: syn::DeriveInput = syn::parse_quote! {
            #[kirin(terminator, type = SimpleType)]
            #[chumsky(crate = kirin_chumsky, format = "$skip")]
            struct Skip {
                #[kirin(default)]
                marker: std::marker::PhantomData<SimpleType>,
            }
        };
        insta::assert_snapshot!(generate_parser_code(input));
    }

    #[test]
    fn test_keyword_enum_parser() {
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
        insta::assert_snapshot!(generate_parser_code(input));
    }

    /// An optional variadic result clause may be omitted when the IR type
    /// opts in, so the parser fills the types with its placeholder.
    #[test]
    fn test_optional_variadic_result_parser() {
        let input: syn::DeriveInput = syn::parse_quote! {
            #[kirin(type = SimpleType)]
            #[chumsky(crate = kirin_chumsky, format = "$many[ -> {results:type}]")]
            struct Many {
                results: Vec<ResultValue>,
            }
        };
        insta::assert_snapshot!(generate_parser_code(input));
    }

    /// A required variadic clause after a fixed result never infers types.
    #[test]
    fn test_required_variadic_result_parser() {
        let input: syn::DeriveInput = syn::parse_quote! {
            #[kirin(type = SimpleType)]
            #[chumsky(crate = kirin_chumsky, format = "$tail -> {tail:type}")]
            struct Tail {
                first: ResultValue,
                tail: Vec<ResultValue>,
            }
        };
        insta::assert_snapshot!(generate_parser_code(input));
    }

    #[test]
    fn test_wrapper_namespace_parser() {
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
        insta::assert_snapshot!(generate_parser_code(input));
    }
}
