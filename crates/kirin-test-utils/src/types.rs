//! Checks for the static constructors of `kirin-types`.

use kirin_types::{IndexKind, Kind, KindValue, StaticSig};

/// Asserts that `con`, applied to the sample `args`, evaluates consistently
/// with its signature: `args` must match the signature's argument kinds, and
/// a value `eval` returns must have the signature's result kind.
///
/// # Panics
///
/// Panics if a check fails, or if `con` takes a list: a [`KindValue`] cannot
/// hold one, so such a constructor is never evaluated.
pub fn assert_eval_matches_signature<S, C>(con: &C, args: &[KindValue<S::T>])
where
    S: IndexKind,
    C: StaticSig<S>,
{
    let sig = con.signature();
    assert_eq!(
        args.len(),
        sig.args.len(),
        "`{con}` takes {} arguments, but the sample has {}",
        sig.args.len(),
        args.len()
    );
    for (arg, expected) in args.iter().zip(&sig.args) {
        let Kind::Base(expected) = expected else {
            panic!("`{con}` takes a list of kind `{expected}`, so it is never evaluated");
        };
        assert_eq!(
            arg.kind::<S>(),
            *expected,
            "the sample argument {arg:?} of `{con}` has the wrong kind"
        );
    }
    if let Some(value) = con.eval(args) {
        assert_eq!(
            value.kind::<S>(),
            sig.result,
            "`{con}` evaluates {args:?} to {value:?}, which isn't of its result kind"
        );
    }
}
