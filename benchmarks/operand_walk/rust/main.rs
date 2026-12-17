//! Operand-walk benchmark; see benchmarks/operand_walk/README.md.
//!
//! Times warm, read-only walks over every statement of every function body.
//! Each walk counts operand edges and how many of them a `add` defines.
use std::{hint::black_box, time::Instant};

use kirin::prelude::*;
use kirin_arith::Arith;

#[allow(dead_code)]
#[path = "../../common/rust/mod.rs"]
mod common;
use common::BenchmarkLanguage;

type IR = Program<StageInfo<BenchmarkLanguage>>;

const FAMILIES: [&str; 4] = ["adds", "mixed", "mixed_cfg", "random"];
const WALKS: [&str; 3] = ["typed", "for", "for_each"];

/// A walk kernel, parsed from its name once, outside the timer.
#[derive(Clone, Copy, Debug)]
enum Walk {
    Typed,
    For,
    ForEach,
}

impl Walk {
    fn parse(name: &str) -> Self {
        match name {
            "typed" => Walk::Typed,
            "for" => Walk::For,
            "for_each" => Walk::ForEach,
            _ => panic!("unknown walk {name}"),
        }
    }
}

const HEADER: &str = "stage @test fn @step(i64, i64) -> i64;\n\
specialize @test fn @step(i64, i64) -> i64 cfg {\n\
^entry(%a: i64, %b: i64) { %r = add %a, %b -> i64; ret %r; }\n}\n\
stage @test fn @benchmark(i64, i64) -> i64;\n\
specialize @test fn @benchmark(i64, i64) -> i64 cfg {\n\
^entry(%x: i64, %y: i64) {\n";

/// The `@benchmark` body: `size` payload operations ending in `ret`.
///
/// `mixed` rotates add, sub, constant and call; `mixed_cfg` also branches to
/// a new block every 16 operations, passing two values. `random` adds earlier
/// values sampled with replacement from a fixed-seed generator.
fn workload(family: &str, size: usize) -> String {
    let mut text = HEADER.to_string();
    let (mut prev, mut delta) = ("%x".to_string(), "%y".to_string());
    let mut seed: u64 = 715;
    for i in 0..size {
        let v = format!("%v{i}");
        let op = match family {
            "adds" => format!("add {prev}, {delta}"),
            "random" => {
                let mut pick = || {
                    seed = seed
                        .wrapping_mul(6364136223846793005)
                        .wrapping_add(1442695040888963407);
                    match (seed >> 33) as usize % (i + 2) {
                        0 => "%x".to_string(),
                        1 => "%y".to_string(),
                        k => format!("%v{}", k - 2),
                    }
                };
                let (lhs, rhs) = (pick(), pick());
                format!("add {lhs}, {rhs}")
            }
            "mixed" | "mixed_cfg" => match i % 4 {
                0 => format!("add {prev}, {delta}"),
                1 => format!("sub {prev}, {delta}"),
                2 => format!("constant {i}"),
                _ => format!("call.named @step({prev}, {delta})"),
            },
            _ => panic!("unknown family {family}"),
        };
        text.push_str(&format!("{v} = {op} -> i64;\n"));
        prev = v;
        if family == "mixed_cfg" && i % 16 == 15 && i + 1 < size {
            let (p, q) = (format!("%p{i}"), format!("%q{i}"));
            text.push_str(&format!(
                "br ^b{i}({prev}, {delta});\n}}\n^b{i}({p}: i64, {q}: i64) {{\n"
            ));
            (prev, delta) = (p, q);
        }
    }
    text.push_str(&format!("ret {prev};\n}}\n}}\n"));
    text
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Counts {
    edges: usize,
    adds: usize,
}

struct Walker<'a> {
    stage: &'a StageInfo<BenchmarkLanguage>,
    bodies: Vec<CFG>,
}

impl<'a> Walker<'a> {
    fn new(stage: &'a StageInfo<BenchmarkLanguage>) -> Self {
        let bodies = stage
            .statement_arena()
            .iter()
            .filter_map(|info| match info.definition() {
                BenchmarkLanguage::Function { body, .. } => Some(*body),
                _ => None,
            })
            .collect();
        Self { stage, bodies }
    }

