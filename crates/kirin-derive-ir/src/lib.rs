//! # Boxed dialect wrappers
//!
//! A `#[wraps]` field can store its dialect inline (`Cf(ControlFlow<T>)`) or
//! explicitly boxed (`Cf(Box<ControlFlow<T>>)`). Both delegate to `ControlFlow<T>`.
//! Where generated, `From` and `TryProjectTo` take and return the inner dialect.
//! Boxing allocates on construction for nonzero-sized payloads and adds a
//! pointer indirection. Borrowing the payload does not rebox it. Pattern
//! matching sees the field as declared, so use `*inner` to move it out of a box.
//!
//! `LiftProject` on an enum without `#[wraps]` follows the same rule: a
//! `Box<D>` field lifts from and projects to `D`.
//!
//! Recognition is syntactic and accepts `Box<D>`, `std::boxed::Box<D>`, and
//! `alloc::boxed::Box<D>`; generated code constructs the box through the path
//! as written, so `alloc::boxed::Box` works in `no_std` crates. A bare `Box`
//! must name the standard one. Type aliases are opaque: a field of type
//! `type BoxedD = Box<D>` delegates to `Box<D>`, which implements no dialect
//! traits. Avoid wrapping the same logical dialect twice where that would
//! generate conflicting conversions.

extern crate proc_macro;

use proc_macro::TokenStream;
use syn::parse_macro_input;

mod branch_statement;
mod generate;
mod has_callable_body;
mod has_signature;
mod module_symbols;
mod project;
mod statement_equivalence;
mod yields_into_results;

#[cfg(test)]
mod tests;

use generate::*;

/// Derive the IR dialect traits for a statement type or a language enum.
///
/// A `#[wraps]` field may store its dialect boxed (`Box<D>`): delegation and
/// the generated `From`/`TryProjectTo` use the inner `D`, while patterns over
/// the type still see `Box<D>`. Recognition is syntactic, so a type alias of a
/// box is opaque.
#[proc_macro_derive(Dialect, attributes(kirin, wraps))]
pub fn derive_statement(input: TokenStream) -> TokenStream {
    let ast = parse_macro_input!(input as syn::DeriveInput);
    match generate_dialect(&ast) {
        Ok(tokens) => TokenStream::from(tokens),
        Err(e) => TokenStream::from(e.write_errors()),
    }
}

#[proc_macro_derive(HasModuleSymbols, attributes(kirin, wraps))]
pub fn derive_has_module_symbols(input: TokenStream) -> TokenStream {
    let ast = parse_macro_input!(input as syn::DeriveInput);
    match generate_has_module_symbols(&ast) {
        Ok(tokens) => TokenStream::from(tokens),
        Err(e) => TokenStream::from(e.write_errors()),
    }
}

/// Derive `From`/`TryProjectTo` between a language enum and its wrapped dialects.
///
/// A `#[wraps]` field may store its dialect boxed (`Box<D>`): delegation and
/// the generated `From`/`TryProjectTo` use the inner `D`, while patterns over
/// the type still see `Box<D>`. Recognition is syntactic, so a type alias of a
/// box is opaque. Without `#[wraps]`, a `Box<D>` field follows the same rule.
#[proc_macro_derive(LiftProject, attributes(kirin, wraps))]
pub fn derive_lift_project(input: TokenStream) -> TokenStream {
    let ast = parse_macro_input!(input as syn::DeriveInput);
    match generate_project(&ast) {
        Ok(tokens) => TokenStream::from(tokens),
        Err(e) => TokenStream::from(e.write_errors()),
    }
}

fn do_derive_field_iter(input: TokenStream, config: LocalFieldIterConfig) -> TokenStream {
    let ast = parse_macro_input!(input as syn::DeriveInput);
    match generate_field_iter(&ast, config) {
        Ok(t) => TokenStream::from(t),
        Err(e) => TokenStream::from(e.write_errors()),
    }
}

fn do_derive_property(input: TokenStream, config: LocalPropertyConfig) -> TokenStream {
    let ast = parse_macro_input!(input as syn::DeriveInput);
    match generate_property(&ast, config) {
        Ok(t) => TokenStream::from(t),
        Err(e) => TokenStream::from(e.write_errors()),
    }
}

macro_rules! derive_field_iter_macro {
    ($fn_name:ident, $trait_name:ident, $config:ident) => {
        #[proc_macro_derive($trait_name, attributes(kirin, wraps))]
        pub fn $fn_name(input: TokenStream) -> TokenStream {
            do_derive_field_iter(input, $config)
        }
    };
}

