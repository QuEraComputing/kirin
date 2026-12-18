use kirin::prelude::*;

#[derive(Debug, Clone, PartialEq, HasParser, PrettyPrint)]
enum Shape {
    #[chumsky(format = "Map{{ {from} -> {to} }}")]
    Map { from: i64, to: i64 },
}

fn main() {}
