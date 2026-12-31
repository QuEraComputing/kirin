use darling::{Error, FromDeriveInput, FromField, FromMeta, FromVariant};

/// Raw darling-parsed options for struct inputs.
#[derive(Debug, Clone, FromDeriveInput)]
#[darling(attributes(kirin), supports(struct_any))]
pub struct KirinStructOptions {
    #[darling(rename = "crate")]
    pub crate_path: Option<syn::Path>,
    #[darling(rename = "type")]
    pub ir_type: syn::Path,
    pub signatures: Option<syn::Path>,
    #[darling(default)]
    pub resources: darling::util::PathList,
    pub format: Option<String>,
    #[darling(rename = "builders")]
    pub builder: Option<BuilderOptions>,
    #[darling(default)]
    pub constant: bool,
    #[darling(default)]
    pub pure: bool,
    #[darling(default)]
    pub speculatable: bool,
    #[darling(default)]
    pub terminator: bool,
    #[darling(default)]
    pub edge: bool,
    #[darling(default)]
    pub branch_statement: bool,
    #[darling(default)]
    pub yields_into_results: bool,
    #[darling(default)]
    pub no_statement_equivalence: bool,
}

/// Raw darling-parsed options for enum inputs.
#[derive(Debug, Clone, FromDeriveInput)]
#[darling(attributes(kirin), supports(enum_any))]
pub struct KirinEnumOptions {
    #[darling(rename = "crate")]
    pub crate_path: Option<syn::Path>,
    #[darling(rename = "type")]
    pub ir_type: syn::Path,
    pub signatures: Option<syn::Path>,
    #[darling(default)]
    pub resources: darling::util::PathList,
    #[darling(rename = "builders")]
    pub builder: Option<BuilderOptions>,
    #[darling(default)]
    pub constant: bool,
    #[darling(default)]
    pub pure: bool,
    #[darling(default)]
    pub speculatable: bool,
    #[darling(default)]
    pub terminator: bool,
    #[darling(default)]
    pub edge: bool,
    #[darling(default)]
    pub branch_statement: bool,
    #[darling(default)]
    pub yields_into_results: bool,
    #[darling(default)]
    pub no_statement_equivalence: bool,
}

/// Per-variant/statement options from `#[kirin(...)]`.
#[derive(Debug, Clone, FromVariant)]
#[darling(attributes(kirin))]
pub struct StatementOptions {
    pub format: Option<String>,
    #[darling(rename = "builders")]
    pub builder: Option<BuilderOptions>,
    #[darling(default)]
    pub constant: bool,
    #[darling(default)]
    pub pure: bool,
    #[darling(default)]
    pub speculatable: bool,
    #[darling(default)]
    pub terminator: bool,
    #[darling(default)]
    pub edge: bool,
}

/// Field-level options from `#[kirin(...)]` on fields.
#[derive(Debug, Clone, FromField)]
#[darling(attributes(kirin))]
pub struct KirinFieldOptions {
    /// Marks the field that supplies the name this statement binds in its module.
    #[darling(default)]
    pub module_symbol: bool,
    #[darling(default)]
    pub callable_body: bool,
    #[darling(default)]
    pub into: bool,
    pub default: Option<DefaultValue>,
    /// SSA type expression. On a `ResultValue` it sets the result's type; on an
    /// `SSAValue` the generated builder asserts the operand has this type.
    /// Fields named in the expression are moved, so a non-`Copy` field must
    /// be written as `field.clone()`.
    #[darling(rename = "type")]
    pub ssa_ty: Option<syn::Expr>,
}

/// Default value for a field: `Default::default()` or a custom expression.
#[derive(Debug, Clone)]
pub enum DefaultValue {
    Default,
    Expr(syn::Expr),
}

impl DefaultValue {
    /// Convert to a `syn::Expr` suitable for code generation.
    ///
    /// `Default` produces `::core::default::Default::default()`.
    pub fn to_expr(&self) -> syn::Expr {
        match self {
            DefaultValue::Default => syn::parse_quote!(::core::default::Default::default()),
            DefaultValue::Expr(expr) => expr.clone(),
        }
    }
}

impl FromMeta for DefaultValue {
    fn from_word() -> darling::Result<Self> {
        Ok(DefaultValue::Default)
    }

    fn from_expr(expr: &syn::Expr) -> darling::Result<Self> {
        Ok(DefaultValue::Expr(expr.clone()))
    }
}

/// Builder function configuration: enabled (default name) or named.
#[derive(Debug, Clone)]
pub enum BuilderOptions {
    Enabled,
    Named(syn::Ident),
}

impl FromMeta for BuilderOptions {
    fn from_word() -> darling::Result<Self> {
        Ok(BuilderOptions::Enabled)
    }

