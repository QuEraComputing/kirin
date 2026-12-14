//! Test-only statement syntax exercising recursive parsing and sibling scopes.
use kirin::ir::{DiGraph, Dialect, GetInfo, Placeholder, ResultValue, SSAValue};
use kirin::parsers::{Spanned, ast, prelude::*};
use kirin::pretty::{ArenaDoc, Document, PrettyPrint};
use kirin_arith::ArithType;
type Graph<'t, S> = ast::DiGraph<'t, ArithType, S>;
type Inputs<'t> = Vec<ast::SSAValue<'t, ArithType>>;

fn branch<'t, I: TokenInput<'t>, S: Clone + 't>(
    language: RecursiveParser<'t, I, S>,
    give: &'static str,
    when: &'static str,
) -> BoxedParser<'t, I, (Graph<'t, S>, Inputs<'t>)> {
    ssa_name()
        .then_ignore(just(Token::Equal))
        .then(ssa_name())
        .delimited_by(just(Token::LParen), just(Token::RParen))
        .then_ignore(just(Token::LBrace))
        .then(ordered_statements(language))
        .then_ignore(identifier(give))
        .then(yield_names())
        .then_ignore(identifier(when))
        .then(ssa_name())
        .then_ignore(just(Token::RBrace))
        .map(|((((local, outer), statements), mut yields), predicate)| {
            let port = ast::BlockArgument {
                name: local,
                ty: Spanned::new(ArithType::placeholder(), local.span),
            };
            yields.push(predicate);
            (
                ast::DiGraph {
                    name: None,
                    ports: vec![Spanned::new(port, local.span)],
                    captures: vec![],
                    statements,
                    yields,
                },
                vec![ast::SSAValue {
                    name: outer,
                    ty: None,
                }],
            )
        })
        .boxed()
}

fn print_branch<'a, L: Dialect + PrettyPrint>(
    doc: &'a Document<'a, L>,
    body: &DiGraph,
    args: &[SSAValue],
    give: &str,
    when: &str,
) -> ArenaDoc<'a>
where
    L::Type: std::fmt::Display,
{
    let graph = body.expect_info(doc.stage());
    let (predicate, values) = graph.yields().split_last().unwrap();
    let exit = doc.text(format!("{give} "))
        + doc.list(values.iter(), ", ", |v| doc.print_ssa_ref(*v))
        + doc.text(format!(" {when} "))
        + doc.print_ssa_ref(*predicate);
    doc.text("(")
        + doc.print_ssa_ref(graph.ports()[0])
        + doc.text(" = ")
        + doc.print_ssa_ref(args[0])
        + doc.text(") {")
        + doc.indent(doc.hardline() + doc.print_ordered_statements(body) + exit)
        + doc.hardline()
        + doc.text("}")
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
    type Output<L: HasParser<'t> + 't> = LoopAST<'t, L>;
    fn namespaced_parser<I: TokenInput<'t>, L: HasParser<'t> + 't>(
        language: RecursiveParser<'t, I, L::Output>,
        namespace: &[&'static str],
    ) -> BoxedParser<'t, I, Self::Output<L>>
    where
        L::Output: 't,
    {
        variadic_results()
            .then_ignore(namespaced_keyword(namespace, "loop"))
            .then(u32::parser())
            .then_ignore(identifier("bind"))
            .then(branch(language, "give", "when"))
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
            + print_branch(doc, &self.body, &self.args, "give", "when")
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
    type Output<L: HasParser<'t> + 't> = RaceAST<'t, L>;
    fn namespaced_parser<I: TokenInput<'t>, L: HasParser<'t> + 't>(
        language: RecursiveParser<'t, I, L::Output>,
        namespace: &[&'static str],
    ) -> BoxedParser<'t, I, Self::Output<L>>
    where
        L::Output: 't,
    {
        namespaced_keyword(namespace, "race")
            .ignore_then(branch(language.clone(), "give", "when"))
            .then_ignore(identifier("or"))
            .then(branch(language, "send", "if"))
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
            + print_branch(doc, &self.a, &self.xs, "give", "when")
            + doc.text(" or ")
            + print_branch(doc, &self.b, &self.ys, "send", "if")
    }
}
