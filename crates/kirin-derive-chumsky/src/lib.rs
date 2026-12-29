// Codegen functions pass through many IR context parameters.
#![allow(clippy::too_many_arguments)]

extern crate proc_macro;

mod attribute;
mod attrs;
mod codegen;
mod field_kind;
mod format;
mod input;
mod regions;
mod validation;
mod visitor;

use attrs::{ChumskyFieldAttrs, ChumskyGlobalAttrs, ChumskyStatementAttrs, PrettyGlobalAttrs};
use codegen::type_enum::{GenerateTypeEnum, is_type_enum};
use codegen::{GeneratePrettyPrint, Syntax, derive_value, derive_value_print};
use input::{parse_derive_input, parse_pretty_derive_input};

use kirin_derive_toolkit::ir::Layout;
use kirin_derive_toolkit::prelude::darling::{self, FromDeriveInput};
use proc_macro::TokenStream;
use quote::quote;
use syn::parse_macro_input;

/// The layout for chumsky derive macros.
#[derive(Debug, Clone)]
pub(crate) struct ChumskyLayout;

impl Layout for ChumskyLayout {
    type StatementExtra = ();
    type ExtraGlobalAttrs = ChumskyGlobalAttrs;
    type ExtraStatementAttrs = ChumskyStatementAttrs;
    type ExtraFieldAttrs = ChumskyFieldAttrs;

    fn extra_statement_attrs_from_input(
        input: &syn::DeriveInput,
    ) -> darling::Result<ChumskyStatementAttrs> {
        /// Lenient version that tolerates global-only fields (e.g. `crate`)
        /// when parsing the shared `#[chumsky(...)]` namespace at the type level.
        #[derive(FromDeriveInput)]
        #[darling(attributes(chumsky), allow_unknown_fields)]
        struct Lenient {
            format: Option<String>,
        }
        let lenient = Lenient::from_derive_input(input)?;
        Ok(ChumskyStatementAttrs {
            format: lenient.format,
        })
    }
}

/// The layout for the `PrettyPrint` derive macro.
///
/// Reuses `ChumskyStatementAttrs` and `ChumskyFieldAttrs` for format strings,
/// but uses `PrettyGlobalAttrs` for the `#[pretty(crate = ...)]` attribute.
#[derive(Debug, Clone)]
pub(crate) struct PrettyPrintLayout;

impl Layout for PrettyPrintLayout {
    type StatementExtra = ();
    type ExtraGlobalAttrs = PrettyGlobalAttrs;
    type ExtraStatementAttrs = ChumskyStatementAttrs;
    type ExtraFieldAttrs = ChumskyFieldAttrs;

    fn extra_statement_attrs_from_input(
        input: &syn::DeriveInput,
    ) -> darling::Result<ChumskyStatementAttrs> {
        ChumskyLayout::extra_statement_attrs_from_input(input)
    }
}

/// Generate Kirin syntax for a dialect, keyword enum, or plain value.
///
/// Use `#[chumsky(value, format = "...")]` to parse directly into the
/// annotated struct. Derive `PrettyPrint` separately to generate printing. On an enum, put `#[chumsky(value)]` on the enum and
/// a format on each variant. Values implement `HasParser<Output = Self>`
/// and can be nested in other formats. Fields must parse to their declared
/// types; the derive adds those parser bounds to the impl, so a generic
/// value needs none on its definition. A value holds parsed values only,
/// so every field is parsed as a value whatever its type is named, and an IR
/// handle such as `SSAValue` fails the field parser bound. A field the format
/// does not mention needs `#[kirin(default)]` or `#[kirin(default = expr)]`;
/// other `#[kirin(...)]` options, `#[wraps]` and `isolated` are rejected.
///
/// Fields borrowing source text use the type's lifetime. With several
/// lifetimes, the one borrowing the source must be named `'t`.
///
/// A value may contain itself, as in `Box<Self>` or `List<Self>`. The parser of
/// a field whose type names the value is built when it first runs. The derive
/// recognizes `Self`, the bare type name, and paths starting with `crate::`,
/// `self::` or `super::` that end in that name. It cannot resolve aliases or
/// distinguish another type of the same name on those paths. The format
/// needs a token before such a field, unless a wrapper type's own parser reads
/// one first; the derive reports a missing token only for `Self` and standard
/// containers, including lists parsed with `StrictList`. For recursive wrappers,
/// independent generic arguments are assumed to parse into themselves.
/// When recursion permutes type parameters, the derive applies the same
/// field and adapter bounds to each permutation. It does not infer general
/// type transformations such as `Tree<T>` containing `Tree<Vec<T>>`.
/// A preceding array or `StrictList` field counts as consuming
/// input when the derive can see that its length or minimum is positive.
/// The derive sees only the field types of this value, so two
/// values that contain each other still overflow the stack when their parser
/// is built.
///
/// ```ignore
/// #[derive(Clone, Debug, PartialEq, HasParser)]
/// #[chumsky(value, format = "entry {function}[limit {limit}]")]
/// struct Header<'t> {
///     function: SymbolName<'t>,
///     limit: Option<u64>,
/// }
/// ```
#[proc_macro_derive(HasParser, attributes(kirin, chumsky, wraps))]
pub fn derive_has_parser(input: TokenStream) -> TokenStream {
    derive_syntax(input, true)
}