    fn from_expr(expr: &syn::Expr) -> darling::Result<Self> {
        match expr {
            syn::Expr::Path(syn::ExprPath { path, .. }) => {
                if let Some(ident) = path.get_ident() {
                    Ok(BuilderOptions::Named(ident.clone()))
                } else {
                    Err(Error::custom("Expected identifier for builder name"))
                }
            }
            syn::Expr::Lit(syn::ExprLit {
                lit: syn::Lit::Str(s),
                ..
            }) => {
                let ident = syn::Ident::new(&s.value(), s.span());
                Ok(BuilderOptions::Named(ident))
            }
            _ => Err(Error::custom(
                "Expected identifier or string for builder name",
            )),
        }
    }
}

/// Normalized global options from `#[kirin(...)]` on the input type.
#[derive(Debug, Clone)]
pub struct GlobalOptions {
    /// Override for the IR crate path (e.g. `kirin_ir`).
    pub crate_path: Option<syn::Path>,
    /// The `#[kirin(type = ...)]` IR enum type this statement belongs to.
    pub ir_type: syn::Path,
    /// The `#[kirin(signatures = ...)]` signature semantics of the dialect;
    /// `None` selects the IR crate's `ShapeSemantics`.
    pub signatures: Option<syn::Path>,
    /// Local resource types declared by `#[kirin(resources(T, U))]`.
    pub resources: darling::util::PathList,
    /// Builder function configuration from `#[kirin(builders)]` or `#[kirin(builders = name)]`.
    pub builder: Option<BuilderOptions>,
    /// Whether the statement is marked `#[kirin(constant)]`.
    pub constant: bool,
    /// Whether the statement is marked `#[kirin(pure)]`.
    pub pure: bool,
    /// Whether the statement is marked `#[kirin(speculatable)]`.
    pub speculatable: bool,
    /// Whether the statement is a block terminator.
    pub terminator: bool,
    /// Whether the statement is an edge.
    pub edge: bool,
    /// Whether the type implements `BranchStatement` by hand
    /// (`#[kirin(branch_statement)]`), so `#[derive(Dialect)]` must not generate it.
    pub branch_statement: bool,
    /// Whether the type implements `YieldsIntoResults` by hand
    /// (`#[kirin(yields_into_results)]`), so `#[derive(Dialect)]` must not
    /// generate it.
    pub yields_into_results: bool,
    /// Whether `#[derive(Dialect)]` skips the `StatementEquivalence` implementation.
    pub no_statement_equivalence: bool,
}

impl FromDeriveInput for GlobalOptions {
    fn from_derive_input(input: &syn::DeriveInput) -> darling::Result<Self> {
        match input.data {
            syn::Data::Struct(_) => {
                let opts = KirinStructOptions::from_derive_input(input)?;
                Ok(opts.into())
            }
            syn::Data::Enum(_) => {
                let opts = KirinEnumOptions::from_derive_input(input)?;
                Ok(opts.into())
            }
            _ => Err(Error::custom(
                "Kirin can only be derived for structs and enums",
            )),
        }
    }
}

impl FromDeriveInput for StatementOptions {
    fn from_derive_input(input: &syn::DeriveInput) -> darling::Result<Self> {
        let opts = KirinStructOptions::from_derive_input(input)?;
        Ok(opts.into())
    }
}

impl From<KirinStructOptions> for GlobalOptions {
    fn from(opts: KirinStructOptions) -> Self {
        GlobalOptions {
            crate_path: opts.crate_path,
            ir_type: opts.ir_type,
            signatures: opts.signatures,
            resources: opts.resources,
            builder: opts.builder,
            constant: opts.constant,
            pure: opts.pure,
            speculatable: opts.speculatable,
            terminator: opts.terminator,
            edge: opts.edge,
            branch_statement: opts.branch_statement,
            yields_into_results: opts.yields_into_results,
            no_statement_equivalence: opts.no_statement_equivalence,
        }
    }
}

impl From<KirinStructOptions> for StatementOptions {
    fn from(opts: KirinStructOptions) -> Self {
        StatementOptions {
            format: opts.format,
            builder: opts.builder,
            constant: opts.constant,
            pure: opts.pure,
            speculatable: opts.speculatable,
            terminator: opts.terminator,
            edge: opts.edge,
        }
    }
}

impl From<KirinEnumOptions> for GlobalOptions {
    fn from(value: KirinEnumOptions) -> Self {
        GlobalOptions {
            crate_path: value.crate_path,
            ir_type: value.ir_type,
            signatures: value.signatures,
            resources: value.resources,
            builder: value.builder,
            constant: value.constant,
            pure: value.pure,
            speculatable: value.speculatable,
            terminator: value.terminator,
            edge: value.edge,
            branch_statement: value.branch_statement,
            yields_into_results: value.yields_into_results,
            no_statement_equivalence: value.no_statement_equivalence,
        }
    }
}
