//! Dialects can still derive their IR traits when matching cannot be generated.
#![cfg(feature = "derive")]

mod common;

use common::{BuilderDialect, TestType};
use kirin_ir::*;

impl HasSignature<BuilderDialect> for BuilderDialect {
    fn signature(&self) -> Option<Signature<TestType>> {
        None
    }
}

impl HasCallableBody for BuilderDialect {
    fn callable_body(&self) -> Option<Body> {
        None
    }
}

impl HasValueFields for BuilderDialect {
    fn argument_fields(&self) -> Vec<ValueField<'_, SSAValue>> {
        match self {
            BuilderDialect::Add(a, b) | BuilderDialect::Gate(a, b) => {
                vec![ValueField::Single(a), ValueField::Single(b)]
            }
            BuilderDialect::Use(a)
            | BuilderDialect::Yield(a)
            | BuilderDialect::Compute(a, _)
            | BuilderDialect::ParamWire(a, _) => vec![ValueField::Single(a)],
            BuilderDialect::Jump(_, args) => vec![ValueField::Multiple(args)],
            _ => vec![],
        }
    }

    fn result_fields(&self) -> Vec<ValueField<'_, ResultValue>> {
        match self {
            BuilderDialect::Wire(r)
            | BuilderDialect::Invoke(r)
            | BuilderDialect::Compute(_, r)
            | BuilderDialect::ParamWire(_, r) => vec![ValueField::Single(r)],
            BuilderDialect::Split(a, b) => vec![ValueField::Single(a), ValueField::Single(b)],
            _ => vec![],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Dialect)]
#[kirin(type = TestType, crate = kirin_ir, no_op_equivalence)]
#[wraps]
enum Language {
    Builder(BuilderDialect),
}

#[test]
fn a_derived_language_can_wrap_a_handwritten_dialect_without_matching() {
    let statement = Language::Builder(BuilderDialect::Return);
    assert!(statement.is_terminator());
}

#[derive(Clone, Debug)]
struct Attribute {
    name: String,
}

#[derive(Clone, Debug, Dialect)]
#[kirin(type = TestType, crate = kirin_ir, no_op_equivalence, pure)]
struct NamedOp(Attribute);

impl PartialEq for NamedOp {
    fn eq(&self, other: &Self) -> bool {
        self.0.name == other.0.name
    }
}

#[test]
fn a_derived_op_can_have_an_attribute_without_partial_eq() {
    let statement = NamedOp(Attribute {
        name: "label".into(),
    });
    assert!(statement.is_pure());
    assert_eq!(statement, statement.clone());
}
