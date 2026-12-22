//! `#[derive(Dialect)]`: the generated `Kind` types and `same_statement`.

use std::{collections::HashMap, fmt::Debug};

use kirin::prelude::*;
use kirin_test_languages::SimpleType;
use kirin_test_utils::UnitType;

/// A leaf dialect with one statement per kind of field `same_statement` handles.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect)]
#[kirin(type = UnitType)]
enum Statements {
    Neg {
        x: SSAValue,
        result: ResultValue,
    },
    Scale {
        x: SSAValue,
        factor: i64,
        result: ResultValue,
    },
    Pack {
        xs: Vec<SSAValue>,
        result: ResultValue,
    },
    Global {
        name: Symbol,
        result: ResultValue,
    },
    Maybe {
        name: Option<Symbol>,
        x: Option<SSAValue>,
    },
    Names {
        names: Vec<Symbol>,
    },
}

/// A one-statement dialect.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect)]
#[kirin(type = UnitType)]
struct Constant {
    value: i64,
    result: ResultValue,
}

/// A struct wrapping another dialect.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect)]
#[kirin(type = UnitType)]
#[wraps]
struct Wrapped(Statements);

/// A language mixing wrapped dialects, a wrapper with a side field, and a
/// statement of its own.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect)]
#[kirin(type = UnitType)]
enum Language {
    #[wraps]
    Statements(Statements),
    #[wraps]
    Constant(Constant),
    Tagged {
        #[wraps]
        inner: Constant,
        tag: u8,
    },
    Nop,
}

/// A generic leaf dialect, whose type parameter is not `Copy` for
/// `SimpleType`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect)]
#[kirin(type = T)]
enum Cast<T: CompileTimeValue> {
    To {
        x: SSAValue,
        ty: T,
        result: ResultValue,
    },
}

/// A generic language: its kind enum names `Cast<T>`'s kind, so it is
/// generic over `T` too.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect)]
#[kirin(type = T)]
#[wraps]
enum GenericLanguage<T: CompileTimeValue> {
    Cast(Cast<T>),
}

/// A generic language with a wrapped dialect, a statement of its own, and
/// a hidden variant, which has no kind.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect)]
#[kirin(type = T)]
enum HiddenLanguage<T: CompileTimeValue> {
    #[wraps]
    Cast(Cast<T>),
    Nop,
    #[doc(hidden)]
    __Phantom(std::marker::PhantomData<T>),
}

#[derive(Debug, Clone, Dialect)]
#[kirin(type = UnitType)]
struct Tagged<T: Clone + Debug> {
    tag: T,
    operand: SSAValue,
}

// This dialect only needs operand equality outside the rewrite matcher.
impl<T: Clone + Debug> PartialEq for Tagged<T> {
    fn eq(&self, other: &Self) -> bool {
        self.operand == other.operand
    }
}

#[test]
fn matching_adds_the_equality_bound_for_generic_attributes() {
    let make = |tag, operand| Tagged {
        tag,
        operand: ssa(operand),
    };
    assert!(same(&make("a", 0), &make("a", 1)));
    assert!(!same(&make("a", 0), &make("b", 1)));
}

fn ssa(id: usize) -> SSAValue {
    TestSSAValue(id).into()
}

fn result(id: usize) -> ResultValue {
    TestSSAValue(id).into()
}

fn neg(x: usize, r: usize) -> Statements {
    Statements::Neg {
        x: ssa(x),
        result: result(r),
    }
}

fn scale(factor: i64) -> Statements {
    Statements::Scale {
        x: ssa(0),
        factor,
        result: result(1),
    }
}

fn constant(value: i64) -> Constant {
    Constant {
        value,
        result: result(0),
    }
}

/// Operand fields compared by how many values each holds.
fn same_len(a: &[SSAValue], b: &[SSAValue]) -> bool {
    a.len() == b.len()
}

/// `same_statement` with symbols compared by `==`.
fn same<L: StatementEquivalence>(a: &L, b: &L) -> bool {
    a.same_statement(b, &mut |a, b| a == b, &mut same_len)
}

