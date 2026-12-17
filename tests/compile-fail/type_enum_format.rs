use kirin::prelude::*;

#[derive(Debug, Clone, PartialEq, HasParser, PrettyPrint)]
enum Shape {
    #[chumsky(format = "unit")]
    Unit,
    #[chumsky(format = "Map{{ {from} -> {too} }}")]
    Map { from: i64, to: i64 },
}

fn main() {}
