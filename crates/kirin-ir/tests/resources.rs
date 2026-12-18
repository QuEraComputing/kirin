//! Shared declarations through nested dialects and independent stage storage.
#![cfg(feature = "derive")]

use kirin_ir::{Dialect, ResourceSchema};
use std::sync::atomic::{AtomicUsize, Ordering};

static CREATED: AtomicUsize = AtomicUsize::new(0);
struct Names(Vec<String>);
impl Default for Names {
    fn default() -> Self {
        CREATED.fetch_add(1, Ordering::Relaxed);
        Self(Vec::new())
    }
}
type Alias = Names;
#[derive(Default)]
struct Scratch(Vec<u32>);

#[derive(Clone, Debug, PartialEq, Dialect)]
#[kirin(type = u32, crate = kirin_ir, resources(Names, Scratch))]
struct Leaf;

#[derive(Clone, Debug, PartialEq, Dialect)]
#[kirin(type = u32, crate = kirin_ir)]
#[wraps]
struct Middle(Leaf);

#[derive(Clone, Debug, PartialEq, Dialect)]
#[kirin(type = u32, crate = kirin_ir, resources(Alias))]
#[wraps]
enum Language {
    Nested(Middle),
}

#[test]
fn stages_share_declarations_but_own_independent_values() {
    let schema = ResourceSchema::of::<Language>();
    assert_eq!(CREATED.load(Ordering::Relaxed), 0);
    let mut a = schema.new_stage();
    let b = schema.new_stage();
    assert_eq!(CREATED.load(Ordering::Relaxed), 2);

    a.get_mut::<Alias>().unwrap().0.push("value".into());
    a.get_mut::<Scratch>().unwrap().0.push(42);
    assert_eq!(a.get::<Names>().unwrap().0, ["value"]);
    assert_eq!(a.get::<Scratch>().unwrap().0, [42]);
    assert!(b.get::<Names>().unwrap().0.is_empty());
    assert!(b.get::<Scratch>().unwrap().0.is_empty());
    assert!(a.get::<String>().is_none());
    assert!(a.get_mut::<String>().is_none());
}

#[test]
#[ignore = "manual release benchmark"]
fn lookup_once_per_pass() {
    use kirin_ir::InternTable;
    use std::{hint::black_box, time::Instant};

    type Table = InternTable<u64>;
    let mut schema = ResourceSchema::default();
    schema.register::<Table>();
    let mut direct = Table::new();
    let mut stage = schema.new_stage();
    for i in 0..16 {
        direct.intern(i);
        stage.get_mut::<Table>().unwrap().intern(i);
    }

    const N: usize = 65_536;
    for round in 0..32 {
        for registered in [round % 2 == 0, round % 2 != 0] {
            let now = Instant::now();
            let table = if registered {
                black_box(&mut stage).get_mut::<Table>().unwrap()
            } else {
                black_box(&mut direct)
            };
            let sum: usize = (0..N).map(|i| table.intern((i % 16) as u64)).sum();
            let elapsed = now.elapsed();
            assert_eq!(sum, N / 16 * 120);
            if round >= 2 {
                println!("{round},{registered},{}", elapsed.as_nanos());
            }
        }
    }
}
