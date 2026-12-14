use super::super::{
    attrs::{KirinFieldOptions, StatementOptions},
    fields::*,
    layout::Layout,
};
use darling::{FromDeriveInput, FromField, FromVariant};

/// A single IR operation — either a struct body or one enum variant.
///
/// Each statement has a name, parsed `#[kirin(...)]` options, and a list of
/// classified [`FieldInfo`] entries. If the variant uses `#[wraps]`, the
/// [`wraps`](Self::wraps) field contains the delegation target.
///
/// # Field Access
///
/// ```ignore
/// for field in stmt.arguments() {
///     // SSAValue fields
/// }
/// for field in stmt.results() {
///     // ResultValue fields
/// }
/// for field in stmt.values() {
///     // Plain Rust-type fields
/// }
/// ```
#[derive(Debug, Clone)]
pub struct Statement<L: Layout> {
    /// The struct or variant identifier.
    pub name: syn::Ident,
    /// Parsed `#[kirin(...)]` options for this statement.
    pub attrs: StatementOptions,
    /// Classified fields (arguments, results, values, etc.).
    pub fields: Vec<FieldInfo<L>>,
    /// The explicitly designated callable body, if this is a direct definition.
    pub callable_body: Option<FieldIndex>,
    /// Explicit module symbol field, independent of ordinary symbol attributes.
    pub module_symbol: Option<FieldIndex>,
    /// Delegation target if this variant uses `#[wraps]`.
    pub wraps: Option<Wrapper>,
    /// Layout-specific extra data computed per statement.
    pub extra: L::StatementExtra,
    /// Layout-specific extra attributes parsed from the variant.
    pub extra_attrs: L::ExtraStatementAttrs,
    /// Original unprocessed attributes.
    pub raw_attrs: Vec<syn::Attribute>,
}

impl<L: Layout> Statement<L> {
    /// Create a statement with the given metadata and no fields.
    pub fn new(
        name: syn::Ident,
        attrs: StatementOptions,
        extra: L::StatementExtra,
        extra_attrs: L::ExtraStatementAttrs,
        raw_attrs: Vec<syn::Attribute>,
    ) -> Self {
        Self {
            name,
            attrs,
            fields: Vec::new(),
            callable_body: None,
            module_symbol: None,
            wraps: None,
            extra,
            extra_attrs,
            raw_attrs,
        }
    }

    /// Parse a struct-shaped `DeriveInput` into a `Statement`, classifying all fields.
    pub fn from_derive_input(
        input: &syn::DeriveInput,
        ir_type: &syn::Path,
    ) -> darling::Result<Self> {
        let syn::Data::Struct(data) = &input.data else {
            return Err(
                darling::Error::custom("Kirin statements can only be derived for structs")
                    .with_span(input),
            );
        };
        let attrs = StatementOptions::from_derive_input(input)?;
        let extra = L::StatementExtra::from_derive_input(input)?;
        let extra_attrs = L::extra_statement_attrs_from_input(input)?;
        Statement::new(
            input.ident.clone(),
            attrs,
            extra,
            extra_attrs,
            input.attrs.clone(),
        )
        .update_fields(
            WrapperOptions::from_attrs(&input.attrs)?,
            &data.fields,
            ir_type,
        )
    }

    /// Parse an enum variant into a `Statement`, classifying all fields.
    ///
    /// `wraps` indicates whether the parent enum has a top-level `#[wraps]` attribute.
    pub fn from_variant(
        wraps: Option<WrapperOptions>,
        variant: &syn::Variant,
        ir_type: &syn::Path,
    ) -> darling::Result<Self> {
        let attrs = StatementOptions::from_variant(variant)?;
        let extra = L::StatementExtra::from_variant(variant)?;
        let extra_attrs = L::ExtraStatementAttrs::from_variant(variant)?;
        let variant_wraps = WrapperOptions::from_attrs(&variant.attrs)?;
        Statement::new(
            variant.ident.clone(),
            attrs,
            extra,
            extra_attrs,
            variant.attrs.clone(),
        )
        .update_fields(
            merge_wrapper_options(wraps, variant_wraps),
            &variant.fields,
            ir_type,
        )
    }

