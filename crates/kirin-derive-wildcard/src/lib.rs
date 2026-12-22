extern crate proc_macro;

mod codegen;
mod model;
mod parse;
mod rewrite_rule;

use proc_macro::TokenStream;

/// Turn a Rust function whose body describes a rewrite rule into a function
/// `fn rule(stage: &mut impl AsBuildStage<PatternLanguage<L>>) -> PatternRule<L>`
/// that builds the pattern in `stage` and returns it with the native
/// functions it calls.
///
/// A native call is an ordinary Rust function, called with one more first
/// argument: `&StageInfo<L>` in the match, `&mut Rewriter<L>` in the
/// `rewrite!` body. Its other arguments are read as the types it takes. How
/// the rule calls it says what it returns:
///
/// | Call | Returns |
/// |------|---------|
/// | `f(x);` in the match (a constraint) | `bool`; `false` fails the match |
/// | `f(x)?;` in the match | `Option<bool>` or `Result<bool, E>`, unwrapped as for `let v = f(x)?;` before the `bool` is tested |
/// | `let v = f(x);` | the value |
/// | `let v = f(x)?;` in the match | `Option<_>`, whose `None` fails the match, or `Result<_, E>`, whose `Err` fails the run with the error (`E: Error + Send + Sync + 'static`) |
/// | `let v = f(x)?;` in the `rewrite!` body | `Option<_>` or `Result<_, E>` (`E: Error + Send + Sync + 'static`); `None` or `Err` fails the run, as the rule already matched |
/// | `let (a, b) = f(x);` | a tuple, taken apart as in Rust: `(a,)` binds a 1-tuple's element, and patterns nest, e.g. `let ((a, _), b) = f(x);` |
/// | `f(x);` in the `rewrite!` body | `()`, or an `Option` or `Result` with `?` |
///
/// `let r = match_stmt![Arith::add(x, y)];` in the match matches a statement.
/// `let s = create![Arith::add(x, y)];` in the `rewrite!` body builds one;
/// `let () = create![..];` builds a statement without results. As with the
/// dialect's builder, each result's type is the placeholder
/// (`Placeholder::placeholder()`).
///
/// A statement's arguments and results fill the fields of its constructor
/// `new_<name>` in order: a name or `_` fills a field holding one value, and
/// a list `[..]` a `Vec` field, so `match_stmt![Return::r#return([a, b])]`
/// matches a `ret` of two values and `let (q, [r]) = create![..];` fills a
/// single result field, then a list of one. A list matches exactly as many
/// values, unless an argument list of a `match_stmt![..]` holds `..`, which
/// stands for zero or more values: `[r, ..]` matches a list starting with
/// `r`, `[.., r]` one ending with it, `[r, _, ..]` one of at least two
/// values, and `[..]` any list. A list holds at most one `..`, and
/// `create![..]` none, as it builds every value.
///
/// A `create![..]` fills a `Block` field with a block written in place:
/// `{ .. }` for a block without block arguments, or `|i, acc| { .. }` for
/// one whose block arguments are `i` and `acc`. Block arguments take no
/// types; they get the placeholder, as built results do. The block holds
/// `let .. = create![..];` statements and ends with the `create![..]` of its
/// terminator, without `let` or a semicolon:
///
/// ```ignore
/// let [s] = create![For::r#for(lo, hi, step, [init], |i, acc| {
///     let n = create![Arith::add(acc, i)];
///     create![Yield::r#yield([n])]
/// })];
/// ```
///
/// The names a block binds are visible only inside it, as in a Rust block,
/// and cannot repeat a name visible where it is written.
///
/// Each call is compiled on its own, so one function may be called in
/// several of these ways, e.g. both `f(x)?` and `f(x)`, or as a constraint
/// and for its `bool`.
///
/// The function may be generic, with its `language` parameter assigned to one
/// of the generic parameters. This allows the rule to apply to any language
/// that implement the `where` bounds the rule describes. Normally, these are
/// the dialects the rule should apply to  e.g. `L: From<Arith<L::Type>>`.
/// A statement inside a dialect the language wraps, as `NewTuple` is inside
/// `Tuple`, is named with `Embed` and a route parameter instead:
/// `fn rule<L, R>() where NewTuple<L::Type>: Embed<L, R>`, called as
/// `rule::<MyLanguage, _>`.
#[proc_macro_attribute]
pub fn rewrite_rule(attr: TokenStream, item: TokenStream) -> TokenStream {
    match rewrite_rule::expand(attr.into(), item.into()) {
        Ok(tokens) => tokens.into(),
        Err(e) => e.into_compile_error().into(),
    }
}
