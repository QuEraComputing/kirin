//! Statements whose syntax binds no fields: the derived AST is an empty
//! tuple (`Ast::Pop()`), and emission must match it as one.

use kirin::prelude::*;
use kirin_arith::ArithType;
use kirin_test_utils::roundtrip;

#[derive(Debug, Clone, PartialEq, Dialect, HasParser, PrettyPrint)]
#[kirin(type = ArithType)]
enum Commands {
    #[chumsky(format = "$pop")]
    Pop,
    #[chumsky(format = "$nop")]
    Nop(#[kirin(default)] u32),
    #[chumsky(format = "$push {count}")]
    Push { count: u32 },
}

#[derive(Debug, Clone, PartialEq, Dialect, HasParser, PrettyPrint)]
#[kirin(type = ArithType)]
#[chumsky(format = "$barrier")]
struct Barrier;

#[test]
fn emits_a_unit_variant_from_its_empty_tuple_ast() {
    let (stage, statement) = roundtrip::emit_statement::<Commands>("pop", &[]);
    assert_eq!(statement.definition(&stage), &Commands::Pop);
    assert_eq!(roundtrip::render_statement(&stage, statement), "pop");
}

#[test]
fn emits_a_tuple_variant_whose_fields_are_all_defaulted() {
    let (stage, statement) = roundtrip::emit_statement::<Commands>("nop", &[]);
    assert_eq!(statement.definition(&stage), &Commands::Nop(0));
    assert_eq!(roundtrip::render_statement(&stage, statement), "nop");
}

#[test]
fn emits_a_unit_struct_from_its_empty_tuple_ast() {
    let (stage, statement) = roundtrip::emit_statement::<Barrier>("barrier", &[]);
    assert_eq!(statement.definition(&stage), &Barrier);
    assert_eq!(roundtrip::render_statement(&stage, statement), "barrier");
}
