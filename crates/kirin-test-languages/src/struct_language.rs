use kirin_chumsky::HasParser;
use kirin_derive_chumsky::PrettyPrint;
use kirin_function::Lexical;
use kirin_interpreter::Interpretable;
use kirin_ir::Dialect;
use kirin_struct::Struct;
use kirin_test_types::StructTestType;

#[derive(Clone, Debug, PartialEq, Eq, Hash, Dialect, HasParser, PrettyPrint, Interpretable)]
#[wraps]
#[kirin(type = StructTestType, crate = kirin_ir)]
#[chumsky(crate = kirin_chumsky)]
#[pretty(crate = kirin_prettyless)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum StructLanguage {
    Lexical(Lexical<StructTestType>),
    #[chumsky(format = "struct")]
    Struct(Struct<StructTestType>),
}
