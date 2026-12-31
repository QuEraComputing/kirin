use kirin::prelude::*;

#[derive(Debug, Clone, PartialEq, HasParser, PrettyPrint)]
#[chumsky(value, format = "entry[limit {limit}] {name}")]
struct Entry {
    limit: Option<u32>,
    name: String,
}

fn main() {}
