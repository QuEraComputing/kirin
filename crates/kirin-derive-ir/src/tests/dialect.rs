//! Snapshot tests for the full `#[derive(Dialect)]` codegen.

use crate::generate::*;
use kirin_test_utils::rustfmt;

fn generate_dialect_code(input: syn::DeriveInput) -> String {
    let tokens = generate_dialect(&input).expect("Failed to generate Dialect derive");
    rustfmt(tokens.to_string())
}

fn generate_lift_project_code(input: syn::DeriveInput) -> String {
    let tokens = generate_project(&input).expect("Failed to generate LiftProject derive");
    rustfmt(tokens.to_string())
}

#[test]
fn test_dialect_derive_struct_with_ssa_fields() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = SimpleType)]
        struct BinaryOp {
            result: SSAValue,
            lhs: Value,
            rhs: Value,
        }
    };
    insta::assert_snapshot!(generate_dialect_code(input));
}

#[test]
fn test_dialect_derive_value_fields_of_each_collection() {
    // `HasArgumentFields`/`HasResultFields`: a `Single` field is one entry,
    // and a `Vec` or `Option` field is one `Multiple` entry, for named and
    // tuple fields.
    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = SimpleType)]
        enum ValueFieldsOp {
            Named {
                lhs: SSAValue,
                rest: Vec<SSAValue>,
                maybe: Option<SSAValue>,
                out: ResultValue,
                outs: Vec<ResultValue>,
            },
            Tuple(SSAValue, ResultValue),
        }
    };
    insta::assert_snapshot!(generate_dialect_code(input));
}

#[test]
fn test_dialect_derive_struct_with_cfg_block() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = SimpleType)]
        struct IfOp {
            condition: Value,
            then_block: Block,
            else_block: Block,
            body: CFG,
        }
    };
    insta::assert_snapshot!(generate_dialect_code(input));
}

#[test]
fn test_dialect_derive_struct_with_successors() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = SimpleType, branch_statement)]
        struct Branch {
            target: Successor,
            args: Value,
        }
    };
    insta::assert_snapshot!(generate_dialect_code(input));
}

#[test]
fn test_dialect_derive_struct_terminator() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = SimpleType, terminator)]
        struct Return {
            value: Value,
        }
    };
    insta::assert_snapshot!(generate_dialect_code(input));
}

#[test]
fn test_dialect_derive_struct_all_properties() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = SimpleType, constant, pure, speculatable)]
        struct Constant {
            #[kirin(type = SimpleType::placeholder())]
            result: ResultValue,
        }
    };
    insta::assert_snapshot!(generate_dialect_code(input));
}

#[test]
fn test_dialect_derive_enum_with_wraps() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = SimpleType)]
        enum ArithLanguage {
            #[wraps]
            Add(AddOp),
            #[wraps]
            Sub(SubOp),
        }
    };
    insta::assert_snapshot!(generate_dialect_code(input));
}

#[test]
fn test_dialect_derive_enum_wraps_with_terminator() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = SimpleType)]
        enum CfOps {
            #[wraps]
            Branch(BranchStatement),
            #[wraps]
            #[kirin(terminator)]
            Return(ReturnOp),
        }
    };
    insta::assert_snapshot!(generate_dialect_code(input));
}

#[test]
fn test_dialect_derive_custom_crate_path() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = SimpleType, crate = kirin_ir)]
        struct Nop {}
    };
    insta::assert_snapshot!(generate_dialect_code(input));
}

#[test]
fn dialect_registers_local_resources_before_wrapped_dialects() {
    let code = generate_dialect_code(syn::parse_quote! {
        #[kirin(type = T, crate = ir, resources(cache::Table, Graphs))]
        #[wraps]
        struct Host(Inner);
    });
    let (_, body) = code
        .split_once("fn register_resources(schema: &mut ir::ResourceSchema)")
        .unwrap();
    let (_, body) = body
        .split_once("schema.register::<cache::Table>();")
        .unwrap();
    let (_, body) = body.split_once("schema.register::<Graphs>();").unwrap();
    assert!(body.contains("<Inner as ir::Dialect>::register_resources(schema);"));
}

