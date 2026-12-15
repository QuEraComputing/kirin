use kirin::parsers::HasParser;

#[derive(Debug, Clone, PartialEq, HasParser)]
#[chumsky(value)]
enum Note {
    #[wraps]
    #[chumsky(format = "a {0}")]
    Wrapped(u64),
    #[chumsky(format = "b {count}")]
    Counted {
        #[kirin(default)]
        count: u64,
    },
}

fn main() {}
