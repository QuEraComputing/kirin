use proc_macro2::TokenStream;
use quote::quote;

use crate::ChumskyLayout;

use crate::codegen::Syntax;

impl Syntax<'_> {
    /// Generates the `EmitIR` implementation.
    pub fn generate_emit(
        &self,
        ir_input: &kirin_derive_toolkit::ir::Input<ChumskyLayout>,
    ) -> TokenStream {
        if let kirin_derive_toolkit::ir::Data::Struct(data) = &ir_input.data
            && data.0.wraps.is_some()
        {
            return TokenStream::new();
        }

        let ast_name = syn::Ident::new(&format!("{}AST", ir_input.name), ir_input.name.span());
        self.generate_emit_impl(ir_input, &ast_name, &self.crate_path)
    }

    pub(in crate::codegen) fn generate_emit_impl(
        &self,
        ir_input: &kirin_derive_toolkit::ir::Input<ChumskyLayout>,
        ast_name: &syn::Ident,
        crate_path: &syn::Path,
    ) -> TokenStream {
        let original_name = &ir_input.name;
        let shape = &self.shape;
        let ast_generics = shape.generics(&ir_input.generics);
        let (impl_generics, ty_generics, _) = ast_generics.split_for_impl();
        let method_lt = (!shape.tokens).then(|| quote!('t,));
        let (_, original_ty_generics, _) = ir_input.generics.split_for_impl();

        let (open_body, emit_body) = match &ir_input.data {
            kirin_derive_toolkit::ir::Data::Struct(s) => (
                self.generate_struct_open_body(&s.0),
                self.generate_struct_emit(
                    ir_input,
                    &s.0,
                    original_name,
                    &original_ty_generics,
                    None,
                ),
            ),
            kirin_derive_toolkit::ir::Data::Enum(e) => (
                self.generate_enum_open_body(e, ast_name),
                self.generate_enum_emit(
                    ir_input,
                    e,
                    original_name,
                    &original_ty_generics,
                    ast_name,
                ),
            ),
        };

        let ir_path = &self.ir_path;
        let bounds = &self.bounds;
        let lt_t: syn::Lifetime = syn::parse_quote!('t);
        let language = quote! { __Language };

        // The AST's own field types need only parser bounds.
        let mut impl_wc = syn::WhereClause {
            where_token: syn::token::Where::default(),
            predicates: syn::punctuated::Punctuated::new(),
        };
        if shape.tokens {
            if !shape.erases_ir_type {
                impl_wc.predicates.push(bounds.ir_type_has_parser(&lt_t));
            }
            impl_wc
                .predicates
                .extend(bounds.value_types_has_parser(&lt_t));
            impl_wc
                .predicates
                .extend(bounds.wrappers_has_dialect_parser(&lt_t));
        }
        // Emission names the IR type, which needs every original bound,
        // including those the AST drops for erased parameters.
        let mut method_wc =
            crate::codegen::init_where_clause(ir_input.generics.where_clause.as_ref(), None);
        for param in ir_input.generics.type_params() {
            let (ident, param_bounds) = (&param.ident, &param.bounds);
            if !param_bounds.is_empty() {
                method_wc
                    .predicates
                    .push(syn::parse_quote!(#ident: #param_bounds));
            }
        }
        method_wc
            .predicates
            .push(syn::parse_quote! { #language: #ir_path::Dialect });
        method_wc
            .predicates
            .extend(bounds.dialect_type_bound(&language));
        method_wc
            .predicates
            .extend(bounds.emission(&lt_t, &language));
        let erased = &shape.erased;
        // A body header never stores an erased parameter, or the AST would
        // keep it, so opening bodies needs none of their bounds.
        let erased_generics: syn::Generics = {
            let idents = erased.iter().map(|param| &param.ident);
            syn::parse_quote!(<#(#idents),*>)
        };
        let mut open_wc = method_wc.clone();
        open_wc.predicates = open_wc
            .predicates
            .into_iter()
            .filter(|predicate| {
                !crate::attribute::uses_generics(quote!(#predicate), &erased_generics)
            })
            .collect();

        quote! {
            impl #impl_generics #ast_name #ty_generics
            #impl_wc
            {
                /// Emit the header of the `index`-th body, if there is one.
                #[allow(unused_variables)]
                fn open_body<#method_lt #language>(
                    &self,
                    index: usize,
                    ctx: &mut #crate_path::EmitContext<'_, #language>,
                ) -> ::core::result::Result<
                    ::core::option::Option<#crate_path::OpenBody<#language>>,
                    #crate_path::EmitError,
                >
                #open_wc
                {
                    #open_body
                }

                /// Build the statement from its operands and finished bodies.
                #[allow(unused_variables)]
                fn emit_with<#method_lt #(#erased,)* #language>(
                    &self,
                    ctx: &mut #crate_path::EmitContext<'_, #language>,
                    bodies: &mut #crate_path::Bodies,
                ) -> ::core::result::Result<#original_name #original_ty_generics, #crate_path::EmitError>
                #method_wc
                {
                    #emit_body
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::parse_derive_input;
    use kirin_test_utils::rustfmt;

    fn generate_emit_ir_code(input: syn::DeriveInput) -> String {
        let ir_input = parse_derive_input(&input).expect("Failed to parse derive input");
        let generator = Syntax::new(&ir_input).unwrap();
        let tokens = generator.generate_emit(&ir_input);
        rustfmt(tokens.to_string())
    }

    #[test]
    fn named_field_emission_is_stable_across_declaration_orders() {
        let result_first = generate_emit_ir_code(syn::parse_quote! {
            #[kirin(type=SimpleType)]
            #[chumsky(isolated)]
            struct Test { output:ResultValue,right:DiGraph,input:SSAValue,left:DiGraph,limit:u32 }
        });
        let result_last = generate_emit_ir_code(syn::parse_quote! {
            #[kirin(type=SimpleType)]
            #[chumsky(isolated)]
            struct Test { limit:u32,left:DiGraph,right:DiGraph,input:SSAValue,output:ResultValue }
        });
        let calls = |code: &str| {
            code.lines()
                .filter_map(|line| {
                    line.trim()
                        .strip_prefix("let f_")?
                        .split_once("_ir =")
                        .map(|(name, _)| name.to_owned())
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            calls(&result_first),
            ["input", "limit", "left", "right", "output"]
        );
        assert_eq!(calls(&result_first), calls(&result_last));
    }

    #[test]
    fn test_emit_ir_struct() {
        let input: syn::DeriveInput = syn::parse_quote! {
            #[kirin(type = SimpleType)]
            #[chumsky(crate = kirin_chumsky, format = "$add {lhs}, {rhs} -> {result:type}")]
            struct Add {
                result: ResultValue,
                lhs: Value,
                rhs: Value,
            }
        };
        insta::assert_snapshot!(generate_emit_ir_code(input));
    }

    #[test]
    fn test_emit_ir_enum() {
        let input: syn::DeriveInput = syn::parse_quote! {
            #[kirin(type = SimpleType)]
            enum ArithOps {
                #[chumsky(format = "$add {lhs}, {rhs} -> {result:type}")]
                Add {
                    result: ResultValue,
                    lhs: Value,
                    rhs: Value,
                },
                #[chumsky(format = "$neg {operand} -> {result:type}")]
                Neg {
                    result: ResultValue,
                    operand: Value,
                },
            }
        };
        insta::assert_snapshot!(generate_emit_ir_code(input));
    }
}