/// Generate the named AST and emission implementations for a handwritten
/// HasDialectParser. Use this instead of deriving HasParser. For a statement
/// with a graph, use FooAST<'t, L> for the enclosing language L.
/// Standalone parsers return the same AST with L set to their own dialect.
/// Generic types used only by defaulted IR fields are selected at emission.
/// Use #[chumsky(isolated)] for
/// ordered directed graphs that may access only ports and prior locals.
#[proc_macro_derive(HasAST, attributes(kirin, chumsky, wraps))]
pub fn derive_has_ast(input: TokenStream) -> TokenStream {
    derive_syntax(input, false)
}

fn derive_syntax(input: TokenStream, derive_parser: bool) -> TokenStream {
    let ast = parse_macro_input!(input as syn::DeriveInput);

    // A value is no statement, so it may lack what a statement's input needs.
    if derive_parser && ChumskyGlobalAttrs::from_derive_input(&ast).is_ok_and(|attrs| attrs.value) {
        return derive_value(ast)
            .unwrap_or_else(syn::Error::into_compile_error)
            .into();
    }

    let ir_input = match parse_derive_input(&ast) {
        Ok(ir) => ir,
        Err(err) => return err.write_errors().into(),
    };

    // Type enums get a simpler codegen path: Display + HasParser + DirectlyParsable
    if !derive_parser && (ir_input.extra_attrs.format.is_some() || ir_input.extra_attrs.value) {
        return syn::Error::new_spanned(
            &ast.ident,
            "HasAST uses a handwritten parser. Use HasParser for a format string.",
        )
        .to_compile_error()
        .into();
    }
    if derive_parser && is_type_enum(&ir_input) {
        return GenerateTypeEnum::generate(&ir_input).into();
    }

    let syntax = match Syntax::new(&ir_input) {
        Ok(syntax) => syntax,
        Err(err) => return err.into_compile_error().into(),
    };
    let ast_tokens = syntax.generate_ast(&ir_input);
    let parser_tokens = if derive_parser {
        syntax.generate_parser(&ir_input)
    } else {
        syntax.generate_support(&ir_input)
    };
    let emit_tokens = syntax.generate_emit(&ir_input);

    let output = quote! {
        #ast_tokens
        #parser_tokens
        #emit_tokens
    };

    output.into()
}

/// Derive a Kirin printer. On a `#[chumsky(value)]` type, this also generates
/// `Display`. Every field must appear in the format and implement `Display`.
/// For a recursive wrapper, the derive adds `Display` bounds to generic type
/// arguments that do not contain the value itself. Put any additional
/// requirements of a custom wrapper on the value definition.
/// The value printer supports literal tokens, field interpolations, and a
/// single trailing optional section with one `Option<T>` field.
///
/// To use a different format or keep a handwritten `Display`, derive only
/// `HasParser` and supply the printer by hand.
#[proc_macro_derive(PrettyPrint, attributes(kirin, chumsky, wraps, pretty))]
pub fn derive_pretty_print(input: TokenStream) -> TokenStream {
    let ast = parse_macro_input!(input as syn::DeriveInput);

    if ChumskyGlobalAttrs::from_derive_input(&ast).is_ok_and(|attrs| attrs.value) {
        return derive_value_print(ast)
            .unwrap_or_else(syn::Error::into_compile_error)
            .into();
    }

    let ir_input = match parse_pretty_derive_input(&ast) {
        Ok(ir) => ir,
        Err(err) => return err.write_errors().into(),
    };

    // Type enums generate PrettyPrintViaDisplay instead of full PrettyPrint
    if is_type_enum(&ir_input) {
        return GenerateTypeEnum::generate_pretty_print_via_display(&ir_input).into();
    }

    let generator = GeneratePrettyPrint::new(&ir_input);
    generator.generate(&ir_input).into()
}
