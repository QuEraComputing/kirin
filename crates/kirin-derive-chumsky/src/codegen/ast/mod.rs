//! Code generation for AST types corresponding to dialect definitions.

mod definition;
mod trait_impls;
mod wrapper;

use proc_macro2::TokenStream;
use quote::{ToTokens, quote};

use crate::ChumskyLayout;

use crate::attribute::{AttributeBound, uses_generics};
use crate::codegen::GeneratorConfig;

/// Generator for AST type definitions.
pub struct GenerateAST {
    pub(in crate::codegen) config: GeneratorConfig,
}

impl GenerateAST {
    /// Creates a new generator.
    pub fn new(ir_input: &kirin_derive_toolkit::ir::Input<ChumskyLayout>) -> Self {
        Self {
            config: GeneratorConfig::new(ir_input),
        }
    }

    /// Generates the AST type definition with derive(Clone, Debug, PartialEq).
    pub fn generate(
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

        let ast_def = self.generate_ast_definition(ir_input, &ast_name);
        let ast_self = self.generate_ast_self_wrapper(ir_input, &ast_name);

        quote! {
            #ast_def
            #ast_self
        }
    }

    fn attribute_bounds(
        &self,
        input: &kirin_derive_toolkit::ir::Input<ChumskyLayout>,
    ) -> Vec<TokenStream> {
        let path = &self.config.crate_path;
        let lt = syn::parse_quote!('t);
        let mut bounds: Vec<_> = AttributeBound::collect(input)
            .iter()
            .filter_map(|field| field.parse(path, &lt))
            .map(|predicate| quote!(#predicate))
            .collect();
        let ir_type = &self.config.ir_type;
        if uses_generics(ir_type.to_token_stream(), &input.generics) {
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
        let generator = GenerateAST::new(&ir_input);
        let tokens = generator.generate(&ir_input);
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
        let bounds = GenerateAST::new(&input).attribute_bounds(&input);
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
