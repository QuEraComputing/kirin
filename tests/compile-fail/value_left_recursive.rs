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

#[derive(Debug, Clone, PartialEq, HasParser)]
#[chumsky(value, format = "{padding} {next}")]
struct EmptyArrayPrefix {
    padding: [i64; 0],
    next: Vec<Self>,
}

#[derive(Debug, Clone, PartialEq, HasParser)]
#[chumsky(value, format = "{items}")]
struct StrictItems {
    #[chumsky(with = kirin::parsers::StrictList::<1>)]
    items: Vec<Self>,
}

#[derive(Debug, Clone, PartialEq, HasParser)]
#[chumsky(value, format = "{items}")]
struct DefaultStrictItems {
    #[chumsky(with = kirin::parsers::StrictList)]
    items: Vec<Self>,
}

fn main() {}
