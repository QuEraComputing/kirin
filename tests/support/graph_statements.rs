//! Test-only statement syntax exercising handwritten parsers, bodies whose
//! statements are parsed later, and sibling scopes.
use kirin::ir::{DiGraph, Dialect, GetInfo, ResultValue, SSAValue};
use kirin::parsers::{ast, prelude::*};
use kirin::pretty::{ArenaDoc, Document, PrettyPrint};
use kirin_arith::ArithType;
type Graph<'t> = ast::DiGraph<'t, ArithType>;
type Inputs<'t> = Vec<ast::SSAValue<'t, ArithType>>;

const GIVE: &[Token<'static>] = &[Token::Identifier("give")];
const SEND: &[Token<'static>] = &[Token::Identifier("send")];

/// `(%local = %outer) { statements <exit> %values }`. The body's statements
/// are captured whole and end at the literal `exit`.
fn branch<'t, I: TokenInput<'t>>(
    exit: &'static [Token<'static>],
) -> BoxedParser<'t, I, (Graph<'t>, Inputs<'t>)> {
    ssa_name()
        .then_ignore(just(Token::Equal))
        .then(ssa_name())
        .delimited_by(just(Token::LParen), just(Token::RParen))
        .then(ordered_region(exit))
        .map(|((local, outer), body)| {
            let outer = ast::SSAValue {
                name: outer,
                ty: None,
            };
            (ast::DiGraph::ordered([local], body), vec![outer])
        })
        .boxed()
}

fn print_branch<'a, L: Dialect + PrettyPrint>(
    doc: &'a Document<'a, L>,
    body: &DiGraph,
    args: &[SSAValue],
    exit: &'static str,
) -> ArenaDoc<'a>
where
    L::Type: std::fmt::Display,
{
    let graph = body.expect_info(doc.stage());
    doc.text("(")
        + doc.print_ssa_ref(graph.ports()[0])
        + doc.text(" = ")
        + doc.print_ssa_ref(args[0])
        + doc.text(") ")
        + doc.print_ordered_block(
            doc.print_ordered_statements(body) + doc.text(exit) + doc.print_yield_names(body),
        )
}

#[derive(Debug, Clone, PartialEq, Dialect, HasAST)]
#[kirin(type=ArithType)]
#[chumsky(isolated)]
pub struct Loop {
    pub results: Vec<ResultValue>,
    #[kirin(callable_body)]
    pub body: DiGraph,
    pub args: Vec<SSAValue>,
    pub count: u32,
}

impl<'t> HasDialectParser<'t> for Loop {
    type Output = LoopAST<'t>;
    fn namespaced_parser<I: TokenInput<'t>>(
        namespace: &[&'static str],
    ) -> BoxedParser<'t, I, Self::Output> {
        variadic_results()
            .then_ignore(namespaced_keyword(namespace, "loop"))
            .then(u32::parser())
            .then_ignore(identifier("bind"))
            .then(branch(GIVE))
            .map(|((results, count), (body, args))| LoopAST {
                count,
                body,
                args,
                results,
            })
            .boxed()
    }
}

impl PrettyPrint for Loop {
    fn namespaced_pretty_print<'a, L: Dialect + PrettyPrint>(
        &self,
        doc: &'a Document<'a, L>,
        namespace: &[&str],
    ) -> ArenaDoc<'a>
    where
        L::Type: std::fmt::Display,
    {
        doc.print_keyword(namespace, "loop")
            + doc.text(format!(" {} bind ", self.count))
            + print_branch(doc, &self.body, &self.args, "give")
    }
}

#[derive(Debug, Clone, PartialEq, Dialect, HasAST)]
#[kirin(type=ArithType)]
#[chumsky(isolated)]
pub struct Race {
    // Deliberately opposite to source order for both pairs.
    pub b: DiGraph,
    pub ys: Vec<SSAValue>,
    pub a: DiGraph,
    pub xs: Vec<SSAValue>,
}

impl<'t> HasDialectParser<'t> for Race {
    type Output = RaceAST<'t>;
    fn namespaced_parser<I: TokenInput<'t>>(
        namespace: &[&'static str],
    ) -> BoxedParser<'t, I, Self::Output> {
        namespaced_keyword(namespace, "race")
            .ignore_then(branch(GIVE))
            .then_ignore(identifier("or"))
            .then(branch(SEND))
            .map(|((a, xs), (b, ys))| RaceAST { a, xs, b, ys })
            .boxed()
    }
}

impl PrettyPrint for Race {
    fn namespaced_pretty_print<'a, L: Dialect + PrettyPrint>(
        &self,
        doc: &'a Document<'a, L>,
        namespace: &[&str],
    ) -> ArenaDoc<'a>
    where
        L::Type: std::fmt::Display,
    {
        doc.print_keyword(namespace, "race")
            + doc.space()
            + print_branch(doc, &self.a, &self.xs, "give")
            + doc.text(" or ")
            + print_branch(doc, &self.b, &self.ys, "send")
    }
}

/// A generic statement with a handwritten parser. Its attribute parses
/// through the same field adapter as a derived parser.
#[derive(Debug, Clone, PartialEq, Dialect, HasAST)]
#[kirin(type = ArithType)]
pub struct Shift<T: Clone + PartialEq + std::fmt::Debug + PrettyPrint + 'static> {
    pub input: SSAValue,
    pub amount: T,
    pub result: ResultValue,
}

impl<'t, T> HasDialectParser<'t> for Shift<T>
where
    T: Clone + PartialEq + std::fmt::Debug + PrettyPrint + 'static,
    T: RequiredField<'t, T, Parsed: std::fmt::Debug> + 't,
{
    type Output = ShiftAST<'t, T>;
    fn namespaced_parser<I: TokenInput<'t>>(
        namespace: &[&'static str],
    ) -> BoxedParser<'t, I, Self::Output> {
        variadic_results::<_, ArithType>()
            .then_ignore(namespaced_keyword(namespace, "shift"))
            .then(ssa_value::<_, ArithType>())
            .then_ignore(identifier("by"))
            .then(T::parse_required_field())
            .try_map(|((mut results, input), amount), span| match results.len() {
                1 => Ok(ShiftAST {
                    input,
                    amount,
                    result: results.pop().unwrap(),
                }),
                _ => Err(chumsky::error::Rich::custom(span, "shift has one result")),
            })
            .boxed()
    }
}

impl<T: Clone + PartialEq + std::fmt::Debug + PrettyPrint + 'static> PrettyPrint for Shift<T> {
    fn namespaced_pretty_print<'a, L: Dialect + PrettyPrint>(
        &self,
        doc: &'a Document<'a, L>,
        namespace: &[&str],
    ) -> ArenaDoc<'a>
    where
        L::Type: std::fmt::Display,
    {
        doc.print_keyword(namespace, "shift")
            + doc.text(" ")
            + doc.print_ssa_ref(self.input)
            + doc.text(" by ")
            + self.amount.pretty_print(doc)
    }
}