macro_rules! derive_property_macro {
    ($fn_name:ident, $trait_name:ident, $config:ident) => {
        #[proc_macro_derive($trait_name, attributes(kirin, wraps))]
        pub fn $fn_name(input: TokenStream) -> TokenStream {
            do_derive_property(input, $config)
        }
    };
}

derive_field_iter_macro!(derive_has_arguments, HasArguments, HAS_ARGUMENTS);
derive_field_iter_macro!(derive_has_arguments_mut, HasArgumentsMut, HAS_ARGUMENTS_MUT);
derive_field_iter_macro!(
    derive_has_argument_fields,
    HasArgumentFields,
    HAS_ARGUMENT_FIELDS
);
derive_field_iter_macro!(derive_has_results, HasResults, HAS_RESULTS);
derive_field_iter_macro!(derive_has_results_mut, HasResultsMut, HAS_RESULTS_MUT);
derive_field_iter_macro!(derive_has_result_fields, HasResultFields, HAS_RESULT_FIELDS);
derive_field_iter_macro!(derive_has_symbols, HasSymbols, HAS_SYMBOLS);
derive_field_iter_macro!(derive_has_symbols_mut, HasSymbolsMut, HAS_SYMBOLS_MUT);
derive_field_iter_macro!(derive_has_blocks, HasBlocks, HAS_BLOCKS);
derive_field_iter_macro!(derive_has_blocks_mut, HasBlocksMut, HAS_BLOCKS_MUT);
derive_field_iter_macro!(derive_has_successors, HasSuccessors, HAS_SUCCESSORS);
derive_field_iter_macro!(
    derive_has_successors_mut,
    HasSuccessorsMut,
    HAS_SUCCESSORS_MUT
);
derive_field_iter_macro!(derive_has_cfg, HasCFG, HAS_CFG);
derive_field_iter_macro!(derive_has_cfg_mut, HasCFGMut, HAS_CFG_MUT);
derive_field_iter_macro!(derive_has_digraphs, HasDigraphs, HAS_DIGRAPHS);
derive_field_iter_macro!(derive_has_digraphs_mut, HasDigraphsMut, HAS_DIGRAPHS_MUT);
derive_field_iter_macro!(derive_has_ungraphs, HasUngraphs, HAS_UNGRAPHS);
derive_field_iter_macro!(derive_has_ungraphs_mut, HasUngraphsMut, HAS_UNGRAPHS_MUT);

derive_property_macro!(derive_is_terminator, IsTerminator, IS_TERMINATOR);
derive_property_macro!(derive_is_constant, IsConstant, IS_CONSTANT);
derive_property_macro!(derive_is_pure, IsPure, IS_PURE);
derive_property_macro!(derive_is_speculatable, IsSpeculatable, IS_SPECULATABLE);
derive_property_macro!(derive_is_edge, IsEdge, IS_EDGE);

#[proc_macro_derive(StageMeta, attributes(stage))]
pub fn derive_stage_meta(input: TokenStream) -> TokenStream {
    let ast = parse_macro_input!(input as syn::DeriveInput);
    match kirin_derive_toolkit::stage_info::generate(&ast) {
        Ok(tokens) => TokenStream::from(tokens),
        Err(err) => TokenStream::from(err.into_compile_error()),
    }
}

/// Derive macro that generates a monomorphic [`ParseDispatch`] implementation
/// for stage enums. Uses the same `#[stage(...)]` attributes as `StageMeta`.
///
/// # Optional attributes
///
/// - `#[stage(chumsky_crate = "path")]` — override the path to the kirin-chumsky
///   crate (default: `::kirin::parsers`).
///
/// # Example
///
/// ```ignore
/// #[derive(StageMeta, ParseDispatch)]
/// #[stage(crate = "kirin_ir", chumsky_crate = "kirin_chumsky")]
/// enum MixedStage {
///     #[stage(name = "A")]
///     StageA(StageInfo<FunctionDefinition>),
///     #[stage(name = "B")]
///     StageB(StageInfo<LowerDefinition>),
/// }
/// ```
#[proc_macro_derive(ParseDispatch, attributes(stage))]
pub fn derive_parse_dispatch(input: TokenStream) -> TokenStream {
    let ast = parse_macro_input!(input as syn::DeriveInput);
    match kirin_derive_toolkit::parse_dispatch::generate(&ast) {
        Ok(tokens) => TokenStream::from(tokens),
        Err(err) => TokenStream::from(err.into_compile_error()),
    }
}
