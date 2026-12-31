use super::index::FieldIndex;
use proc_macro2::TokenStream;
use quote::quote;

/// Metadata for a `#[wraps]` delegation field.
///
/// When an enum variant has `#[wraps]`, it delegates to an inner type
/// (usually another dialect's statement). The wrapper tracks which field
/// holds the inner type, the delegated type, and how the field stores it.
///
/// The field may store the dialect inline (`Statement(Inner)`) or behind explicit
/// `Box` layers (`Statement(Box<Inner>)`). [`Wrapper::ty`] is always the delegated
/// type (`Inner`), the type delegating traits are implemented on, while
/// [`Wrapper::field_ty`] is the field's type as declared. Generated code
/// converts between the two with [`Wrapper::store`], [`Wrapper::project`],
/// [`Wrapper::borrow`] and [`Wrapper::borrow_mut`]; it must not rely on deref
/// coercion, and must not use `ty` as the type of the field itself.
///
/// `Box` is recognized by spelling: `Box<T>`, `std::boxed::Box<T>` and
/// `alloc::boxed::Box<T>`, with or without a leading `::`. Type aliases and
/// other paths are opaque and delegate to the declared type unchanged.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Wrapper {
    /// Position and name of the wrapped field.
    pub field: FieldIndex,
    /// The delegated type: the declared field type without its `Box` layers.
    pub ty: syn::Type,
    /// The field's type as declared, including any `Box` layers.
    pub field_ty: syn::Type,
    /// The `Box` path of each layer as written (without generic arguments),
    /// outermost first. Construction reuses it, so `alloc::boxed::Box` works
    /// in `no_std` crates.
    boxes: Vec<syn::Path>,
    /// Extra source types that should lift/project through this wrapped type.
    pub lift_project_from: Vec<syn::Path>,
}

/// Parsed options from a `#[wraps(...)]` attribute.
#[derive(Debug, Clone, Default)]
pub struct WrapperOptions {
    pub lift_project_from: Vec<syn::Path>,
}

impl WrapperOptions {
    pub fn from_attrs(attrs: &[syn::Attribute]) -> darling::Result<Option<Self>> {
        let mut combined: Option<Self> = None;

        for attr in attrs.iter().filter(|attr| attr.path().is_ident("wraps")) {
            let options = Self::from_attr(attr)?;
            match &mut combined {
                Some(existing) => existing.extend(options),
                None => combined = Some(options),
            }
        }

        Ok(combined)
    }

    pub fn extend(&mut self, other: Self) {
        self.lift_project_from.extend(other.lift_project_from);
    }

    fn from_attr(attr: &syn::Attribute) -> darling::Result<Self> {
        match &attr.meta {
            syn::Meta::Path(_) => Ok(Self::default()),
            syn::Meta::List(_) => {
                let mut options = Self::default();
                attr.parse_nested_meta(|meta| {
                    if meta.path.is_ident("lift_project_from") {
                        let content;
                        syn::parenthesized!(content in meta.input);
                        let paths =
                            syn::punctuated::Punctuated::<syn::Path, syn::Token![,]>::parse_terminated(
                                &content,
                            )?;
                        options.lift_project_from.extend(paths);
                        Ok(())
                    } else {
                        Err(meta.error("unsupported #[wraps] option"))
                    }
                })
                .map_err(darling::Error::from)?;
                Ok(options)
            }
            syn::Meta::NameValue(_) => Err(darling::Error::custom(
                "expected #[wraps] or #[wraps(lift_project_from(...))]",
            )
            .with_span(attr)),
        }
    }
}

impl Wrapper {
    /// Create a wrapper from a field's position and `syn::Field` definition.
    pub fn new(index: usize, f: &syn::Field) -> Self {
        Self::new_with_options(index, f, WrapperOptions::default())
    }

    pub fn new_with_options(index: usize, f: &syn::Field, options: WrapperOptions) -> Self {
        let mut ty = &f.ty;
        let mut boxes = Vec::new();
        while let Some((path, inner)) = Self::boxed_inner(ty) {
            boxes.push(path);
            ty = inner;
        }
        Self {
            field: FieldIndex::new(f.ident.clone(), index),
            ty: ty.clone(),
            field_ty: f.ty.clone(),
            boxes,
            lift_project_from: options.lift_project_from,
        }
    }

