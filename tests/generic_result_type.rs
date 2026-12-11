//! A generic dialect whose result type is computed from a field of the IR type.

use kirin::prelude::*;
use kirin_arith::ArithType;
use kirin_test_utils::roundtrip;

/// `T` is both the IR type and the type of `target`, and the result's type is
/// computed from `target`. The parsed `target` must therefore be a `T`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect, HasParser)]
#[kirin(type = T)]
#[chumsky(format = "$cast {input} -> {target}")]
struct Cast<T: CompileTimeValue> {
    input: SSAValue,
    #[kirin(type = target.clone())]
    result: ResultValue,
    target: T,
}

#[test]
fn a_generic_field_of_the_ir_type_gives_the_result_its_type() {
    let operands = &[("a", ArithType::I64)];
    let (stage, statement) =
        roundtrip::emit_statement::<Cast<ArithType>>("%r = cast %a -> f64", operands);
    let cast = statement.get_info(&stage).unwrap().definition().clone();
    assert_eq!(cast.target, ArithType::F64);
    let result = cast.result.get_info(&stage).unwrap();
    assert_eq!(result.ty(), &ArithType::F64);
}
