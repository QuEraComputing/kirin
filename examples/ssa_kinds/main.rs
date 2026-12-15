//! Release probe for optional SSA kind indexing. See README.md.
#![forbid(unsafe_code)]

#[cfg(feature = "parser")]
mod probe;

#[cfg(feature = "parser")]
fn main() {
    probe::run();
}

#[cfg(not(feature = "parser"))]
fn main() {
    panic!("enable the parser feature to run this example");
}
