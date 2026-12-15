use kirin::parsers::HasParser;

#[derive(Debug, Clone, PartialEq, HasParser)]
#[chumsky(value, isolated, format = "m {bytes}")]
struct Memory {
    bytes: u64,
}

fn main() {}
