//! Small architecture-shaped fixture, not a production architecture dialect.
use crate::GraphFunctionLanguage;
use kirin_arith::ArithType;
use kirin_ir::{Dialect, ModuleSymbolRef, Symbol};

#[derive(Clone, Debug, PartialEq, Dialect)]
#[kirin(type = ArithType, crate = kirin_ir)]
#[cfg_attr(feature = "parser", derive(kirin_chumsky::HasParser))]
#[cfg_attr(feature = "pretty", derive(kirin_derive_chumsky::PrettyPrint))]
#[cfg_attr(feature = "parser", chumsky(crate = kirin_chumsky))]
#[cfg_attr(feature = "pretty", pretty(crate = kirin_prettyless))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ModuleSymbolLanguage {
    #[cfg_attr(
        any(feature = "parser", feature = "pretty"),
        chumsky(format = "zone {name}")
    )]
    Zone {
        #[kirin(module_symbol)]
        name: Symbol,
    },
    #[cfg_attr(
        any(feature = "parser", feature = "pretty"),
        chumsky(format = "code {name}")
    )]
    Code {
        #[kirin(module_symbol)]
        name: Symbol,
    },
    #[cfg_attr(
        any(feature = "parser", feature = "pretty"),
        chumsky(format = "use_zone {target}")
    )]
    UseZone { target: ModuleSymbolRef },
    #[wraps]
    Other(GraphFunctionLanguage),
}

impl From<GraphFunctionLanguage> for ModuleSymbolLanguage {
    fn from(value: GraphFunctionLanguage) -> Self {
        Self::Other(value)
    }
}
