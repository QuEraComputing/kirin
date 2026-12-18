//! The parser's errors point at the offending argument: here a hole, which
//! is not a statement matched before the rewrite.
//!
//! The macro then emits only the error, so the imports go unused.
#![allow(unused_imports)]

use kirin_arith::Arith;
use kirin_test_languages::GraphFunctionLanguage as L;
use kirin_wildcard::rewrite_rule;

#[rewrite_rule(language = L)]
fn rule() {
    let r = match_stmt![Arith::neg(x)];
    erase!(x)
}

fn main() {}
