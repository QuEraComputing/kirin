use super::{PREFIX, Positions};
use crate::{DiGraph, Id, Statement, Use};

#[test]
fn wide_operands_and_graph_yields_cannot_alias_dense_slots() {
    let mut p = Positions::default();
    let stmt = Statement::from(Id::from_raw(0));
    let graph = DiGraph::from(Id::from_raw(0));
    let sites = [
        Use::StatementOperand { stmt, index: 0 },
        Use::StatementOperand { stmt, index: 1 },
        Use::StatementOperand { stmt, index: 2 },
        Use::DiGraphYield { graph, index: 2 },
    ];
    for (i, &site) in sites.iter().enumerate() {
        p.put(site, i);
    }
    p.put(sites[0], u32::MAX as usize);
    assert_eq!(p.get(sites[0]), None);
    for (index, &site) in sites.iter().enumerate().skip(1) {
        assert_eq!(p.get(site), Some(index));
        p.forget(site);
        assert_eq!(p.get(site), None);
    }
}

#[test]
fn promotion_retains_wide_and_yield_sites_and_handles_late_statements() {
    let mut p = Positions::new(128);
    let arg = |raw, index| Use::StatementOperand {
        stmt: Statement::from(Id::from_raw(raw)),
        index,
    };
    let graph = Use::DiGraphYield {
        graph: DiGraph::from(Id::from_raw(0)),
        index: 3,
    };
    p.put(graph, 40);
    p.put(arg(1, 3), 41);
    for i in 0..16 {
        p.put(arg(i, 0), i + PREFIX);
    }
    assert_eq!(p.pair_capacity(), 0);
    p.forget(arg(1, 0));
    p.put(arg(16, 1), 50);
    assert_eq!(p.pair_capacity(), 0);
    p.put(arg(17, 1), 51);
    assert!(p.pair_capacity() >= 128);
    p.put(arg(128, 0), 52);
    assert_eq!(p.get(arg(128, 0)), Some(52));
    assert_eq!(p.get(arg(1, 0)), None);
    assert_eq!(p.get(arg(15, 0)), Some(15 + PREFIX));
    assert_eq!(p.get(graph), Some(40));
    assert_eq!(p.get(arg(1, 3)), Some(41));
}

#[test]
fn tail_updates_across_sparse_wide_and_dense_sites() {
    use super::PROMOTE;
    use super::removal::List;

    let narrow = |raw| Use::StatementOperand {
        stmt: Statement::from(Id::from_raw(raw)),
        index: raw % 2,
    };
    let wide = Use::StatementOperand {
        stmt: Statement::from(Id::from_raw(0)),
        index: 3,
    };
    let graph = Use::DiGraphYield {
        graph: DiGraph::from(Id::from_raw(0)),
        index: 3,
    };

    // Exercise the same mutations before and after dense column promotion.
    for statements in [2048, 80] {
        let mut positions = Positions::new(statements);
        let mut list: List = (0..PROMOTE + 4).map(narrow).collect();
        list.extend([wide, graph]);
        positions.record(0, &list, 0);
        assert_eq!(positions.pair_capacity() == 0, statements == 2048);
        for site in [narrow(PROMOTE), graph, wide, narrow(PROMOTE + 1)] {
            let mut expected = list.clone();
            let index = expected.iter().position(|s| *s == site).unwrap();
            expected.swap_remove(index);
            positions.remove(0, &mut list, site);
            assert_eq!(list, expected);
            assert_eq!(positions.get(site), None);
            for (offset, &remaining) in list.iter().enumerate() {
                assert_eq!(
                    positions.get(remaining),
                    (offset >= PREFIX).then_some(offset)
                );
            }
        }
    }
}

#[test]
fn tail_hint_must_match_the_complete_site_before_it_is_cleared() {
    use super::PROMOTE;

    let mut positions = Positions::default();
    let stmt = Statement::from(Id::from_raw(0));
    let first = Use::StatementOperand { stmt, index: 0 };
    let second = Use::StatementOperand { stmt, index: 1 };
    let graph = Use::DiGraphYield {
        graph: DiGraph::from(Id::from_raw(0)),
        index: 0,
    };
    let mut list = vec![second; PROMOTE + 1];
    for site in [first, graph] {
        positions.put(site, PROMOTE);
        assert_eq!(positions.take_tail(&list, site), None);
        assert_eq!(positions.get(site), Some(PROMOTE));
        list[PROMOTE] = site;
        assert_eq!(positions.take_tail(&list, site), Some(PROMOTE));
        assert_eq!(positions.get(site), None);
        list[PROMOTE] = second;
    }
}
