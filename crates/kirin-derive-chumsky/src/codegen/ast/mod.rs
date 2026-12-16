//! Code generation for AST types corresponding to dialect definitions.

mod definition;
mod regions;

use proc_macro2::TokenStream;
use quote::{ToTokens, quote};

use crate::ChumskyLayout;

use crate::attribute::uses_generics;
use crate::codegen::Syntax;

impl Syntax<'_> {
    /// Generates the AST type definition with derive(Clone, Debug, PartialEq).
    pub fn generate_ast(
        &self,
        ir_input: &kirin_derive_toolkit::ir::Input<ChumskyLayout>,
    ) -> TokenStream {
        // For wrapper structs, don't generate any AST type.
        if let kirin_derive_toolkit::ir::Data::Struct(data) = &ir_input.data
            && data.0.wraps.is_some()
        {
            return TokenStream::new();
        }

        let ast_name = syn::Ident::new(&format!("{}AST", ir_input.name), ir_input.name.span());

        let definition = self.generate_ast_definition(ir_input, &ast_name);
        let regions = self.generate_regions_impl(ir_input, &ast_name);
        quote! { #definition #regions }
    }

    fn attribute_bounds(
        &self,
        input: &kirin_derive_toolkit::ir::Input<ChumskyLayout>,
    ) -> Vec<TokenStream> {
        let path = &self.crate_path;
        let lt = syn::parse_quote!('t);
        let mut bounds: Vec<_> = self
            .bounds
            .value_types_has_parser(&lt)
            .into_iter()
            .map(|predicate| quote!(#predicate))
            .collect();
        let ir_type = &self.ir_type;
        if !self.shape.erases_ir_type
            && uses_generics(
                ir_type.to_token_stream(),
                &self.shape.parsed(&input.generics),
            )
            && self.shape.tokens
        {
            bounds.push(quote! { #ir_type: #path::HasParser<'t> + 't });
        }
        bounds
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::parse_derive_input;
    use kirin_test_utils::rustfmt;

    fn generate_ast_code(input: syn::DeriveInput) -> String {
        let ir_input = parse_derive_input(&input).expect("Failed to parse derive input");
        let generator = Syntax::new(&ir_input).unwrap();
        let tokens = generator.generate_ast(&ir_input);
        rustfmt(tokens.to_string())
    }

    #[test]
    fn test_ast_struct_definition() {
        let input: syn::DeriveInput = syn::parse_quote! {
            #[kirin(type = SimpleType)]
            #[chumsky(crate = kirin_chumsky, format = "$add {lhs}, {rhs} -> {result:type}")]
            struct Add {
                result: ResultValue,
                lhs: Value,
                rhs: Value,
            }
        };
        insta::assert_snapshot!(generate_ast_code(input));
    }

    #[test]
    fn test_ast_bounds_for_composite_ir_type() {
        let input: syn::DeriveInput = syn::parse_quote! {
            #[kirin(type = MyType::<T>)]
            #[chumsky(crate = kirin_chumsky, format = "$make {result:type}")]
            struct Make<T> {
                result: ResultValue,
            }
        };
        let input = parse_derive_input(&input).unwrap();
        let bounds = Syntax::new(&input).unwrap().attribute_bounds(&input);
        let expected = quote! { MyType::<T>: kirin_chumsky::HasParser<'t> + 't };
        assert!(
            bounds
                .iter()
                .any(|bound| bound.to_string() == expected.to_string())
        );
    }

    #[test]
    fn test_ast_enum_definition() {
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
        insta::assert_snapshot!(generate_ast_code(input));
    }

    #[test]
    fn test_ast_wrapper_enum_definition() {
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
        insta::assert_snapshot!(generate_ast_code(input));
    }
}
