use kirin_array::Array;
use kirin_chumsky::HasParser;
use kirin_derive_chumsky::PrettyPrint;
use kirin_function::Lexical;
use kirin_interpreter::Interpretable;
use kirin_ir::Dialect;
use kirin_struct::Struct;
use kirin_test_types::PointArrayType;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect, HasParser, PrettyPrint, Interpretable)]
#[wraps]
#[kirin(type = PointArrayType, crate = kirin_ir)]
#[chumsky(crate = kirin_chumsky)]
#[pretty(crate = kirin_prettyless)]
pub enum PointArrayLanguage {
    Lexical(Lexical<PointArrayType>),
    #[chumsky(format = "struct")]
    Struct(Struct<PointArrayType>),
    #[chumsky(format = "array")]
    Array(Array<PointArrayType>),
}