    #[inline]
    fn count(&self, counts: &mut Counts, value: SSAValue) {
        counts.edges += 1;
        if let SSAKind::Result(stmt, _) = value.expect_info(self.stage).kind()
            && matches!(
                stmt.definition(self.stage),
                BenchmarkLanguage::Arith(Arith::Add { .. })
            )
        {
            counts.adds += 1;
        }
    }

    fn walk(&self, walk: Walk) -> Counts {
        match walk {
            Walk::Typed => self.walk_typed(),
            Walk::For => self.walk_for(),
            Walk::ForEach => self.walk_for_each(),
        }
    }

    /// Reads `add` operands from the fields; loops over `arguments()` otherwise.
    #[inline(never)]
    fn walk_typed(&self) -> Counts {
        self.visit(|counts, definition| match definition {
            BenchmarkLanguage::Arith(Arith::Add { lhs, rhs, .. }) => {
                self.count(counts, *lhs);
                self.count(counts, *rhs);
            }
            other => {
                for &arg in other.arguments() {
                    self.count(counts, arg);
                }
            }
        })
    }

    #[inline(never)]
    fn walk_for(&self) -> Counts {
        self.visit(|counts, definition| {
            for &arg in definition.arguments() {
                self.count(counts, arg);
            }
        })
    }

    #[inline(never)]
    fn walk_for_each(&self) -> Counts {
        self.visit(|counts, definition| {
            definition
                .arguments()
                .for_each(|&arg| self.count(counts, arg))
        })
    }

    /// Runs `kernel` on every statement; inlined so each walk is its own function.
    #[inline(always)]
    fn visit(&self, mut kernel: impl FnMut(&mut Counts, &BenchmarkLanguage)) -> Counts {
        let mut counts = Counts::default();
        for body in &self.bodies {
            for block in body.blocks(self.stage) {
                let mut cursor = block.first_statement(self.stage);
                while let Some(stmt) = cursor {
                    kernel(&mut counts, stmt.definition(self.stage));
                    cursor = block.next_statement(self.stage, stmt);
                }
            }
        }
        counts
    }
}

/// Median microseconds per walk over `groups` groups of at least ~20 ms.
fn time(walker: &Walker<'_>, walk: Walk, groups: usize) -> f64 {
    let start = Instant::now();
    black_box(walker.walk(walk));
    let once = start.elapsed().as_secs_f64().max(1e-7);
    let reps = ((0.02 / once) as usize).max(1);
    for _ in 0..reps {
        black_box(walker.walk(black_box(walk)));
    }
    let mut samples: Vec<f64> = (0..groups)
        .map(|_| {
            let start = Instant::now();
            for _ in 0..reps {
                black_box(walker.walk(black_box(walk)));
            }
            start.elapsed().as_secs_f64() * 1e6 / reps as f64
        })
        .collect();
    samples.sort_by(f64::total_cmp);
    samples[samples.len() / 2]
}

fn list<'a>(args: &'a [String], flag: &str, default: &[&'a str]) -> Vec<&'a str> {
    match args.iter().position(|arg| arg == flag) {
        Some(i) => args[i + 1].split(',').collect(),
        None => default.to_vec(),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let families = list(&args, "--families", &FAMILIES);
    let sizes = list(&args, "--sizes", &["256", "4096", "32000"]);
    let walks = list(&args, "--walks", &WALKS);
    let groups: usize = list(&args, "--groups", &["5"])[0].parse().unwrap();
    for family in &families {
        for size in &sizes {
            let size: usize = size.parse().unwrap();
            let mut ir = IR::new();
            ir.parse(&workload(family, size))
                .expect("generated workload parses");
            let stage = ir.stages().next().expect("one stage");
            let walker = Walker::new(stage);
            let expected = walker.walk(Walk::For);
            for name in &walks {
                let walk = Walk::parse(name);
                assert_eq!(walker.walk(walk), expected, "{name} disagrees");
                let us = time(&walker, walk, groups);
                println!(
                    "{{\"family\":\"{family}\",\"size\":{size},\"walk\":\"{name}\",\"edges\":{},\"adds\":{},\"us_per_walk\":{us:.3}}}",
                    expected.edges, expected.adds
                );
            }
        }
    }
}

#[cfg(test)]
mod tests;
