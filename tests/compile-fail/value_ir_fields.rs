use kirin::ir::{SSAValue, Symbol};
use kirin::parsers::HasParser;

#[derive(Debug, Clone, PartialEq, HasParser)]
#[chumsky(value, format = "{arg} {name}")]
struct Use {
    arg: SSAValue,
    name: Symbol,
}

fn main() {}
