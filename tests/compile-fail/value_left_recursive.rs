use kirin::prelude::*;

#[derive(Debug, Clone, PartialEq, HasParser)]
#[chumsky(value)]
enum Ty {
    #[chumsky(format = "int")]
    Int,
    #[chumsky(format = "{0} -> {1}")]
    Function(Box<Ty>, Box<Ty>),
}

#[derive(Debug, Clone, PartialEq, HasParser)]
#[chumsky(value, format = "{items} {next}")]
struct Items {
    items: Vec<i64>,
    next: Vec<Items>,
}

fn main() {}
