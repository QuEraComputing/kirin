//! `Rewriter::set_ssa_type`: changing a value's type in finalized IR.

mod common;

use common::{BuilderDialect, TestType, any_sig, define, make_compute, make_split, new_stage};
use kirin_ir::{
    GetInfo, InsertionPoint, MutationEvent, RewriteError, Rewriter, SSAValue, Signature,
    TestSSAValue, verify_derived,
};

#[test]
fn setting_a_type_records_it_and_preserves_operand_and_yield_uses() {
    let mut builder = new_stage();
    let (split, x, y) = make_split(&mut builder);
    let (compute, _) = make_compute(&mut builder, x);
    let _graph = builder
        .digraph()
        .node(split)
        .node(compute)
        .yield_value(x)
        .new();
    let mut stage = builder.finalize().unwrap();

    let mut rw = Rewriter::new(&mut stage);
    assert_eq!(rw.set_ssa_type(x, TestType::I64), Ok(TestType::I32));
    assert!(rw.edited());
    assert_eq!(rw.into_events(), [MutationEvent::ChangedType { value: x }]);

    assert_eq!(x.expect_info(&stage).ty(), &TestType::I64);
    assert_eq!(x.expect_info(&stage).uses().len(), 2);
    assert_eq!(y.expect_info(&stage).ty(), &TestType::I32);
    assert_eq!(verify_derived(&stage), Ok(()));
}

#[test]
fn setting_the_same_type_records_nothing() {
    let mut builder = new_stage();
    let (split, x, _) = make_split(&mut builder);
    let _block = builder.block().stmt(split).new();
    let mut stage = builder.finalize().unwrap();

    let mut rw = Rewriter::new(&mut stage);
    assert_eq!(rw.set_ssa_type(x, TestType::I32), Ok(TestType::I32));
    assert!(!rw.edited());
}

#[test]
fn setting_a_type_rejects_deleted_and_missing_values() {
    let mut builder = new_stage();
    let (split, x, _) = make_split(&mut builder);
    let _block = builder.block().stmt(split).new();
    let mut stage = builder.finalize().unwrap();
    Rewriter::new(&mut stage).erase_statement(split).unwrap();

    let mut rw = Rewriter::new(&mut stage);
    for value in [x, SSAValue::from(TestSSAValue(9_999))] {
        assert_eq!(
            rw.set_ssa_type(value, TestType::I64),
            Err(RewriteError::UnknownValue(value))
        );
        assert!(value.get_info(rw.stage()).is_none());
    }
    assert!(!rw.edited());
    drop(rw);
    assert_eq!(verify_derived(&stage), Ok(()));
}

/// A `new_result` value not bound yet takes the new type when `create` binds
/// it; the statement's `CreatedStatement` is its only event.
#[test]
fn setting_the_type_of_an_unbound_result_applies_when_it_is_bound() {
    let mut stage = new_stage().finalize().unwrap();
    let mut rw = Rewriter::new(&mut stage);
    let block = rw.new_block([]);
    let ret = rw
        .create(InsertionPoint::Terminator(block), BuilderDialect::Return)
        .unwrap();
    let r = rw.new_result(TestType::I32);
    assert_eq!(rw.set_ssa_type(r, TestType::I64), Ok(TestType::I32));
    let wire = rw
        .create(InsertionPoint::Before(ret), BuilderDialect::Wire(r))
        .unwrap();

    assert_eq!(r.expect_info(rw.stage()).ty(), &TestType::I64);
    assert!(
        !rw.events()
            .iter()
            .any(|event| matches!(event, MutationEvent::ChangedType { .. }))
    );
    assert!(
        rw.events()
            .contains(&MutationEvent::CreatedStatement { stmt: wire })
    );
}

/// The type is the value's own: a specialization's declared signature, which
/// its body's entry arguments mirror, does not follow it, and the pass
/// boundary's check of derived metadata does not report the drift.
/// Redefining the specialization keeps the two in step.
#[test]
fn retyping_a_parameter_leaves_the_declared_signature_as_it_was() {
    let declared = Signature::new()
        .takes([TestType::I32])
        .returns(TestType::I32);
    let mut builder = new_stage();
    let entry = builder.block().argument(TestType::I32).new();
    let sf = builder
        .staged_function()
        .signature(any_sig())
        .new()
        .unwrap();
    let definition = define(&mut builder, declared.clone());
    let spec = builder
        .specialize()
        .staged_func(sf)
        .definition(definition)
        .new()
        .unwrap();
    let mut stage = builder.finalize().unwrap();
    let param = SSAValue::from(entry.expect_info(&stage).arguments()[0]);

    Rewriter::new(&mut stage)
        .set_ssa_type(param, TestType::I64)
        .unwrap();

    assert_eq!(param.expect_info(&stage).ty(), &TestType::I64);
    assert_eq!(spec.expect_info(&stage).signature(&stage), Some(&declared));
    assert_eq!(verify_derived(&stage), Ok(()));
}
