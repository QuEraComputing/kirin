use kirin::prelude::*;
use kirin_arith::ArithType;

type Limit = Option<u32>;

#[derive(Debug, Clone, PartialEq, Dialect, HasParser)]
#[kirin(type = ArithType, crate = kirin::ir)]
#[chumsky(format = "$retry {limit}")]
struct Retry {
    limit: Limit,
}

fn main() {}
