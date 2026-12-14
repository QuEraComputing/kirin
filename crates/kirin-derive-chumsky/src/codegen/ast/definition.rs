use proc_macro2::TokenStream;
use quote::quote;

use crate::ChumskyLayout;
use crate::field_kind;

use crate::codegen::Syntax;

impl Syntax<'_> {
    pub(super) fn generate_ast_definition(
        &self,
        ir_input: &kirin_derive_toolkit::ir::Input<ChumskyLayout>,
        ast_name: &syn::Ident,
    ) -> TokenStream {
        let shape = &self.shape;
        let mut declaration = shape.generics(&ir_input.generics);
        // An erased parameter cannot appear in the default host type.
        if shape.language && shape.erased.is_empty() {
            let name = &ir_input.name;
            let (_, args, _) = ir_input.generics.split_for_impl();
            let host = declaration.type_params_mut().last().unwrap();
            host.eq_token = Some(Default::default());
            host.default = Some(syn::parse_quote!(#name #args));
        }

        let crate_path = &self.crate_path;
        let has_parser_bounds = self.attribute_bounds(ir_input);

        let has_dialect_parser_bounds = self
            .bounds
            .wrappers_has_dialect_parser(&syn::parse_quote!('t));
        let base_bounds = if shape.language {
            quote! {
                __Language: #crate_path::HasParser<'t> + 't,
            }
        } else {
            quote!()
        };
        // Parser outputs carry these bounds. Standard derives would also
        // require them on the host language and attribute parser types.
        let derive = if declaration.type_params().next().is_some() {
            quote! {
                #[#crate_path::__derive_where::derive_where(crate = #crate_path::__derive_where)]
                #[derive_where(Clone, Debug, PartialEq)]
            }
        } else {
            quote!(#[derive(Clone, Debug, PartialEq)])
        };
        let bounds = quote! {
            where
                #base_bounds
                #(#has_parser_bounds,)*
                #(#has_dialect_parser_bounds,)*
        };
        match &ir_input.data {
            kirin_derive_toolkit::ir::Data::Struct(data) => {
                let fields = self.generate_struct_fields(&data.0, true);
                let is_tuple = data.0.is_tuple_style();
                let body = if is_tuple {
                    quote!((#fields) #bounds;)
                } else {
                    quote!(#bounds {#fields})
                };
                quote! {
                    #derive
                    pub struct #ast_name #declaration #body
                }
            }
            kirin_derive_toolkit::ir::Data::Enum(data) => {
                let variants = self.generate_enum_variants(data);

                quote! {
                    #derive
                    #[doc(hidden)]
                    pub enum #ast_name #declaration #bounds {
                        #variants
                    }
                }
            }
        }
    }

    pub(super) fn generate_struct_fields(
        &self,
        stmt: &kirin_derive_toolkit::ir::Statement<ChumskyLayout>,
        with_pub: bool,
    ) -> TokenStream {
        let is_tuple = stmt.is_tuple_style();

        let mut filtered: Vec<_> = self.statements[&stmt.name].ast_fields();

        if is_tuple {
            filtered.sort_by_key(|f| f.index);
        }

        let mut fields = Vec::new();

        for field in &filtered {
            let ty = field.collection.wrap_type(field_kind::ast_type(
                field,
                &self.crate_path,
                &self.ir_type,
            ));
            if let Some(ident) = &field.ident {
                if with_pub {
                    fields.push(quote! { pub #ident: #ty });
                } else {
                    fields.push(quote! { #ident: #ty });
                }
            } else if with_pub {
                fields.push(quote! { pub #ty });
            } else {
                fields.push(quote! { #ty });
            }
        }

        if is_tuple {
            quote! { #(#fields),* }
        } else {
            quote! { #(#fields,)* }
        }
    }

    pub(super) fn generate_enum_variants(
        &self,
        data: &kirin_derive_toolkit::ir::DataEnum<ChumskyLayout>,
    ) -> TokenStream {
        use kirin_derive_toolkit::ir::VariantRef;
        let crate_path = &self.crate_path;

        let variants: Vec<TokenStream> = data
            .iter_variants()
            .map(|variant| match variant {
                VariantRef::Wrapper { name, wrapper, .. } => {
                    let wrapped_ty = &wrapper.ty;
                    quote! {
                        #name(<#wrapped_ty as #crate_path::HasDialectParser<'t>>::Output<__Language>)
                    }
                }
                VariantRef::Regular { name, stmt } => {
                    let fields = self.generate_struct_fields(stmt, false);
                    let is_tuple = stmt.is_tuple_style();

                    if is_tuple {
                        quote! { #name(#fields) }
                    } else {
                        quote! { #name { #fields } }
                    }
                }
            })
            .collect();

        quote! { #(#variants,)* }
    }
}
