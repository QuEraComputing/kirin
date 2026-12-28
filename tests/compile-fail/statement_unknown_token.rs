use kirin::prelude::*;
use kirin_arith::ArithType;

#[derive(Debug, Clone, PartialEq, Dialect, HasParser)]
#[kirin(type = ArithType)]
#[chumsky(format = "$op + {value}")]
struct Op {
    value: i64,
}

fn main() {}