    // Recognize the prelude spelling and explicit standard paths only. Aliases
    // and unrelated paths like my_crate::Box keep their usual trait semantics.
    // Returns the `Box` path without generic arguments and the boxed type.
    fn boxed_inner(ty: &syn::Type) -> Option<(syn::Path, &syn::Type)> {
        let syn::Type::Path(syn::TypePath { qself: None, path }) = ty else {
            return None;
        };
        let mut segments = path.segments.iter();
        let last = segments.next_back()?;
        if last.ident != "Box" {
            return None;
        }
        match (segments.next(), segments.next(), segments.next()) {
            (None, None, None) if path.leading_colon.is_none() => {}
            (Some(root), Some(module), None)
                if (root.ident == "std" || root.ident == "alloc") && module.ident == "boxed" => {}
            _ => return None,
        }
        let syn::PathArguments::AngleBracketed(args) = &last.arguments else {
            return None;
        };
        let inner = match args.args.first()? {
            syn::GenericArgument::Type(inner) if args.args.len() == 1 => inner,
            _ => return None,
        };
        let mut box_path = path.clone();
        if let Some(segment) = box_path.segments.last_mut() {
            segment.arguments = syn::PathArguments::None;
        }
        Some((box_path, inner))
    }

    /// Number of explicit `Box` layers between the field and the delegated type.
    pub fn box_depth(&self) -> usize {
        self.boxes.len()
    }

