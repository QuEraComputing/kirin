//! A statement whose dialect the language does not contain has no `Embed`
//! route into it.
use kirin::prelude::*;
use kirin_arith::{Arith, ArithType, ArithValue};
use kirin_constant::Constant;
use kirin_wildcard::rewrite_rule;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect)]
#[kirin(type = ArithType)]
enum OnlyConstants {
    #[wraps]
    Constant(Constant<ArithValue, ArithType>),
}

#[rewrite_rule(language = OnlyConstants)]
fn rule() {
    let r = match_stmt![Arith::neg(x)];
    replace!(r, x)
}

fn main() {}
