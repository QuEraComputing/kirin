//! A single value where the statement has a list field, or a list `[..]`
//! where it has a single value, does not fit the statement's constructor.
use kirin::prelude::*;
use kirin_arith::Arith;
use kirin_function::Return;
use kirin_test_languages::GraphFunctionLanguage as L;
use kirin_wildcard::rewrite_rule;

#[rewrite_rule(language = L)]
fn single_value_for_a_list() {
    let a = match_stmt![Arith::neg(x)];
    let r = match_stmt![Arith::neg(a)];
    let k @ () = match_stmt![Return::r#return(r)];
    rewrite!(k, {
        replace!(r, x);
    })
}

#[rewrite_rule(language = L)]
fn list_for_a_single_value() {
    let r = match_stmt![Arith::neg([x])];
    replace!(r, x)
}

fn main() {}