#[test]
fn kind_names_the_statement_kind_and_ignores_its_fields() {
    assert_eq!(neg(0, 1).kind(), StatementsKind::Neg);
    assert_eq!(neg(0, 1).kind(), neg(2, 3).kind());
    assert_eq!(scale(2).kind(), StatementsKind::Scale);
    assert_ne!(neg(0, 1).kind(), scale(2).kind());
    assert_eq!(constant(1).kind(), ConstantKind);
}

#[test]
fn a_wrapper_kind_holds_the_wrapped_kind() {
    assert_eq!(Wrapped(neg(0, 1)).kind(), StatementsKind::Neg);
    assert_eq!(
        Language::Statements(neg(0, 1)).kind(),
        LanguageKind::Statements(StatementsKind::Neg)
    );
    assert_ne!(
        Language::Statements(neg(0, 1)).kind(),
        Language::Statements(scale(2)).kind()
    );
    assert_eq!(
        Language::Constant(constant(1)).kind(),
        LanguageKind::Constant(ConstantKind)
    );
    // The same wrapped kind under two variants is two kinds.
    let tagged = Language::Tagged {
        inner: constant(1),
        tag: 0,
    };
    assert_eq!(tagged.kind(), LanguageKind::Tagged(ConstantKind));
    assert_ne!(tagged.kind(), Language::Constant(constant(1)).kind());
    assert_eq!(Language::Nop.kind(), LanguageKind::Nop);
}

#[test]
fn kinds_key_a_hash_map_and_print_their_path() {
    let mut rules: HashMap<LanguageKind, &str> = HashMap::new();
    rules.insert(LanguageKind::Statements(StatementsKind::Neg), "double_neg");
    rules.insert(LanguageKind::Nop, "drop_nop");
    assert_eq!(rules[&Language::Statements(neg(4, 5)).kind()], "double_neg");
    assert_eq!(rules[&Language::Nop.kind()], "drop_nop");
    assert!(!rules.contains_key(&Language::Statements(scale(2)).kind()));

    assert_eq!(
        format!("{:?}", LanguageKind::Statements(StatementsKind::Neg)),
        "Statements(Neg)"
    );
    assert_eq!(format!("{:?}", LanguageKind::Nop), "Nop");
}

#[test]
fn a_generic_kind_is_copy_without_its_parameter_being_copy() {
    fn copy<K: Copy>(kind: K) -> (K, K) {
        (kind, kind)
    }
    let stmt = GenericLanguage::Cast(Cast::To {
        x: ssa(0),
        ty: SimpleType::I64,
        result: result(1),
    });
    let (a, b) = copy(stmt.kind());
    assert_eq!(a, GenericLanguageKind::Cast(CastKind::To));
    assert_eq!(a, b);
}

#[test]
fn same_statement_ignores_operand_and_result_ids() {
    assert!(same(&neg(0, 1), &neg(2, 3)));
    assert!(same(&constant(1), &constant(1)));
}

#[test]
fn same_statement_rejects_another_kind_of_statement() {
    assert!(!same(&neg(0, 1), &scale(2)));
    assert!(!same(&Language::Statements(neg(0, 1)), &Language::Nop));
}

#[test]
fn same_statement_compares_values_with_eq() {
    assert!(same(&scale(2), &scale(2)));
    assert!(!same(&scale(2), &scale(3)));
    assert!(!same(&constant(1), &constant(2)));
}

#[test]
fn same_statement_compares_how_many_ids_a_field_holds() {
    let pack = |ids: &[usize]| Statements::Pack {
        xs: ids.iter().copied().map(ssa).collect(),
        result: result(9),
    };
    assert!(same(&pack(&[0, 1]), &pack(&[2, 3])));
    assert!(!same(&pack(&[0, 1]), &pack(&[0, 1, 2])));

    let maybe = |x: Option<usize>| Statements::Maybe {
        name: None,
        x: x.map(ssa),
    };
    assert!(same(&maybe(Some(0)), &maybe(Some(1))));
    assert!(!same(&maybe(Some(0)), &maybe(None)));
}