    fn update_fields(
        mut self,
        wraps: Option<WrapperOptions>,
        fields: &syn::Fields,
        ir_type: &syn::Path,
    ) -> darling::Result<Self> {
        let field_wraps = fields
            .iter()
            .map(|field| WrapperOptions::from_attrs(&field.attrs))
            .collect::<darling::Result<Vec<_>>>()?;

        let is_wrapper = wraps.is_some() || field_wraps.iter().any(Option::is_some);
        for (index, field) in fields.iter().enumerate() {
            let options = KirinFieldOptions::from_field(field)?;
            if options.module_symbol {
                if is_wrapper || self.module_symbol.is_some() {
                    return Err(darling::Error::custom("a direct definition may declare only one #[kirin(module_symbol)] name; wrappers delegate").with_span(field));
                }
                if !matches!(
                    Collection::from_type(&field.ty, "Symbol"),
                    Some(Collection::Single)
                ) {
                    return Err(darling::Error::custom(
                        "#[kirin(module_symbol)] requires a single Symbol field",
                    )
                    .with_span(field));
                }
                self.module_symbol = Some(FieldIndex::new(field.ident.clone(), index));
            }
            if !options.callable_body {
                continue;
            }
            if is_wrapper {
                return Err(darling::Error::custom(
                    "#[wraps] delegates callable-body discovery; mark the body on the wrapped definition",
                ).with_span(field));
            }
            if self.callable_body.is_some() {
                return Err(darling::Error::custom(
                    "at most one #[kirin(callable_body)] field is allowed per definition",
                )
                .with_span(field));
            }
            if !["Block", "CFG", "DiGraph", "UnGraph", "Body"]
                .iter()
                .any(|kind| {
                    matches!(
                        Collection::from_type(&field.ty, kind),
                        Some(Collection::Single)
                    )
                })
            {
                return Err(darling::Error::custom(
                    "#[kirin(callable_body)] requires a single Block, CFG, DiGraph, UnGraph, or Body field; Option and Vec are unsupported",
                ).with_span(field));
            }
            self.callable_body = Some(FieldIndex::new(field.ident.clone(), index));
        }

        let mut errors = darling::Error::accumulator();
        if is_wrapper {
            if fields.len() == 1 {
                let field = fields.iter().next().unwrap();
                let options = merge_wrapper_options(wraps, field_wraps.into_iter().next().unwrap())
                    .unwrap_or_default();
                self.wraps = Some(Wrapper::new_with_options(0, field, options));
            } else {
                for (i, (f, field_options)) in fields.iter().zip(field_wraps).enumerate() {
                    errors.handle_in(|| {
                        if let Some(field_options) = field_options {
                            let options = merge_wrapper_options(wraps.clone(), Some(field_options))
                                .unwrap_or_default();
                            self.wraps = Some(Wrapper::new_with_options(i, f, options));
                        } else {
                            self.fields.push(Self::parse_field(i, f, ir_type)?);
                        }
                        Ok(())
                    });
                }
            }

            if self.wraps.is_none() {
                errors.push(
                    darling::Error::custom("No field marked with #[wraps] attribute")
                        .with_span(fields),
                );
            }
            errors.finish()?;
            return Ok(self);
        }

        for (i, f) in fields.iter().enumerate() {
            errors.handle_in(|| {
                self.fields.push(Self::parse_field(i, f, ir_type)?);
                Ok(())
            });
        }
        errors.finish()?;
        Ok(self)
    }

    fn parse_field(
        index: usize,
        f: &syn::Field,
        ir_type: &syn::Path,
    ) -> darling::Result<FieldInfo<L>> {
        let kirin_opts = KirinFieldOptions::from_field(f)?;
        let extra = L::ExtraFieldAttrs::from_field(f)?;
        let ident = f.ident.clone();
        let ty = &f.ty;

        if let Some(collection) = Collection::from_type(ty, "SSAValue") {
            return Ok(FieldInfo {
                index,
                ident,
                collection,
                data: FieldData::Argument {
                    ssa_type: kirin_opts.ssa_ty,
                },
            });
        }

        if let Some(collection) = Collection::from_type(ty, "ResultValue") {
            let (ssa_type, is_auto_placeholder) = match kirin_opts.ssa_ty {
                Some(expr) => (expr, false),
                None => (syn::parse_quote!(#ir_type::placeholder()), true),
            };
            return Ok(FieldInfo {
                index,
                ident,
                collection,
                data: FieldData::Result {
                    ssa_type,
                    is_auto_placeholder,
                },
            });
        }

        if let Some(collection) = Collection::from_type(ty, "Block") {
            return Ok(FieldInfo {
                index,
                ident,
                collection,
                data: FieldData::Block,
            });
        }

        if let Some(collection) = Collection::from_type(ty, "Successor") {
            return Ok(FieldInfo {
                index,
                ident,
                collection,
                data: FieldData::Successor,
            });
        }

        if let Some(collection) = Collection::from_type(ty, "CFG") {
            return Ok(FieldInfo {
                index,
                ident,
                collection,
                data: FieldData::CFG,
            });
        }

        if let Some(collection) = Collection::from_type(ty, "DiGraph") {
            return Ok(FieldInfo {
                index,
                ident,
                collection,
                data: FieldData::DiGraph,
            });
        }

        if let Some(collection) = Collection::from_type(ty, "UnGraph") {
            return Ok(FieldInfo {
                index,
                ident,
                collection,
                data: FieldData::UnGraph,
            });
        }

        if let Some(collection) = Collection::from_type(ty, "Body") {
            if collection != Collection::Single {
                return Err(darling::Error::custom(
                    "a Body field must be a single Body; Option<Body> and Vec<Body> are unsupported",
                )
                .with_span(f));
            }
            return Ok(FieldInfo {
                index,
                ident,
                collection,
                data: FieldData::Body,
            });
        }

        if let Some(collection) = Collection::from_type(ty, "Signature") {
            return Ok(FieldInfo {
                index,
                ident,
                collection,
                data: FieldData::Signature,
            });
        }

        if let Some(collection) = Collection::from_type(ty, "Symbol") {
            return Ok(FieldInfo {
                index,
                ident,
                collection,
                data: FieldData::Symbol,
            });
        }

        Ok(FieldInfo {
            index,
            ident,
            collection: Collection::Single,
            data: FieldData::Value {
                ty: ty.clone(),
                default: kirin_opts.default,
                into: kirin_opts.into,
                extra,
            },
        })
    }
}

fn merge_wrapper_options(
    parent: Option<WrapperOptions>,
    child: Option<WrapperOptions>,
) -> Option<WrapperOptions> {
    match (parent, child) {
        (Some(mut parent), Some(child)) => {
            parent.extend(child);
            Some(parent)
        }
        (Some(parent), None) => Some(parent),
        (None, Some(child)) => Some(child),
        (None, None) => None,
    }
}
