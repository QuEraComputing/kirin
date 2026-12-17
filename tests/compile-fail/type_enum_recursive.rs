use kirin::prelude::*;

#[derive(Debug, Clone, PartialEq, HasParser, PrettyPrint)]
enum Ty {
    #[chumsky(format = "int")]
    Int,
    #[chumsky(format = "ptr[[{0}]]")]
    Ptr(Box<Ty>),
}

fn main() {}
