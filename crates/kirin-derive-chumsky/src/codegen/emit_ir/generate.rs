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
        let (helper_impl_generics, ty_generics, _) = ast_generics.split_for_impl();
        let mut emit_generics = ast_generics.clone();
        let method_lt = (!shape.tokens).then(|| quote!('t,));
        let method_lang = (!shape.language).then(|| quote!(__Language,));
        if !shape.tokens {
            emit_generics.params.insert(0, syn::parse_quote!('t));
        }
        if !shape.language {
            emit_generics.params.push(syn::parse_quote!(__Language));
        }
        let (emit_ir_impl_generics, _, _) = emit_generics.split_for_impl();
        let (_, original_ty_generics, _) = ir_input.generics.split_for_impl();

        let emit_body = match &ir_input.data {
            kirin_derive_toolkit::ir::Data::Struct(s) => self.generate_struct_emit(
                ir_input,
                &s.0,
                original_name,
                &original_ty_generics,
                None,
            ),
            kirin_derive_toolkit::ir::Data::Enum(e) => {
                self.generate_enum_emit(ir_input, e, original_name, &original_ty_generics, ast_name)
            }
        };

        let ir_path = &self.ir_path;
        let bounds = &self.bounds;
        let lt_t: syn::Lifetime = syn::parse_quote!('t);
        let lang_emit_ir = quote! { __Language };
        let lang_output = if shape.language {
            quote!(<__Language as #crate_path::HasParser<'t>>::Output)
        } else {
            quote!(())
        };

        let erased = &shape.erased;
        // --- helper_impl: struct-level `impl FooAST { fn emit_with(...) }` ---
        let mut helper_impl_wc = syn::WhereClause {
            where_token: syn::token::Where::default(),
            predicates: syn::punctuated::Punctuated::new(),
        };
        if shape.language {
            helper_impl_wc
                .predicates
                .push(syn::parse_quote!(__Language: #crate_path::HasParser<'t> + 't));
        }
        if shape.tokens {
            if !shape.erases_ir_type {
                helper_impl_wc
                    .predicates
                    .push(bounds.ir_type_has_parser(&lt_t));
            }
            helper_impl_wc
                .predicates
                .extend(bounds.value_types_has_parser(&lt_t));
            helper_impl_wc
                .predicates
                .extend(bounds.wrappers_has_dialect_parser(&lt_t));
        }
        // --- helper: method-level where clause on `emit_with` ---
        let mut helper_wc =
            crate::codegen::init_where_clause(ir_input.generics.where_clause.as_ref(), None);
        // The AST drops bounds that name erased parameters. Naming the IR
        // type here requires all of them again.
        for param in ir_input.generics.type_params() {
            let (ident, bounds) = (&param.ident, &param.bounds);
            if !bounds.is_empty() {
                helper_wc
                    .predicates
                    .push(syn::parse_quote!(#ident: #bounds));
            }
        }
        helper_wc
            .predicates
            .push(syn::parse_quote! { __Language: #ir_path::Dialect });
        helper_wc
            .predicates
            .extend(bounds.dialect_type_bound(&lang_emit_ir));
        helper_wc.predicates.push(syn::parse_quote! {
            __EmitLanguageOutput: for<'ctx> Fn(
                &#lang_output,
                &mut #crate_path::EmitContext<'ctx, __Language>,
            ) -> ::core::result::Result<#ir_path::Statement, #crate_path::EmitError>
        });
        helper_wc
            .predicates
            .extend(bounds.emission(&lt_t, &lang_emit_ir));

        let helper = quote! {
            impl #helper_impl_generics #ast_name #ty_generics
            #helper_impl_wc
            {
                fn emit_with<#method_lt #(#erased,)* #method_lang __EmitLanguageOutput>(
                    &self,
                    ctx: &mut #crate_path::EmitContext<'_, __Language>,
                    emit_language_output: &__EmitLanguageOutput,
                ) -> ::core::result::Result<#original_name #original_ty_generics, #crate_path::EmitError>
                #helper_wc
                {
                    #emit_body
                }
            }

        };
        // When the same parsed data represents multiple dialects, only the
        // dialect's emission witness can unambiguously select the IR type.
        if !erased.is_empty() {
            return helper;
        }
        let mut emit_ir_wc =
            crate::codegen::init_where_clause(ir_input.generics.where_clause.as_ref(), None);
        emit_ir_wc.predicates.push(syn::parse_quote! {
            __Language: #ir_path::Dialect + From<#original_name #original_ty_generics>
        });
        emit_ir_wc
            .predicates
            .extend(bounds.dialect_type_bound(&lang_emit_ir));
        emit_ir_wc
            .predicates
            .extend(bounds.emission(&lt_t, &lang_emit_ir));
        let callback = if shape.language {
            emit_ir_wc
                .predicates
                .push(syn::parse_quote!(__Language:#crate_path::HasParserEmitIR<'t>));
            quote!(&<__Language as #crate_path::HasParserEmitIR<'t>>::emit_parsed)
        } else {
            quote!(&|_, _| unreachable!())
        };
        quote! {
            #helper
            #[automatically_derived]
            impl #emit_ir_impl_generics #crate_path::EmitIR<__Language> for #ast_name #ty_generics
            #emit_ir_wc {
                type Output=#ir_path::Statement;
                fn emit(&self,ctx:&mut #crate_path::EmitContext<'_,__Language>)->::core::result::Result<Self::Output,#crate_path::EmitError>{
                    let def=self.emit_with(ctx,#callback)?;
                    Ok(ctx.stage.statement().definition(def).new())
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