    /// Move a delegated value (`ty`) into the declared storage (`field_ty`).
    pub fn store(&self, value: TokenStream) -> TokenStream {
        self.boxes
            .iter()
            .rev()
            .fold(value, |expr, path| quote!(#path::new(#expr)))
    }

    /// Move the delegated value (`ty`) out of an owned field (`field_ty`).
    pub fn project(&self, value: TokenStream) -> TokenStream {
        self.boxes.iter().fold(value, |expr, _| quote!(*#expr))
    }

    /// Turn a shared borrow of the field (`&field_ty`) into `&ty`.
    pub fn borrow(&self, binding: TokenStream) -> TokenStream {
        self.reborrow(binding, quote!(&))
    }

    /// Turn a mutable borrow of the field (`&mut field_ty`) into `&mut ty`.
    pub fn borrow_mut(&self, binding: TokenStream) -> TokenStream {
        self.reborrow(binding, quote!(&mut))
    }

    fn reborrow(&self, binding: TokenStream, borrow: TokenStream) -> TokenStream {
        if self.boxes.is_empty() {
            return binding;
        }
        // One dereference for the borrow, then one per `Box` layer.
        let derefs = (0..=self.boxes.len()).map(|_| quote!(*));
        quote!(#borrow #(#derefs)* (#binding))
    }

    /// Field syntax for a pure, single-field wrapper pattern or constructor.
    pub fn single_field(&self, value: TokenStream) -> TokenStream {
        match &self.field.ident {
            Some(name) => quote!({ #name: #value }),
            None => quote!((#value)),
        }
    }

    /// For enum Lang<L: Dialect> { Statement(L), ... }, this function identifies
    /// variants like `Statement(L)` where the wrapped type is a bare type param.
    ///
    /// The derive treats such a variant specially, for two reasons:
    /// - In the generated impls, `L` is only known to implement what its
    ///   bounds say (`Dialect` and its supertraits), so delegating another
    ///   trait to it, such as `HasSignature`, needs a `where` clause.
    /// - `L` may be any type, including a sibling variant's wrapped type
    ///   (`L = VariantTy<T>` makes `VariantTy<L::Type>` equal `L`), so `From<L>`
    ///   would overlap with that sibling's `From`. For this case, we skip
    ///   generating a `From` impl.
    pub fn wraps_bare_type_param(&self, generics: &syn::Generics) -> bool {
        let syn::Type::Path(type_path) = &self.ty else {
            return false;
        };
        type_path.qself.is_none()
            && type_path
                .path
                .get_ident()
                .is_some_and(|ident| generics.type_params().any(|param| param.ident == *ident))
    }

    /// The `Wraps` impls of `name` for this wrapper, the `variant`th variant
    /// of an enum or a `#[wraps]` struct (variant 0): `Wraps<Inner, At<..>>`
    /// for the wrapped type, and `Wraps<Stmt, Via<.., R>>` for each `Stmt`
    /// the wrapped type holds by `R`. Both convert through
    /// `From<Inner> for name`, so they are emitted next to that impl.
    pub fn wraps_impls(
        &self,
        name: &syn::Ident,
        generics: &syn::Generics,
        variant: usize,
        crate_path: &syn::Path,
    ) -> TokenStream {
        let (_, ty_generics, _) = generics.split_for_impl();
        let inner = &self.ty;
        Self::route_impls(
            &quote! { #name #ty_generics },
            &quote! { #inner },
            &quote! { <Self as ::core::convert::From<#inner>>::from },
            generics,
            variant,
            crate_path,
        )
    }

    /// The `Wraps` impls of `holder` for `inner`, which the `variant`th variant
    /// of an enum or a `#[wraps]` struct (variant 0) holds: `Wraps<inner, At<..>>`,
    /// and `Wraps<T, Via<.., R>>` for each `T` that `inner` holds by `R`. Both
    /// build `holder` by calling `build`, a function from `inner` to `holder`.
    /// `generics`, with its where clause, are those of `holder`.
    pub fn route_impls(
        holder: &TokenStream,
        inner: &TokenStream,
        build: &TokenStream,
        generics: &syn::Generics,
        variant: usize,
        crate_path: &syn::Path,
    ) -> TokenStream {
        let (impl_generics, _, where_clause) = generics.split_for_impl();
        let inner_wraps = quote! { #crate_path::embed::Wraps<__KirinStmt, __KirinRoute> };

        let mut generics = generics.clone();
        generics.params.push(syn::parse_quote!(__KirinStmt));
        generics.params.push(syn::parse_quote!(__KirinRoute));
        generics
            .make_where_clause()
            .predicates
            .push(syn::parse_quote!(#inner: #inner_wraps));
        let (deep_impl_generics, _, deep_where_clause) = generics.split_for_impl();

        quote! {
            #[automatically_derived]
            impl #impl_generics #crate_path::embed::Wraps<#inner, #crate_path::embed::At<#variant>>
                for #holder #where_clause
            {
                fn wrap(stmt: #inner) -> Self {
                    #build(stmt)
                }
            }
            #[automatically_derived]
            impl #deep_impl_generics #crate_path::embed::Wraps<__KirinStmt, #crate_path::embed::Via<#variant, __KirinRoute>>
                for #holder #deep_where_clause
            {
                fn wrap(stmt: __KirinStmt) -> Self {
                    #build(<#inner as #inner_wraps>::wrap(stmt))
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Wrapper;
    use quote::quote;
    use syn::parse_quote;

    #[test]
    fn only_recognize_standard_box_spellings() {
        let nested = Wrapper::new(0, &parse_quote!(stmt: Box<::alloc::boxed::Box<Dialect>>));
        assert_eq!(nested.box_depth(), 2);
        assert_eq!(nested.ty, parse_quote!(Dialect));
        assert_eq!(
            nested.field_ty,
            parse_quote!(Box<::alloc::boxed::Box<Dialect>>)
        );

        for field in [
            parse_quote!(stmt: custom::Box<Dialect>),
            parse_quote!(stmt: BoxAlias<Dialect>),
            parse_quote!(stmt: Box<Dialect, MyAllocator>),
        ] {
            let wrapper = Wrapper::new(0, &field);
            assert_eq!(wrapper.box_depth(), 0);
            assert_eq!(wrapper.ty, field.ty);
            assert_eq!(wrapper.field_ty, field.ty);
        }
    }

    #[test]
    fn conversions_use_the_declared_box_paths() {
        let nested = Wrapper::new(0, &parse_quote!(stmt: Box<::alloc::boxed::Box<Dialect>>));
        let expected = quote!(Box::new(::alloc::boxed::Box::new(value)));
        assert_eq!(
            nested.store(quote!(value)).to_string(),
            expected.to_string()
        );
        assert_eq!(
            nested.project(quote!(x)).to_string(),
            quote!(**x).to_string()
        );
        assert_eq!(
            nested.borrow(quote!(x)).to_string(),
            quote!(&***(x)).to_string()
        );
        assert_eq!(
            nested.borrow_mut(quote!(x)).to_string(),
            quote!(&mut ***(x)).to_string()
        );

        let inline = Wrapper::new(0, &parse_quote!(stmt: Dialect));
        assert_eq!(inline.store(quote!(value)).to_string(), "value");
        assert_eq!(inline.borrow(quote!(x)).to_string(), "x");
    }
}
