//! Recursion across dialect boundaries, including host-only operations.
//! Both nested parsers receive the outer language's recursive handle.
use kirin::prelude::*;
use kirin_arith::ArithType;
use kirin_test_languages::GraphFunctionLanguage as Graph;

#[derive(Clone, Debug, PartialEq, Dialect, HasParser, PrettyPrint)]
#[kirin(type = ArithType)]
pub(super) enum Branch {
    #[chumsky(format = "$fork {left} else {right}")]
    Fork { left: DiGraph, right: DiGraph },
    #[chumsky(format = "$scope {body}")]
    Scope { body: Block },
}

#[derive(Clone, Debug, PartialEq, Dialect, HasParser, PrettyPrint)]
#[kirin(type = ArithType)]
pub(super) enum Language {
    #[wraps]
    Graph(Graph),
    #[wraps]
    Branch(Branch),
}

// The host can add syntax anywhere, including below a wrapped child dialect.
#[derive(Clone, Debug, PartialEq, Dialect, HasParser, PrettyPrint)]
#[kirin(type = ArithType)]
pub(super) enum Host {
    #[wraps]
    Base(Language),
    #[chumsky(format = "$group {body}")]
    Group { body: DiGraph },
}
