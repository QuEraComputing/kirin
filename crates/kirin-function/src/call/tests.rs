use super::*;
use kirin::ir::{
    HasArguments, HasBlocks, HasCFG, HasResults, HasSuccessors, IsConstant, IsPure, IsSpeculatable,
    IsTerminator, TestSSAValue,
};
use kirin_test_types::UnitType;

fn make_call(num_args: usize) -> CallNamed<UnitType> {
    CallNamed {
        target: Symbol::from(42usize),
        args: (0..num_args).map(|i| TestSSAValue(i).into()).collect(),
        results: vec![TestSSAValue(100).into()],
        compile_stage: None,
        marker: std::marker::PhantomData,
    }
}

#[test]
fn not_terminator() {
    assert!(!make_call(0).is_terminator());
}

#[test]
fn not_pure() {
    assert!(!make_call(0).is_pure());
}

#[test]
fn not_constant() {
    assert!(!make_call(0).is_constant());
}

#[test]
fn not_speculatable() {
    assert!(!make_call(0).is_speculatable());
}

#[test]
fn has_one_result() {
    assert_eq!(make_call(0).results().count(), 1);
}

#[test]
fn no_successors() {
    assert_eq!(make_call(0).successors().count(), 0);
}

#[test]
fn no_blocks() {
    assert_eq!(make_call(0).blocks().count(), 0);
}

#[test]
fn no_cfgs() {
    assert_eq!(make_call(0).cfgs().count(), 0);
}

#[test]
fn target_accessor() {
    let call = make_call(0);
    assert_eq!(call.target(), Symbol::from(42usize));
}

#[test]
fn args_accessor_multiple() {
    let call = make_call(3);
    let args: Vec<_> = call.arguments().copied().collect();
    assert_eq!(args.len(), 3);
    assert_eq!(args[0], TestSSAValue(0).into());
    assert_eq!(args[1], TestSSAValue(1).into());
    assert_eq!(args[2], TestSSAValue(2).into());
}

#[test]
fn results_accessor() {
    let call = make_call(0);
    let results: Vec<_> = call.results().copied().collect();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0], TestSSAValue(100).into());
}

#[test]
fn arguments_matches_args() {
    let call = make_call(2);
    let args: Vec<_> = call.arguments().copied().collect();
    assert_eq!(args.len(), 2);
    assert_eq!(args[0], TestSSAValue(0).into());
    assert_eq!(args[1], TestSSAValue(1).into());
}

#[test]
fn returns_types_results_from_callee_signature() {
    use kirin::ir::{BuilderStageInfo, SSAValue, Signature};
    use kirin_test_types::SimpleType;

    let sig = Signature::new().returns_each([SimpleType::I32, SimpleType::F64]);
    let mut stage = BuilderStageInfo::<Call<SimpleType>>::default();
    let call = Call::<SimpleType>::build(&mut stage)
        .named(Symbol::from(42usize))
        .returns(sig.rets().iter().cloned())
        .insert();
    let types: Vec<_> = call
        .results
        .iter()
        .map(|&r| stage.ssa_arena()[SSAValue::from(r)].ty().cloned())
        .collect();
    assert_eq!(types, vec![Some(SimpleType::I32), Some(SimpleType::F64)]);
}

#[test]
fn explicit_types_replace_named_results() {
    let mut stage = BuilderStageInfo::<Call<UnitType>>::default();
    let target = stage.symbol_table_mut().intern("callee".into());
    let call = Call::<UnitType>::build(&mut stage)
        .named(target)
        .named_results(["ignored"])
        .returns([UnitType, UnitType])
        .insert();
    let stage = stage.finalize().unwrap();
    assert_eq!(call.results.len(), 2);
    for result in call.results {
        assert_eq!(SSAValue::from(result).expect_info(&stage).name(), None);
    }
}

#[test]
fn named_results_keep_order_owner_and_placeholder_type() {
    let mut stage = BuilderStageInfo::<Call<UnitType>>::default();
    let target = stage.symbol_table_mut().intern("callee".into());
    let names = ["left".to_owned(), "right".to_owned()];
    let call = Call::<UnitType>::build(&mut stage)
        .named(target)
        .results(1)
        .named_results(&names)
        .insert();
    let stage = stage.finalize().unwrap();
    assert_eq!(call.results.len(), names.len());
    for (i, result) in call.results.into_iter().enumerate() {
        let info = SSAValue::from(result).expect_info(&stage);
        assert_eq!(
            stage.symbol_table().resolve(info.name().unwrap()),
            Some(&names[i])
        );
        assert_eq!(info.kind(), &SSAKind::Result(call.id, i));
        assert_eq!(info.ty(), &UnitType);
    }
}

#[test]
fn explicit_count_replaces_names_and_empty_names_give_no_results() {
    let mut stage = BuilderStageInfo::<Call<UnitType>>::default();
    let target = stage.symbol_table_mut().intern("callee".into());
    let empty = Call::<UnitType>::build(&mut stage)
        .named(target)
        .named_results(std::iter::empty::<String>())
        .insert();
    assert!(empty.results.is_empty());

    let call = Call::<UnitType>::build(&mut stage)
        .named(target)
        .named_results(["ignored"])
        .results(2)
        .insert();
    let stage = stage.finalize().unwrap();
    assert_eq!(call.results.len(), 2);
    for result in call.results {
        assert_eq!(SSAValue::from(result).expect_info(&stage).name(), None);
    }
}