#[test]
fn dialect_rejects_non_path_resources() {
    let input = syn::parse_quote! {
        #[kirin(type = T, resources(Table, 42))]
        enum Ops { Nop }
    };
    assert!(generate_dialect(&input).unwrap_err().has_span());
}

#[test]
fn test_dialect_derive_union_error() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = SimpleType)]
        union MyUnion {
            x: i32,
            y: f32,
        }
    };
    let result = generate_dialect(&input);
    assert!(result.is_err(), "union should produce an error");
}

#[test]
fn test_dialect_derive_struct_no_fields() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = SimpleType)]
        struct Nop {}
    };
    insta::assert_snapshot!(generate_dialect_code(input));
}

#[test]
fn test_dialect_derive_struct_vec_ssa_value() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = SimpleType)]
        struct CallOp {
            args: Vec<SSAValue>,
            #[kirin(type = SimpleType::placeholder())]
            result: ResultValue,
        }
    };
    insta::assert_snapshot!(generate_dialect_code(input));
}

#[test]
fn test_dialect_derive_struct_option_block() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = SimpleType)]
        struct ConditionalOp {
            cond: SSAValue,
            then_block: Block,
            else_block: Option<Block>,
        }
    };
    insta::assert_snapshot!(generate_dialect_code(input));
}

#[test]
fn test_dialect_derive_struct_symbol() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = SimpleType)]
        struct CallExtern {
            target: Symbol,
            args: Vec<SSAValue>,
        }
    };
    insta::assert_snapshot!(generate_dialect_code(input));
}

#[test]
fn test_dialect_derive_enum_mixed_wraps_and_fields() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = SimpleType)]
        enum MixedOps {
            #[wraps]
            Add(AddOp),
            Literal { value: i64 },
        }
    };
    insta::assert_snapshot!(generate_dialect_code(input));
}

#[test]
fn test_dialect_derive_struct_with_digraph() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = SimpleType)]
        struct QuantumEval {
            qubit: SSAValue,
            angle: SSAValue,
            body: DiGraph,
            #[kirin(type = SimpleType::placeholder())]
            res: ResultValue,
        }
    };
    insta::assert_snapshot!(generate_dialect_code(input));
}

#[test]
fn test_dialect_derive_struct_with_ungraph() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = SimpleType)]
        struct ZxEval {
            boundary: Vec<SSAValue>,
            captures: Vec<SSAValue>,
            body: UnGraph,
        }
    };
    insta::assert_snapshot!(generate_dialect_code(input));
}

#[test]
fn test_dialect_derive_struct_edge() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = SimpleType, edge)]
        struct ZxWire {
            #[kirin(type = SimpleType::placeholder())]
            res: ResultValue,
        }
    };
    insta::assert_snapshot!(generate_dialect_code(input));
}

/// Regression test for P0-1: wrapper struct HasSignature codegen must destructure
/// `self` before referencing the wrapper binding (e.g., `field_0`).
#[test]
fn test_dialect_derive_wrapper_struct_has_signature() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = SimpleType)]
        #[wraps]
        struct WrapperOp(InnerOp);
    };
    insta::assert_snapshot!(generate_dialect_code(input));
}

/// Regression test for P1-10: From impl for wrapper variant with extra side-fields
/// must include the wrapped value in the constructor, not silently discard it.
#[test]
fn test_dialect_derive_enum_wraps_with_extra_fields_from_impl() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = SimpleType, builders)]
        enum MixedWraps {
            #[wraps]
            Simple(SimpleOp),
            Wrapped {
                #[wraps]
                inner: InnerOp,
                tag: i64,
            },
        }
    };
    let code = generate_dialect_code(input);
    insta::assert_snapshot!(code);
}

/// `#[kirin(builders)]` emits a `new_{op}` constructor next to each `op_{op}`
/// builder, taking the results and skipping `#[kirin(default)]` fields.
#[test]
fn test_dialect_derive_enum_builders_emit_constructors() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = T, builders, branch_statement)]
        enum Arith<T: CompileTimeValue> {
            Add {
                lhs: SSAValue,
                rhs: SSAValue,
                result: ResultValue,
                #[kirin(default)]
                marker: std::marker::PhantomData<T>,
            },
            CondBr {
                condition: SSAValue,
                target: Successor,
            },
        }
    };
    insta::assert_snapshot!(generate_dialect_code(input));
}

