mod common;

use std::collections::HashMap;

use common::{Fixture, int, universal};
use kirin_ir::{Arena, Function, Symbol};
use kirin_types::{
    Callee, FunctionSig, Implicit, IntKind, IntStaticCon, KindError, SigContext, SigError,
    StatementSig, StaticTerm, TypeSig,
};

/// `∀n:int. n ≥ 1 ⊃ [int(n), int(n)] ⇒ ∃k:int. k ≥ n ∧ [int(k)]`
fn callee_sig(f: &mut Fixture) -> TypeSig<IntKind> {
    let (n, one) = (f.bound(0), f.lit(1));
    let guard = f.int_con(IntStaticCon::Geq, vec![n, one]);
    let int_n = f.int_con(IntStaticCon::IntOf, vec![n]);
    // under the existential too: `n` is Bound(1) and `k` is Bound(0)
    let (n, k) = (f.bound(1), f.bound(0));
    let assert = f.int_con(IntStaticCon::Geq, vec![k, n]);
    let int_k = f.int_con(IntStaticCon::IntOf, vec![k]);
    TypeSig {
        quantifiers: vec![int()],
        guards: vec![guard],
        args: vec![int_n, int_n],
        existentials: vec![int()],
        asserts: vec![assert],
        results: vec![int_k],
    }
}

/// Two distinct function ids.
fn functions() -> (Function, Function) {
    let mut arena: Arena<Function, ()> = Arena::default();
    (arena.alloc(()), arena.alloc(()))
}

#[test]
fn a_call_packs_the_arguments_and_results_into_one_entry_each() {
    let mut f = Fixture::new();
    let sig = callee_sig(&mut f);
    assert_eq!(f.statics.check_sig(&sig), Ok(()));
    let (g, _) = functions();
    let signatures = HashMap::from([(
        g,
        FunctionSig {
            sig,
            implicit: vec![],
        },
    )]);
    let resolve = |_: Symbol| None;

    let call = SigContext::new(&mut f.statics, &signatures, &resolve)
        .call_sig(Callee::Function(g))
        .unwrap();
    assert!(call.blocks.is_empty());
    // a callee with no implicit quantifiers leaves no choice to its caller
    assert!(call.implicit.is_empty());
    assert_eq!(f.statics.check_statement_sig(&call), Ok(()));
    assert_eq!(
        f.statics.display_sig(&call.sig).to_string(),
        "∀a0: int. ≥(a0, 1) ⊃ [[int(a0), int(a0)]] ⇒ \
         ∃a1: int. ≥(a1, a0) ∧ [[int(a1)]]"
    );
}

#[test]
fn a_call_carries_the_callees_implicit_quantifiers_but_no_argument_for_them() {
    // pick : ∀n:int. [] ⇒ [int(n)], with `n` implicit: callers choose it
    // and write no argument for it
    let mut f = Fixture::new();
    let n = f.bound(0);
    let int_n = f.int_con(IntStaticCon::IntOf, vec![n]);
    let sig = TypeSig {
        quantifiers: vec![int()],
        guards: vec![],
        args: vec![],
        existentials: vec![],
        asserts: vec![],
        results: vec![int_n],
    };
    let (pick, _) = functions();
    let pick_sig = FunctionSig {
        sig,
        implicit: vec![Implicit {
            quantifier: 0,
            ty: int_n,
        }],
    };
    let signatures = HashMap::from([(pick, pick_sig.clone())]);
    let resolve = |_: Symbol| None;

    let call = SigContext::new(&mut f.statics, &signatures, &resolve)
        .call_sig(Callee::Function(pick))
        .unwrap();
    assert_eq!(
        f.statics.display_sig(&call.sig).to_string(),
        "∀a0: int. [[]] ⇒ [[int(a0)]]"
    );
    // the caller inherits the choice of `n`: the call carries `pick`'s
    // implicit quantifiers, under the same quantifiers
    assert_eq!(call.implicit, pick_sig.implicit);
    assert_eq!(call.sig.quantifiers, pick_sig.sig.quantifiers);

    // the realized `fn pick(%u)` takes the implicit value as its parameter
    assert_eq!(pick_sig.realized_args(), vec![int_n]);
}

