use kirin::prelude::*;

#[derive(Debug, Clone, PartialEq, HasParser)]
#[chumsky(value)]
enum Ty {
    #[chumsky(format = "int")]
    Int,
    #[chumsky(format = "ptr[[{0}]]")]
    Ptr(Box<Ty>),
}

fn main() {}