/// A struct's constructor is named after the struct, since its builder
/// already takes `new`.
#[test]
fn test_dialect_derive_struct_builders_emit_constructor() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = Ty, builders)]
        struct Constant<T: CompileTimeValue, Ty: CompileTimeValue> {
            #[kirin(into)]
            value: T,
            #[kirin(type = value.type_of())]
            result: ResultValue,
            #[kirin(default)]
            marker: std::marker::PhantomData<Ty>,
        }
    };
    insta::assert_snapshot!(generate_dialect_code(input));
}

/// Into/Project are generated for pure wrapper enums (all variants #[wraps], no side fields).
#[test]
fn test_dialect_derive_enum_pure_wrapper_generates_lift_project() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = SimpleType)]
        enum CompositeOps {
            #[wraps]
            Alpha(AlphaOp),
            #[wraps]
            Beta(BetaOp),
            #[wraps]
            Gamma(GammaOp),
        }
    };
    let code = generate_dialect_code(input);
    insta::assert_snapshot!(code);
}

/// Into/Project are NOT generated when the enum has any non-pure-wrapper variant.
#[test]
fn test_dialect_derive_enum_mixed_does_not_generate_lift_project() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = SimpleType)]
        enum MixedOps {
            #[wraps]
            Add(AddOp),
            Literal { value: i64 },
        }
    };
    let code = generate_dialect_code(input);
    insta::assert_snapshot!(code);
}

/// Into/Project are NOT generated when a wrapper variant has extra side fields.
#[test]
fn test_dialect_derive_enum_wrapper_with_side_fields_no_lift_project() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = SimpleType, builders)]
        enum MixedWraps {
            #[wraps]
            Simple(SimpleOp),
            Wrapped {
                #[wraps]
                inner: InnerOp,
                tag: i64,
            },
        }
    };
    let code = generate_dialect_code(input);
    insta::assert_snapshot!(code);
}

/// Wrapper struct generates Into/Project to and from its inner type.
#[test]
fn test_dialect_derive_wrapper_struct_generates_lift_project() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = SimpleType)]
        #[wraps]
        struct WrapperOp(InnerOp);
    };
    let code = generate_dialect_code(input);
    insta::assert_snapshot!(code);
}

/// `#[wraps(lift_project_from(...))]` bridges through the wrapped type.
#[test]
fn test_dialect_derive_wrapper_struct_generates_lift_project_bridge() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = SimpleType)]
        #[wraps(lift_project_from(LeafOp, OtherLeafOp))]
        struct WrapperOp(InnerOp);
    };
    let code = generate_dialect_code(input);
    insta::assert_snapshot!(code);
}

/// A variant wrapping a bare type parameter gets no Into/Project (they would
/// overlap with its siblings'), and `HasSignature` requires the parameter's.
#[test]
fn test_dialect_derive_enum_wraps_type_param() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = L::Type)]
        enum PatternOps<L: Dialect> {
            #[wraps]
            Op(L),
            #[wraps]
            Hole(HoleOp<L::Type>),
        }
    };
    let code = generate_dialect_code(input);
    insta::assert_snapshot!(code);
}

/// Standalone `LiftProject` does not require `#[kirin(type = ...)]`.
#[test]
fn test_lift_project_derive_enum_pure_wrapper_without_dialect() {
    let input: syn::DeriveInput = syn::parse_quote! {
        enum WrapperLanguage {
            #[wraps(lift_project_from(LeafOp))]
            Inner(InnerOp),
            #[wraps]
            Other(OtherOp),
        }
    };
    let code = generate_lift_project_code(input);
    insta::assert_snapshot!(code);
}

#[test]
fn test_lift_project_derive_wrapper_enum_without_wraps() {
    let input: syn::DeriveInput = syn::parse_quote! {
        enum WrapperFrame<L, V> {
            Standard(StandardFrame<L, V>),
            Scf { frame: ScfFrame<L, V> },
        }
    };
    let code = generate_lift_project_code(input);
    insta::assert_snapshot!(code);
}

