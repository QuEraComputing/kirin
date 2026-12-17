extern crate proc_macro;

use proc_macro::TokenStream;
use syn::parse_macro_input;

mod branch_op;
mod generate;
mod has_callable_body;
mod has_signature;
mod module_symbols;
mod op_equivalence;
mod project;

#[cfg(test)]
mod tests;

use generate::*;

/// Derive IR properties from an operation or a language enum.
///
/// With `V` spelled as `SSAValue` or `ResultValue`, the derive recognizes
/// `V`, `Option<V>`, `Vec<V>`, `[V; N]`, `SmallVec<[V; N]>`, `Box<V>`,
/// `Box<[V; N]>` and `Box<[V]>`. Every entry participates in the IR, in
/// field and element order, including repeated uses. The inline capacity
/// of a SmallVec is independent of its length.
///
/// Type aliases are opaque. Mark an alias or custom contiguous container
/// with `#[kirin(arguments)]` or `#[kirin(results)]` to opt into list
/// semantics; a marked `Box<C>` is viewed through `C`. Plain value fields keep
/// their existing behavior. Any other field whose type mentions `V`, at any
/// depth (such as `Vec<Vec<V>>`, `(V, V)` or `PhantomData<V>`), is rejected
/// unless it is marked. Mark a field that holds SSA ids as plain data rather
/// than IR arguments or results with `#[kirin(value)]`; the marker is also
/// accepted, with no effect, on a type such as an alias whose SSA ids the
/// derive cannot see. For example,
///
/// ```ignore
/// type Inputs = Vec<SSAValue>;
/// struct Pair {
///     #[kirin(arguments)]
///     args: Inputs,
///     outputs: [ResultValue; 2],
/// }
/// ```
///
/// Custom storage must implement `AsRef<[V]>` and `AsMut<[V]>` with matching
/// views. Mutable traversal can replace individual entries without resizing.
/// Generated parsers additionally require `TryFrom<Vec<V>>`. A result list
/// whose length the type spells as a literal (`[V; 2]`, `Box<[V; 2]>`,
/// `Box<V>`) takes exactly that many results and may be followed by other
/// result fields. As with Vec, any other result list must be the final result
/// field in the text format.
/// Dynamic result builders take a count and use `FromIterator<ResultValue>`.
/// Conversions must preserve order and length. Use an explicit array type
/// for fixed arity, including in builders where the count is then omitted.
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
