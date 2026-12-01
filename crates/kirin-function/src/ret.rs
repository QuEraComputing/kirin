use kirin::prelude::*;
use kirin_wildcard::RewriteDialect;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect, RewriteDialect, HasParser, PrettyPrint)]
#[kirin(terminator, builders, type = T)]
#[chumsky(format = "$ret[ {values}]")]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Return<T: CompileTimeValue> {
    pub(crate) values: Vec<SSAValue>,
    #[kirin(default)]
    marker: std::marker::PhantomData<T>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use kirin::ir::{
        HasArguments, HasBlocks, HasCFG, HasResults, HasSuccessors, IsConstant, IsPure,
        IsSpeculatable, IsTerminator, TestSSAValue,
    };
    use kirin_test_types::UnitType;

    fn make_return() -> Return<UnitType> {
        Return {
            values: vec![TestSSAValue(0).into()],
            marker: std::marker::PhantomData,
        }
    }

    #[test]
    fn is_terminator() {
        assert!(make_return().is_terminator());
    }

    #[test]
    fn not_pure() {
        assert!(!make_return().is_pure());
    }

    #[test]
    fn not_constant() {
        assert!(!make_return().is_constant());
    }

    #[test]
    fn not_speculatable() {
        assert!(!make_return().is_speculatable());
    }

    #[test]
    fn has_one_argument() {
        let ret = make_return();
        let args: Vec<_> = ret.arguments().copied().collect();
        assert_eq!(args.len(), 1);
        assert_eq!(args[0], TestSSAValue(0).into());
    }

    #[test]
    fn has_no_arguments_when_void() {
        let ret = Return::<UnitType> {
            values: vec![],
            marker: std::marker::PhantomData,
        };
        assert_eq!(ret.arguments().count(), 0);
    }

    #[test]
    fn no_results() {
        assert_eq!(make_return().results().count(), 0);
    }

    #[test]
    fn no_successors() {
        assert_eq!(make_return().successors().count(), 0);
    }

    #[test]
    fn no_blocks() {
        assert_eq!(make_return().blocks().count(), 0);
    }

    #[test]
    fn no_cfgs() {
        assert_eq!(make_return().cfgs().count(), 0);
    }

    #[test]
    fn clone_eq() {
        let ret = make_return();
        assert_eq!(ret, ret.clone());
    }

    #[test]
    fn debug_contains_return() {
        let dbg = format!("{:?}", make_return());
        assert!(
            dbg.contains("Return"),
            "debug should contain 'Return': {dbg}"
        );
    }

    #[test]
    fn values_field() {
        let ret = make_return();
        assert_eq!(ret.values.len(), 1);
        assert_eq!(ret.values[0], TestSSAValue(0).into());
    }
}
