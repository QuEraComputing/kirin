use kirin::ir::query::SSAKindIndex;
use kirin::prelude::*;
use kirin_arith::Arith;
use kirin_test_languages::GraphFunctionLanguage as Language;
use std::hint::black_box;
use std::time::Instant;

type Stage = StageInfo<Language>;
type Index<'a> = SSAKindIndex<'a, Language>;
type Query = fn(&Index<'_>, &[CFG]) -> (usize, usize);

#[inline(never)]
fn walk<const INDEXED: bool, const TYPED: bool>(
    kinds: &Index<'_>,
    roots: &[CFG],
) -> (usize, usize) {
    let stage = kinds.stage();
    let mut edges = 0;
    let mut adds = 0;
    for cfg in roots {
        for block in cfg.blocks(stage) {
            for stmt in block.statements(stage).chain(block.terminator(stage)) {
                let mut visit = |value: SSAValue| {
                    edges += 1;
                    let kind = if INDEXED {
                        kinds.get(value)
                    } else {
                        value.get_info(stage).map(SSAInfo::kind)
                    };
                    if let SSAKind::Result(owner, _) = kind.expect("verified operand") {
                        adds += usize::from(matches!(
                            owner.definition(stage),
                            Language::Arith(Arith::Add { .. })
                        ));
                    }
                };
                if TYPED
                    && let Language::Arith(Arith::Add { lhs, rhs, .. }) = stmt.definition(stage)
                {
                    visit(*lhs);
                    visit(*rhs);
                } else {
                    for &arg in stmt.arguments(stage) {
                        visit(arg);
                    }
                }
            }
        }
    }
    (edges, adds)
}

fn measure<T: Eq>(label: &str, mut f: impl FnMut() -> T) {
    let expected = black_box(f());
    let mut count = 1;
    let mut group = |n| {
        let start = Instant::now();
        for _ in 0..n {
            assert!(black_box(f()) == expected);
        }
        start.elapsed()
    };
    while group(count).as_micros() < 500 && count < 65536 {
        count *= 2;
    }
    for _ in 0..7 {
        let ns = group(count).as_nanos();
        println!("{label},{count},{ns}");
    }
}

pub fn run() {
    let mut args = std::env::args().skip(1);
    let file = args.next().expect("path to Kirin program");
    let mode = args.next().expect("batch number, stage, indexed or empty");
    let mut program = Program::<Stage>::new();
    if mode == "empty" {
        std::process::exit(0);
    }
    program
        .parse(&std::fs::read_to_string(file).unwrap())
        .unwrap();
    let stage = program
        .stage(program.stage_by_name("test").unwrap())
        .unwrap();
    verify_derived(stage).unwrap();
    // jemalloc exit snapshots retain the same program in both modes.
    if mode == "stage" {
        black_box(stage);
        std::process::exit(0);
    }
    if mode == "indexed" {
        let index = stage.ssa_kind_index();
        black_box(&index);
        std::process::exit(0);
    }
    let batch: usize = mode.parse().unwrap();
    let roots: Vec<_> = stage
        .staged_function_arena()
        .iter()
        .flat_map(|f| f.specializations())
        .map(|spec| match spec.definition().definition(stage) {
            Language::Function { body, .. } => *body,
            _ => panic!("expected CFG function"),
        })
        .collect();
    measure("build", || {
        black_box(black_box(stage).ssa_kind_index()).storage_bytes()
    });
    let kinds = stage.ssa_kind_index();
    for item in stage.ssa_arena().iter() {
        let info = item.as_ref().expect("finalized");
        assert_eq!(kinds.get(info.id()), Some(info.kind()));
    }
    let mut jobs: [(&str, Query); 4] = [
        ("typed", walk::<false, true>),
        ("typed_index", walk::<true, true>),
        ("generic", walk::<false, false>),
        ("generic_index", walk::<true, false>),
    ];
    let (edges, adds) = jobs[0].1(&kinds, &roots);
    assert!(edges > 0);
    println!("counts,{edges},{adds}");
    println!(
        "storage,{},{}",
        stage.ssa_arena().len(),
        kinds.storage_bytes()
    );
    jobs.rotate_left(batch % 4);
    for (name, query) in jobs {
        assert_eq!(query(&kinds, &roots), (edges, adds));
        measure(name, || query(black_box(&kinds), black_box(&roots)));
    }
}