#[test]
fn implicit_parameters_come_after_the_ordinary_ones() {
    // shift : ∀a b:int. [int(a)] ⇒ [int(a + b)], with `b` implicit: the
    // realized `fn shift(%x, %u)` takes `int(a)`, then `int(b)`
    let mut f = Fixture::new();
    let (a, b) = (f.bound(1), f.bound(0));
    let int_a = f.int_con(IntStaticCon::IntOf, vec![a]);
    let int_b = f.int_con(IntStaticCon::IntOf, vec![b]);
    let sum = f.int_con(IntStaticCon::Add, vec![a, b]);
    let int_sum = f.int_con(IntStaticCon::IntOf, vec![sum]);
    let shift = FunctionSig {
        sig: TypeSig {
            quantifiers: vec![int(), int()],
            guards: vec![],
            args: vec![int_a],
            existentials: vec![],
            asserts: vec![],
            results: vec![int_sum],
        },
        implicit: vec![Implicit {
            quantifier: 1,
            ty: int_b,
        }],
    };
    assert_eq!(f.statics.check_function_sig(&shift), Ok(()));
    assert_eq!(shift.realized_args(), vec![int_a, int_b]);

    // a call keeps the quantifiers in order, so the implicit one is still
    // the second, and its type still refers to it as `Bound(0)`
    let (g, _) = functions();
    let signatures = HashMap::from([(g, shift)]);
    let resolve = |_: Symbol| None;
    let call = SigContext::new(&mut f.statics, &signatures, &resolve)
        .call_sig(Callee::Function(g))
        .unwrap();
    assert_eq!(
        call.implicit,
        vec![Implicit {
            quantifier: 1,
            ty: int_b,
        }]
    );
    assert_eq!(
        f.statics.display_sig(&call.sig).to_string(),
        "∀a0: int, a1: int. [[int(a0)]] ⇒ [[int(+(a0, a1))]]"
    );
}

#[test]
fn a_named_callee_is_resolved_first() {
    let mut f = Fixture::new();
    let sig = callee_sig(&mut f);
    let (g, unknown) = functions();
    let signatures = HashMap::from([(
        g,
        FunctionSig {
            sig: sig.clone(),
            implicit: vec![],
        },
    )]);
    let (named_g, named_unknown, nothing) = (Symbol::from(0), Symbol::from(1), Symbol::from(2));
    let resolve = move |symbol: Symbol| match usize::from(symbol) {
        0 => Some(g),
        1 => Some(unknown),
        _ => None,
    };
    let cx = SigContext::new(&mut f.statics, &signatures, &resolve);

    assert_eq!(cx.callee(Callee::Named(named_g)).map(|s| &s.sig), Ok(&sig));
    assert_eq!(
        cx.callee(Callee::Named(named_unknown)),
        Err(SigError::MissingCallee(unknown))
    );
    assert_eq!(
        cx.callee(Callee::Named(nothing)),
        Err(SigError::UnresolvedSymbol(nothing))
    );
}

#[test]
fn outside_a_program_no_callee_is_known() {
    let mut f = Fixture::new();
    let (g, _) = functions();
    let mut cx = SigContext::detached(&mut f.statics);
    assert_eq!(
        cx.call_sig(Callee::Function(g)),
        Err(SigError::MissingCallee(g))
    );
    let name = Symbol::from(0);
    assert_eq!(
        cx.callee(Callee::Named(name)),
        Err(SigError::UnresolvedSymbol(name))
    );
}

#[test]
fn implicit_quantifiers_are_checked() {
    let mut f = Fixture::new();
    let n = f.bound(0);
    let (one, int_n) = (f.lit(1), f.int_con(IntStaticCon::IntOf, vec![n]));
    let quantified = f.term(StaticTerm::Forall(int(), int_n));
    let check = |quantifier, ty| {
        let sig = universal(vec![int()], vec![], vec![], vec![]);
        let implicit = vec![Implicit { quantifier, ty }];
        let statement = StatementSig {
            sig: sig.clone(),
            blocks: vec![],
            implicit: implicit.clone(),
        };
        let checked = f.statics.check_function_sig(&FunctionSig { sig, implicit });
        assert_eq!(f.statics.check_statement_sig(&statement), checked);
        checked
    };

    assert_eq!(check(0, int_n), Ok(()));
    assert_eq!(
        check(1, int_n),
        Err(KindError::UnknownQuantifier {
            quantifier: 1,
            count: 1
        })
    );
    assert!(matches!(
        check(0, one),
        Err(KindError::KindMismatch { term, .. }) if term == one
    ));
    assert!(matches!(
        check(0, quantified),
        Err(KindError::NotPrenex { term, .. }) if term == quantified
    ));
}
