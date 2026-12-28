use std::{collections::HashMap, fmt};

use kirin_ir::TypeResolution;
use kirin_types::{
    BaseKind, IntKind, IntKindT, Kind, KindValue, StaticCon, StaticSig, StaticTerm, Statics,
    TypeExpr, TypeExprError,
};

/// A language's constructors, spelled the same by `Display` and the parser:
/// `int : (int) ⇒ type`, `bool : (bool) ⇒ type`, `float : () ⇒ type`,
/// `Tuple : ([type]) ⇒ type` and `add : (int, int) ⇒ int`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Con {
    Int,
    Bool,
    Float,
    Tuple,
    Add,
}

impl StaticSig<IntKind> for Con {
    fn signature(&self) -> StaticCon<IntKind> {
        let int = Kind::Base(BaseKind::Index(IntKind));
        let (args, result) = match self {
            Con::Int => (vec![int], BaseKind::Type),
            Con::Bool => (vec![Kind::Base(BaseKind::Bool)], BaseKind::Type),
            Con::Float => (vec![], BaseKind::Type),
            Con::Tuple => (vec![Kind::Seq(BaseKind::Type)], BaseKind::Type),
            Con::Add => (vec![int, int], BaseKind::Index(IntKind)),
        };
        StaticCon { args, result }
    }

    fn eval(&self, _: &[KindValue<IntKindT>]) -> Option<KindValue<IntKindT>> {
        None
    }
}

impl fmt::Display for Con {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Con::Int => "int",
            Con::Bool => "bool",
            Con::Float => "float",
            Con::Tuple => "Tuple",
            Con::Add => "add",
        })
    }
}

type Expr = TypeExpr<IntKind, Con>;

fn var(name: &str) -> Expr {
    Expr::Var(name.to_string())
}

fn lit(n: i64) -> Expr {
    Expr::Lit(KindValue::Index(IntKindT(n)))
}

fn con(con: Con, args: Vec<Expr>) -> Expr {
    Expr::Con(con, args)
}

/// `Tuple([int(a), int(add(a, 1)), bool(true), float])`
fn sample() -> Expr {
    con(
        Con::Tuple,
        vec![Expr::Seq(vec![
            con(Con::Int, vec![var("a")]),
            con(Con::Int, vec![con(Con::Add, vec![var("a"), lit(1)])]),
            con(Con::Bool, vec![Expr::Lit(KindValue::Bool(true))]),
            con(Con::Float, vec![]),
        ])],
    )
}

#[test]
fn a_term_from_an_expr_gives_back_the_expr() {
    let mut statics = Statics::<IntKind, Con>::default();
    let id = statics
        .term_from_expr(&sample(), &mut HashMap::new())
        .unwrap();
    assert_eq!(statics.check_kind(id), Ok(BaseKind::Type.into()));
    assert_eq!(statics.expr_from_term(id), Some(sample()));
}

#[test]
fn a_name_is_one_variable_per_map() {
    let mut statics = Statics::<IntKind, Con>::default();
    let int_a = con(Con::Int, vec![var("a")]);
    let free = |statics: &Statics<IntKind, Con>, id| match &*statics.terms[id] {
        StaticTerm::Constructor(_, args) => (*statics.terms[args[0]]).clone(),
        _ => unreachable!(),
    };

    // one function: `%x: int(a)` and `%y: int(a)` share `a`
    let mut vars = HashMap::new();
    let x = statics.term_from_expr(&int_a, &mut vars).unwrap();
    let y = statics.term_from_expr(&int_a, &mut vars).unwrap();
    assert_eq!(free(&statics, x), free(&statics, y));
    assert_eq!(vars.len(), 1);

    // another function's `a` is another variable
    let z = statics.term_from_expr(&int_a, &mut HashMap::new()).unwrap();
    assert_ne!(free(&statics, x), free(&statics, z));

    let StaticTerm::Free(a) = free(&statics, x) else {
        unreachable!()
    };
    assert_eq!(statics.vars[a].kind, Kind::Base(BaseKind::Index(IntKind)));
    assert_eq!(statics.vars[a].name.as_deref(), Some("a"));
}

#[test]
fn a_plain_type_has_no_variables() {
    let mut statics = Statics::<IntKind, Con>::default();
    let mut vars = HashMap::new();
    let float = con(Con::Float, vec![]);
    let id = statics.term_from_expr(&float, &mut vars).unwrap();
    assert!(vars.is_empty());
    assert_eq!(statics.expr_from_term(id), Some(float));
}