#[test]
fn same_statement_compares_operand_fields_through_the_callback() {
    let pack = |ids: &[usize]| Statements::Pack {
        xs: ids.iter().copied().map(ssa).collect(),
        result: result(9),
    };
    let by_eq = &mut |a, b| a == b;
    assert!(pack(&[0, 1]).same_statement(&pack(&[2]), by_eq, &mut |_, _| true));

    // Each operand field is handed over once, a single operand as a slice
    // of one.
    let neg = |x| Statements::Neg {
        x: ssa(x),
        result: result(9),
    };
    let mut fields = Vec::new();
    let (a, b) = (neg(0), neg(1));
    assert!(a.same_statement(&b, by_eq, &mut |ours, theirs| {
        fields.push((ours.to_vec(), theirs.to_vec()));
        true
    }));
    assert_eq!(fields, [(vec![ssa(0)], vec![ssa(1)])]);
}

#[test]
fn same_statement_compares_symbols_through_the_callback() {
    // Symbols 1 and 2 stand for the same name in two symbol tables.
    let names = HashMap::from([(1, "f"), (2, "f"), (3, "g")]);
    let mut by_name = |a: Symbol, b: Symbol| names[&usize::from(a)] == names[&usize::from(b)];
    let global = |id: usize| Statements::Global {
        name: Symbol::from(id),
        result: result(0),
    };
    assert!(global(1).same_statement(&global(2), &mut by_name, &mut same_len));
    assert!(!global(1).same_statement(&global(3), &mut by_name, &mut same_len));

    let maybe = |id: Option<usize>| Statements::Maybe {
        name: id.map(Symbol::from),
        x: None,
    };
    assert!(maybe(Some(1)).same_statement(&maybe(Some(2)), &mut by_name, &mut same_len));
    assert!(!maybe(Some(1)).same_statement(&maybe(Some(3)), &mut by_name, &mut same_len));
    assert!(!maybe(Some(1)).same_statement(&maybe(None), &mut by_name, &mut same_len));
    assert!(maybe(None).same_statement(&maybe(None), &mut by_name, &mut same_len));

    let list = |ids: &[usize]| Statements::Names {
        names: ids.iter().copied().map(Symbol::from).collect(),
    };
    assert!(list(&[1, 3]).same_statement(&list(&[2, 3]), &mut by_name, &mut same_len));
    assert!(!list(&[1, 3]).same_statement(&list(&[3, 1]), &mut by_name, &mut same_len));
    assert!(!list(&[1]).same_statement(&list(&[1, 3]), &mut by_name, &mut same_len));
}

#[test]
fn same_statement_delegates_through_wrappers() {
    assert!(same(&Wrapped(neg(0, 1)), &Wrapped(neg(2, 3))));
    assert!(!same(&Wrapped(scale(2)), &Wrapped(scale(3))));
    assert!(same(
        &Language::Constant(constant(1)),
        &Language::Constant(constant(1))
    ));
    assert!(!same(
        &Language::Constant(constant(1)),
        &Language::Constant(constant(2))
    ));
}

#[test]
fn same_statement_compares_a_wrappers_side_fields() {
    let tagged = |value: i64, tag: u8| Language::Tagged {
        inner: constant(value),
        tag,
    };
    assert!(same(&tagged(1, 0), &tagged(1, 0)));
    assert!(!same(&tagged(1, 0), &tagged(1, 1)));
    assert!(!same(&tagged(1, 0), &tagged(2, 0)));
}

#[test]
fn hidden_variants_have_no_kind_beside_wrapped_kinds() {
    let cast = || {
        HiddenLanguage::Cast(Cast::To {
            x: ssa(0),
            ty: SimpleType::I64,
            result: result(1),
        })
    };
    assert_eq!(cast().kind(), HiddenLanguageKind::Cast(CastKind::To));
    assert_eq!(
        HiddenLanguage::<SimpleType>::Nop.kind(),
        HiddenLanguageKind::Nop
    );
    assert_ne!(cast().kind(), HiddenLanguage::Nop.kind());
    assert!(same(&cast(), &cast()));
    assert!(!same(&cast(), &HiddenLanguage::Nop));
}
