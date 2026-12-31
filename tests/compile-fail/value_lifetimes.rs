use kirin::parsers::{HasParser, SymbolName};

#[derive(Debug, Clone, PartialEq, HasParser)]
#[chumsky(value, format = "{first} {second}")]
struct Two<'a, 'b> {
    first: SymbolName<'a>,
    second: SymbolName<'b>,
}

fn main() {}
