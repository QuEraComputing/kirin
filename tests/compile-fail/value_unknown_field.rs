use kirin::prelude::*;

#[derive(Debug, Clone, PartialEq, HasParser)]
#[chumsky(value)]
enum Shape {
    #[chumsky(format = "unit")]
    Unit,
    #[chumsky(format = "Map[[{from} -> {too}]]")]
    Map { from: i64, to: i64 },
}

fn main() {}
