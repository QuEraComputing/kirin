// A type alias hides `Box` from the derive, so the wrapper delegates to the
// alias's target, `Box<Inner>`, which implements no dialect traits.
use kirin::ir::{HasArguments, SSAValue};

#[derive(HasArguments)]
#[kirin(type = kirin_test_languages::SimpleType)]
struct Inner {
    arg: SSAValue,
}

type BoxedInner = Box<Inner>;

#[derive(HasArguments)]
#[kirin(type = kirin_test_languages::SimpleType)]
#[wraps]
enum Outer {
    Inner(BoxedInner),
}

fn main() {}
