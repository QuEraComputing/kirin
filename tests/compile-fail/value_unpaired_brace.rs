use kirin::parsers::HasParser;

#[derive(Debug, Clone, PartialEq, HasParser)]
#[chumsky(value, format = "func {n} {{")]
struct Header {
    n: u64,
}

fn main() {}