/// Without `#[wraps]`, a boxed field still lifts from and projects to the
/// boxed type, as with `#[wraps]`.
#[test]
fn test_lift_project_derive_wrapper_enum_without_wraps_unboxes() {
    let input: syn::DeriveInput = syn::parse_quote! {
        enum BoxedFrame {
            Standard(Box<StandardFrame>),
            Scf { frame: ::alloc::boxed::Box<ScfFrame> },
        }
    };
    let code = generate_lift_project_code(input);
    insta::assert_snapshot!(code);
}

#[test]
fn test_lift_project_derive_rejects_non_wrapper_enum() {
    let input: syn::DeriveInput = syn::parse_quote! {
        enum MixedFrame {
            Standard(StandardFrame),
            Empty,
        }
    };
    let error = generate_project(&input).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("derivation only supports variants with exactly one field"),
        "unexpected error: {error}"
    );
}

#[test]
fn test_dialect_derive_struct_with_callable_body() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = SimpleType)]
        struct FuncOp {
            auxiliary: Block,
            #[kirin(callable_body)]
            implementation: CFG,
        }
    };
    insta::assert_snapshot!(generate_dialect_code(input));
}

#[test]
fn test_dialect_derive_enum_mixed_callable_body_and_wraps() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = SimpleType)]
        enum CallableLanguage {
            Function {
                #[kirin(callable_body)]
                body: CFG,
            },
            Nop {
                value: Value,
            },
            #[wraps]
            Lambda(LambdaOp),
        }
    };
    insta::assert_snapshot!(generate_dialect_code(input));
}

#[test]
fn operand_resolution_bound_only_for_checked_fields() {
    for field in [
        syn::parse_quote!(input: SSAValue),
        syn::parse_quote!(#[kirin(type = T::placeholder())] input: Vec<SSAValue>),
        syn::parse_quote!(#[kirin(type = T::placeholder())] input: Option<SSAValue>),
    ] {
        let field: syn::Field = field;
        let input = syn::parse_quote! {
            #[kirin(type = T, builders)]
            struct Op { #field }
        };
        assert!(!generate_dialect_code(input).contains("TypeResolution"));
    }
    let input = syn::parse_quote! {
        #[kirin(type = T, builders, crate = custom_ir)]
        struct Op {
            #[kirin(type = T::placeholder())]
            input: SSAValue,
        }
    };
    let code = generate_dialect_code(input);
    assert!(code.contains("Lang::Type: custom_ir::TypeResolution"));
    assert!(code.contains("custom_ir::TypeResolution::is_resolved"));
}

#[test]
fn module_symbol_marker_rejects_invalid_fields_and_wrappers() {
    let invalid_type = "#[kirin(module_symbol)] requires a single Symbol field";
    let invalid_placement = "a direct definition may declare only one #[kirin(module_symbol)] name";
    for (input, expected) in [
        (
            syn::parse_quote! { #[kirin(type = T)] struct Bad { #[kirin(module_symbol)] name: String } },
            invalid_type,
        ),
        (
            syn::parse_quote! { #[kirin(type = T)] struct Bad { #[kirin(module_symbol)] names: Vec<Symbol> } },
            invalid_type,
        ),
        (
            syn::parse_quote! {
                #[kirin(type = T)]
                struct Bad {
                    #[kirin(module_symbol)]
                    a: Symbol,
                    #[kirin(module_symbol)]
                    b: Symbol,
                }
            },
            invalid_placement,
        ),
        (
            syn::parse_quote! { #[kirin(type = T)] #[wraps] struct Bad(#[kirin(module_symbol)] Symbol); },
            invalid_placement,
        ),
    ] {
        let error = generate_dialect(&input).unwrap_err().to_string();
        assert!(error.contains(expected), "{error}");
    }
}

/// A derived `BranchStatement` cannot tell which field holds a successor's
/// operands, so a statement with a successor is rejected. The error names both
/// fixes: wrapping the branch in its own type, or `#[kirin(branch_statement)]`.
#[test]
fn test_dialect_derive_rejects_successor_without_branch_statement() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = SimpleType)]
        enum Control {
            Nop,
            Jump { target: Successor },
        }
    };
    let err = generate_dialect(&input).unwrap_err().to_string();
    assert!(
        err.contains("`Jump` has a successor")
            && err.contains("#[wraps]")
            && err.contains("#[kirin(branch_statement)]"),
        "unexpected error: {err}"
    );
}
