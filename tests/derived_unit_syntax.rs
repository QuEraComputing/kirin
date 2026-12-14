use kirin::prelude::*;
use kirin_arith::ArithType;
use kirin_test_utils::roundtrip;

#[derive(Debug, Clone, PartialEq, Dialect, HasParser, PrettyPrint)]
#[kirin(type = ArithType)]
enum Commands {
    #[chumsky(format = "$pop")]
    Pop,
    #[chumsky(format = "$push {count}")]
    Push { count: u32 },
}

#[test]
fn emits_a_unit_variant_from_its_empty_tuple_ast() {
    let (stage, statement) = roundtrip::emit_statement::<Commands>("pop", &[]);
    assert_eq!(statement.definition(&stage), &Commands::Pop);
    assert_eq!(roundtrip::render_statement(&stage, statement), "pop");
}
