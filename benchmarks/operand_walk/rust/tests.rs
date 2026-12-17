use super::*;

fn counts(family: &str, size: usize) -> Vec<Counts> {
    let mut ir = IR::new();
    ir.parse(&workload(family, size)).unwrap();
    let walker = Walker::new(ir.stages().next().unwrap());
    WALKS
        .iter()
        .map(|walk| walker.walk(Walk::parse(walk)))
        .collect()
}

#[test]
fn walks_agree_on_known_counts() {
    // `@step` contributes its add's two operands and its `ret` of that add.
    let step = Counts { edges: 3, adds: 1 };
    // 32 adds, each reading the previous add (except the first) and %y,
    // then `ret` reads the last add.
    let adds = Counts {
        edges: step.edges + 2 * 32 + 1,
        adds: step.adds + 31 + 1,
    };
    assert_eq!(counts("adds", 32), vec![adds; 3]);
    for family in ["mixed", "mixed_cfg", "random"] {
        let walks = counts(family, 64);
        assert!(walks.iter().all(|c| *c == walks[0]), "{family}: {walks:?}");
    }
}
