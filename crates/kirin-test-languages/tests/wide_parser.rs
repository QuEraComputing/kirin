//! A flat enum with 65 alternatives used to overflow rustc's default
//! layout query depth during code generation. This must actually parse
//! statements, since cargo check alone misses the regression.
#![cfg(all(feature = "parser", feature = "simple-language"))]

use kirin_chumsky::{HasParser, parse_ast};
use kirin_ir::Dialect;
use kirin_test_languages::SimpleType;

macro_rules! wide_parser {
    ($($op:ident),* $(,)?) => {
        #[derive(Debug, Clone, PartialEq, Dialect, HasParser)]
        #[kirin(type = SimpleType, crate = kirin_ir)]
        #[chumsky(crate = kirin_chumsky)]
        enum Wide {
            #[chumsky(format = "$pick ({value})")]
            First { value: u32 },
            $(
                #[chumsky(format = "$skip ({value})")]
                $op { value: u32 },
            )*
            #[chumsky(format = "$pick ({value})")]
            Later { value: u32 },
            #[chumsky(format = "$pick ({left}, {right})")]
            Last { left: u32, right: u32 },
        }
    };
}

wide_parser!(
    V01, V02, V03, V04, V05, V06, V07, V08, V09, V10, V11, V12, V13, V14, V15, V16, V17, V18, V19,
    V20, V21, V22, V23, V24, V25, V26, V27, V28, V29, V30, V31, V32, V33, V34, V35, V36, V37, V38,
    V39, V40, V41, V42, V43, V44, V45, V46, V47, V48, V49, V50, V51, V52, V53, V54, V55, V56, V57,
    V58, V59, V60, V61, V62,
);

#[test]
fn preserves_declaration_order_and_final_alternative() {
    assert_eq!(
        parse_ast::<Wide>("pick (4)").unwrap(),
        WideAST::First { value: 4 }
    );
    assert_eq!(
        parse_ast::<Wide>("pick (9, 10)").unwrap(),
        WideAST::Last { left: 9, right: 10 }
    );
}

#[test]
fn reports_the_furthest_failure() {
    let errors = parse_ast::<Wide>("pick (4, invalid)").unwrap_err();
    assert_eq!(errors[0].span.into_range(), 9..16);
}
