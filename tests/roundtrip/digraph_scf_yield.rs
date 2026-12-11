use kirin::prelude::*;
use kirin_arith::{Arith, ArithType};
use kirin_function::{Function, Return};
use kirin_scf::{If, StructuredControlFlow, Yield};

macro_rules! language {
    ($name:ident $(, $scf:ident)?) => {
        #[derive(Debug, Clone, PartialEq, Dialect, HasParser, PrettyPrint)]
        #[kirin(builders, type = ArithType, crate = kirin::ir)]
        #[chumsky(crate = kirin::parsers)]
        #[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
        enum $name {
            #[wraps]
            Function(Function<ArithType>),
            #[wraps]
            Return(Return<ArithType>),
            #[wraps]
            Arith(Arith<ArithType>),
            $(#[wraps] $scf(StructuredControlFlow<ArithType>),)?
            #[chumsky(format = "$graph_eval {lhs}, {rhs} {graph} -> {result:type}")]
            GraphEval { lhs: SSAValue, rhs: SSAValue, graph: DiGraph, result: ResultValue },
        }
    };
}
language!(WithoutScf);
language!(WithScf, Scf);

const SOURCE: &str = "stage @test fn @main(i64, i64) -> i64;
specialize @test fn @main(i64, i64) -> i64 {
  ^entry(%a: i64, %b: i64) {
    %r = graph_eval %a, %b digraph ^g0(%x: i64, %y: i64) {
      %s = add %x, %y -> i64;
      yield %s;
    } -> i64;
    ret %r;
  }
}";

#[test]
fn case_a() {
    Program::<StageInfo<WithoutScf>>::new()
        .parse(SOURCE)
        .unwrap();
}

#[test]
fn case_b() {
    Program::<StageInfo<WithScf>>::new().parse(SOURCE).unwrap();
}

impl From<If<ArithType>> for WithScf {
    fn from(op: If<ArithType>) -> Self {
        Self::Scf(StructuredControlFlow::If(op))
    }
}
impl From<Yield<ArithType>> for WithScf {
    fn from(op: Yield<ArithType>) -> Self {
        Self::Scf(StructuredControlFlow::Yield(op))
    }
}

#[test]
fn case_c() {
    use ArithType::I64;
    let mut program = Program::<StageInfo<WithScf>>::new();
    let mut b = BuilderStageInfo::<WithScf>::default();
    let graph = b
        .digraph()
        .name("g0")
        .port(I64)
        .port_name("x")
        .port(I64)
        .port_name("y")
        .new();
    let ports = b.digraph_arena().get(graph).unwrap().edge_ports();
    let (x, y) = (SSAValue::from(ports[0]), SSAValue::from(ports[1]));
    let mut arm = |name: &str, value| {
        let term = Yield::new(&mut b, vec![value]);
        b.block().name(name).terminator(term).new()
    };
    let then_body = arm("then", x);
    let else_body = arm("else", y);
    let branch = If::new(&mut b, 1, x, then_body, else_body);
    let selected = branch.results[0].into();
    b.ssa_arena_mut().get_mut(selected).unwrap().set_ty(I64);
    b.attach_nodes_to_digraph(graph, &[branch.id], &[selected]);
    let a = b.block_argument().index(0);
    let arg_b = b.block_argument().index(1);
    let eval = WithScf::op_graph_eval(&mut b, a, arg_b, graph);
    let result = eval.result.into();
    b.ssa_arena_mut().get_mut(result).unwrap().set_ty(I64);
    let ret = Return::new(&mut b, vec![result]);
    let entry = b
        .block()
        .name("entry")
        .argument(I64)
        .arg_name("a")
        .argument(I64)
        .arg_name("b")
        .stmt(eval)
        .terminator(ret)
        .new();
    let body = b.cfg().add_block(entry).new();
    let sig = Signature::new().takes([I64, I64]).returns(I64);
    let def = Function::new(&mut b, body, sig.clone());
    let stage = program
        .add_stage()
        .stage(b.finalize().unwrap())
        .name("test")
        .new();
    program
        .define_function::<WithScf>()
        .stage(stage)
        .name("main")
        .signature(sig)
        .definition(def)
        .new()
        .unwrap();
    let printed = program.sprint();
    println!("{printed}");
    Program::<StageInfo<WithScf>>::new()
        .parse(&printed)
        .unwrap();
}

#[test]
fn nested_digraph_and_scf_yields_roundtrip() {
    let source = r#"
stage @test fn @main(i64, i64) -> i64;
specialize @test fn @main(i64, i64) -> i64 {
  ^entry(%a: i64, %b: i64) {
    %r = graph_eval %a, %b digraph ^outer(%x: i64, %y: i64) {
      %selected = if %x then block ^then {
        %computed = graph_eval %x, %y digraph ^inner(%p: i64, %q: i64) {
          %sum = add %p, %q -> i64;
          yield %sum;
        } -> i64;
        yield %computed;
      } else block ^else {
        yield %y;
      } -> i64;
      yield %selected;
    } -> i64;
    ret %r;
  }
}
"#;
    let mut program = Program::<StageInfo<WithScf>>::new();
    program.parse(source).unwrap();

    let printed = program.sprint();
    let mut reparsed = Program::<StageInfo<WithScf>>::new();
    reparsed.parse(&printed).unwrap();
    assert_eq!(reparsed.sprint(), printed);

    let stage = reparsed
        .stage(reparsed.stage_by_name("test").unwrap())
        .unwrap();
    kirin::ir::verify_derived(stage).unwrap();
    let symbols = stage.symbol_table();
    let assert_yield = |values: &[SSAValue], output| {
        let [value] = values else {
            panic!("expected one yield operand, got {values:?}");
        };
        assert_eq!(
            value.expect_info(stage).name().unwrap(),
            symbols.lookup(output).unwrap()
        );
    };

    for (name, output) in [("outer", "selected"), ("inner", "sum")] {
        let symbol = symbols.lookup(name).unwrap();
        let graph = stage
            .digraph_arena()
            .iter()
            .find(|graph| graph.name() == Some(symbol))
            .unwrap();
        assert_yield(graph.yields(), output);
    }

    for (name, output) in [("then", "computed"), ("else", "y")] {
        let symbol = symbols.lookup(name).unwrap();
        let block = stage
            .block_arena()
            .iter()
            .find(|block| block.name() == Some(symbol))
            .unwrap();
        let terminator = block.terminator().unwrap().expect_info(stage);
        let WithScf::Scf(StructuredControlFlow::Yield(op)) = terminator.definition() else {
            panic!("expected SCF yield in block {name}");
        };
        assert_yield(op.values(), output);
    }
}
