//! Regression tests for the generated recursive ASTs.
#[path = "support/recursive_language.rs"]
mod language;
use kirin::parsers::{EmitContext, HasParserEmitIR, parse_ast};
use kirin::prelude::*;
use kirin_test_languages::GraphFunctionLanguage as Graph;
use language::{BranchAST, Host, Language, LanguageAST};

#[test]
fn asts_do_not_name_their_host() {
    // A body's statements are parsed separately, so an AST holds only its
    // own statement and is the same type under every host.
    fn assert_traits<T: Clone + PartialEq + std::fmt::Debug>() {}
    assert_traits::<BranchAST<'static>>();
    assert_traits::<LanguageAST<'static>>();
}

#[test]
fn boxed_language_parses_nested_bodies() {
    let source = "scope block ^body() { unknown; }";
    assert!(parse_ast::<Language>(source).is_err());
    assert!(parse_ast::<Box<Language>>(source).is_err());
    assert!(parse_ast::<Box<Language>>("scope block ^body() { ret; }").is_ok());
}

#[test]
fn alternating_graph_and_block() {
    let input = "fork digraph ^a() { scope block ^b() { fork digraph ^c() { yield; } else digraph ^d() { yield; }; }; yield; } else digraph ^e() { yield; }";
    let tree = parse_ast::<Language>(input).unwrap();
    assert_eq!(tree, tree.clone());
    let mut stage = BuilderStageInfo::default();
    Language::emit_parsed(&tree, &mut EmitContext::new(&mut stage)).unwrap();
    stage.finalize().unwrap();
}

#[derive(Debug, StageMeta, ParseDispatch, RenderDispatch)]
enum Stages {
    #[stage(name = "test")]
    Test(StageInfo<Language>),
    #[stage(name = "other")]
    Other(StageInfo<Graph>),
}

#[test]
fn mixed_stage_dispatch_after_source_drops() {
    let mut program = Program::<Stages>::new();
    {
        let text = String::from(
            r#"
stage @other mod @library { %v = constant 1 -> i64; }
stage @test fn @main(i64) -> i64;
specialize @test fn @main(i64) -> i64 cfg {
  ^entry(%x: i64) {
    fork digraph ^a(%p: i64) {
      scope block ^body(%q: i64) {
        %r = graph_eval %q, %q digraph ^nested(%s: i64, %t: i64) {
          %sum = add %s, %t -> i64;
          yield %sum;
        } -> i64;
        ret %r;
      };
      yield %p;
    } else digraph ^b(%p: i64) {
      yield %p;
    };
    ret %x;
  }
}
"#,
        );
        program.parse(&text).unwrap();
    }
    let rendered = program.sprint();
    assert!(rendered.contains("graph_eval"), "{rendered}");
    assert!(rendered.contains("@library"));
    let mut again = Program::<Stages>::new();
    again.parse(&rendered).unwrap();
    assert_eq!(again.sprint(), rendered);
}

fn parse_and_drop_source<L: for<'t> HasParserEmitIR<'t>>(source: String) -> StageInfo<L> {
    let mut stage = BuilderStageInfo::default();
    let ast = parse_ast::<L>(&source).unwrap();
    L::emit_parsed(&ast, &mut EmitContext::new(&mut stage)).unwrap();
    stage.finalize().unwrap()
}

#[test]
fn independent_borrows_and_sibling_scopes() {
    let left = String::from(
        "fork digraph ^a(%x: i64) { yield %x; } else digraph ^b(%x: i64) { yield %x; }",
    );
    let outer = parse_ast::<Language>(&left).unwrap();
    {
        let right = left.replace("^a", "^local");
        let inner = parse_ast::<Language>(&right).unwrap();
        let LanguageAST::Branch(BranchAST::Fork { left, .. }) = &*inner else {
            panic!()
        };
        let label = left.name.unwrap().value;
        assert!(label.contains("local"));
        assert!(right.as_bytes().as_ptr_range().contains(&label.as_ptr()));
        let LanguageAST::Branch(BranchAST::Fork { left: original, .. }) = &*outer else {
            panic!()
        };
        assert_ne!(label, original.name.unwrap().value);
    }
    assert!(outer == outer.clone());
    parse_and_drop_source::<Language>(left.clone());
    let bad = left.replace("^b(%x: i64)", "^b()");
    let tree = parse_ast::<Language>(&bad).unwrap();
    let mut stage = BuilderStageInfo::default();
    assert!(Language::emit_parsed(&tree, &mut EmitContext::new(&mut stage)).is_err());
}

#[test]
fn malformed_nested_block_is_rejected() {
    let bad = "fork digraph ^a() { scope block ^b() { yield; } else digraph ^c() { yield; }";
    assert!(parse_ast::<Language>(bad).is_err());
}

#[test]
fn recursive_graph_evaluation() {
    let mut body = "%z = add %x, %y -> i64;".to_owned();
    for n in 0..6 {
        body = format!(
            "%z = graph_eval %x, %y digraph ^g{n}(%x: i64, %y: i64) {{ {body} yield %z; }} -> i64;"
        );
    }
    let text = format!(
        "fork digraph ^a(%x: i64, %y: i64) {{ {body} yield %z; }} else digraph ^b() {{ yield; }}"
    );
    parse_and_drop_source::<Language>(text);
}

#[test]
fn embedded_language_recurses_into_host() {
    let input =
        "group digraph ^a() { scope block ^b() { group digraph ^c() { yield; }; }; yield; }";
    assert!(parse_ast::<Language>(input).is_err());
    let tree = parse_ast::<Host>(input).unwrap();
    let mut stage = BuilderStageInfo::default();
    let stmt = Host::emit_parsed(&tree, &mut EmitContext::new(&mut stage)).unwrap();
    let stage = stage.finalize().unwrap();
    let printed = kirin_test_utils::roundtrip::render_statement(&stage, stmt);
    let reparsed = parse_ast::<Host>(&printed).unwrap();
    assert_eq!(tree, reparsed, "{printed}");
}

#[test]
fn debug_reaches_both_branches_through_wrapped_dialects() {
    let text = "group digraph ^outer() {
        scope block ^middle() {
            fork digraph ^first_leaf() { yield; } else digraph ^second_leaf() { yield; };
        };
        yield;
    }";
    let tree = parse_ast::<Host>(text).unwrap();
    for debug in [format!("{tree:?}"), format!("{tree:#?}")] {
        for part in [
            "Group",
            "outer",
            "Base",
            "Branch",
            "Scope",
            "middle",
            "Fork",
            "first_leaf",
            "second_leaf",
        ] {
            assert!(debug.contains(part), "missing {part} in {debug}");
        }
    }
}