#[test]
fn a_term_from_an_expr_has_its_kinds_checked() {
    let mut statics = Statics::<IntKind, Con>::default();
    let mut term = |term: Expr| statics.term_from_expr(&term, &mut HashMap::new());

    // an annotation is a type, not an index
    assert!(matches!(
        term(lit(3)),
        Err(TypeExprError::KindMismatch { .. })
    ));
    // `int` takes an int, not a bool
    assert!(matches!(
        term(con(Con::Int, vec![Expr::Lit(KindValue::Bool(true))])),
        Err(TypeExprError::KindMismatch { .. })
    ));
    assert!(matches!(
        term(con(Con::Int, vec![])),
        Err(TypeExprError::ArityMismatch {
            expected: 1,
            found: 0,
            ..
        })
    ));
    assert!(matches!(
        term(con(Con::Int, vec![Expr::Seq(vec![])])),
        Err(TypeExprError::UnexpectedList { .. })
    ));
    assert_eq!(term(Expr::Placeholder), Err(TypeExprError::Placeholder));
}

#[test]
fn a_variable_keeps_the_kind_of_its_first_use() {
    // `a` is an int in `int(a)`, so it cannot also be a type in `Tuple([a])`
    let mut statics = Statics::<IntKind, Con>::default();
    let mut vars = HashMap::new();
    statics
        .term_from_expr(&con(Con::Int, vec![var("a")]), &mut vars)
        .unwrap();
    let tuple = con(Con::Tuple, vec![Expr::Seq(vec![var("a")])]);
    assert!(matches!(
        statics.term_from_expr(&tuple, &mut vars),
        Err(TypeExprError::KindMismatch { .. })
    ));
}

#[test]
fn no_expr_holds_a_binder_or_a_proposition() {
    let mut statics = Statics::<IntKind, Con>::default();
    let bound = statics.alloc(StaticTerm::Bound(0));
    let int_bound = statics.alloc(StaticTerm::Constructor(Con::Int, vec![bound]));
    assert_eq!(statics.expr_from_term(int_bound), None);

    let yes = statics.alloc(StaticTerm::Lit(KindValue::Bool(true)));
    let float = statics.alloc(StaticTerm::Constructor(Con::Float, vec![]));
    let guarded = statics.alloc(StaticTerm::Guard(yes, float));
    assert_eq!(statics.expr_from_term(guarded), None);
}

#[test]
fn an_unnamed_variable_gets_a_generated_name_in_an_expr() {
    let mut statics = Statics::<IntKind, Con>::default();
    let n = statics.fresh_var(Kind::Base(BaseKind::Index(IntKind)), None);
    let n = statics.alloc(StaticTerm::Free(n));
    let int_n = statics.alloc(StaticTerm::Constructor(Con::Int, vec![n]));
    assert_eq!(
        statics.expr_from_term(int_n),
        Some(con(Con::Int, vec![var("x0")]))
    );
}

#[test]
fn a_type_is_resolved_when_it_holds_no_placeholder() {
    assert!(sample().is_resolved());
    assert!(!Expr::Placeholder.is_resolved());
    assert!(!con(Con::Tuple, vec![Expr::Seq(vec![Expr::Placeholder])]).is_resolved());
}

#[test]
fn display_writes_prefix_applications() {
    assert_eq!(
        sample().to_string(),
        "Tuple([int(a), int(add(a, 1)), bool(true), float])"
    );
    assert_eq!(Expr::Placeholder.to_string(), "_");
}

#[cfg(feature = "parser")]
mod parser {
    use kirin_chumsky::{BoxedParser, HasParser, Token, TokenInput, chumsky::prelude::*};
    use kirin_test_utils::parser::parse_has_parser;

    use super::{Con, Expr, sample};

    impl<'t> HasParser<'t> for Con {
        type Output = Con;

        fn parser<I>() -> BoxedParser<'t, I, Con>
        where
            I: TokenInput<'t>,
        {
            select! {
                Token::Identifier("int") => Con::Int,
                Token::Identifier("bool") => Con::Bool,
                Token::Identifier("float") => Con::Float,
                Token::Identifier("Tuple") => Con::Tuple,
                Token::Identifier("add") => Con::Add,
            }
            .boxed()
        }
    }

    #[test]
    fn parsing_reads_what_display_writes() {
        let text = sample().to_string();
        assert_eq!(parse_has_parser::<Expr>(&text), Ok(sample()));
    }

    #[test]
    fn parsing_reads_literals_variables_and_the_placeholder() {
        assert_eq!(parse_has_parser::<Expr>("_"), Ok(Expr::Placeholder));
        assert_eq!(
            parse_has_parser::<Expr>("int(-3)"),
            Ok(super::con(Con::Int, vec![super::lit(-3)]))
        );
        assert_eq!(
            parse_has_parser::<Expr>("Tuple([])"),
            Ok(super::con(Con::Tuple, vec![Expr::Seq(vec![])]))
        );
        // a name that is not a constructor is a variable
        assert_eq!(parse_has_parser::<Expr>("n"), Ok(super::var("n")));
    }
}
