//! Text parsing benchmark; see benchmarks/parse/README.md.
use std::{hint::black_box, time::Instant};

use kirin::prelude::*;
use kirin_test_languages::{NamespacedLanguage, ScfFunctionLanguage, SimpleType};

// Parsing reads only the language and the shared workload builders.
#[allow(dead_code)]
#[path = "../../common/rust/mod.rs"]
mod common;
use common::{BenchmarkLanguage, workload};

/// The shape of toy-lang's `HighLevel`: a leading wrapped dialect whose
/// `call` has a typed variadic result list, before the arithmetic dialects.
#[derive(Debug, Clone, PartialEq, Dialect, HasParser)]
#[kirin(type = SimpleType)]
enum LeadingLanguage {
    #[wraps]
    Lexical(kirin_function::Lexical<SimpleType>),
    #[wraps]
    Arith(kirin_arith::Arith<SimpleType>),
    #[wraps]
    Cmp(kirin_cmp::Cmp<SimpleType>),
}

/// `size` small functions of four arithmetic operations each.
fn functions(size: usize) -> String {
    let mut text = String::new();
    for i in 0..size {
        text.push_str(&format!(
            "stage @test fn @f{i}(i64, i64) -> i64;\nspecialize @test fn @f{i}(i64, i64) -> i64 cfg {{\n^entry(%a: i64, %b: i64) {{\n%s = add %a, %b -> i64;\n%t = sub %s, %b -> i64;\n%u = add %t, %a -> i64;\n%v = sub %u, %b -> i64;\nret %v;\n}}\n}}\n"
        ));
    }
    text
}

/// A chain of `size` operations in a language whose dialects are namespaced.
fn namespaced(size: usize) -> String {
    let mut text = String::from(
        "stage @test fn @benchmark(i64, i64) -> i64;\nspecialize @test fn @benchmark(i64, i64) -> i64 cfg {\n^entry(%x: i64, %y: i64) {\n%a0 = arith.add %x, %y -> i64;\n",
    );
    for i in 1..size {
        let op = if i % 2 == 0 { "add" } else { "sub" };
        text.push_str(&format!("%a{i} = arith.{op} %a{}, %y -> i64;\n", i - 1));
    }
    text.push_str(&format!("func.ret %a{};\n}}\n}}\n", size - 1));
    text
}

/// A chain of `size / 2` `scf.if` statements, one operation in each arm.
fn scf(size: usize) -> String {
    let mut text = String::from(
        "stage @test fn @benchmark(i64, i64) -> i64;\nspecialize @test fn @benchmark(i64, i64) -> i64 cfg {\n^entry(%x: i64, %c: i64) {\n%r0 = add %x, %x -> i64;\n",
    );
    let steps = size / 2;
    for i in 1..=steps {
        let p = i - 1;
        text.push_str(&format!(
            "%r{i} = if %c then block ^t{i}() {{\n%l{i} = add %r{p}, %x -> i64;\nyield %l{i};\n}} else block ^e{i}() {{\n%m{i} = sub %r{p}, %x -> i64;\nyield %m{i};\n}} -> i64;\n"
        ));
    }
    text.push_str(&format!("ret %r{steps};\n}}\n}}\n"));
    text
}

/// Time fresh program construction, parsing and IR emission of `text`.
fn time<L>(text: &str, repeats: usize, warmups: usize) -> (usize, Vec<f64>)
where
    Program<StageInfo<L>>: ParseProgramText,
    L: Dialect,
{
    let parse = || {
        let mut ir = Program::<StageInfo<L>>::new();
        ir.parse(black_box(text))
            .expect("generated workload parses");
        ir
    };
    let statements = parse()
        .stages()
        .next()
        .map_or(0, |stage| stage.statement_arena().iter().count());
    for _ in 0..warmups {
        drop(black_box(parse()));
    }
    let mut samples = Vec::with_capacity(repeats);
    for _ in 0..repeats {
        let start = Instant::now();
        let ir = black_box(parse());
        samples.push(start.elapsed().as_secs_f64());
        drop(ir); // destruction is outside the timer
    }
    (statements, samples)
}

fn main() {
    let mut args = std::env::args().skip(1);
    let family = args.next().expect(
        "family: a shared workload (chain, diamond, nested_cfg, loop, calls, calls_same, recursion), functions, leading, namespaced or scf",
    );
    let size: usize = args.next().expect("size").parse().unwrap();
    let repeats: usize = args.next().unwrap_or("30".into()).parse().unwrap();
    let warmups: usize = args.next().unwrap_or("5".into()).parse().unwrap();
    assert!(size > 1 && repeats > 0);
    let (text, (statements, samples)) = match family.as_str() {
        "functions" => {
            let text = functions(size);
            let timed = time::<BenchmarkLanguage>(&text, repeats, warmups);
            (text, timed)
        }
        "leading" => {
            let text = functions(size);
            let timed = time::<LeadingLanguage>(&text, repeats, warmups);
            (text, timed)
        }
        "namespaced" => {
            let text = namespaced(size);
            let timed = time::<NamespacedLanguage>(&text, repeats, warmups);
            (text, timed)
        }
        "scf" => {
            let text = scf(size);
            let timed = time::<ScfFunctionLanguage>(&text, repeats, warmups);
            (text, timed)
        }
        shared => {
            let text = workload::workload(shared, size);
            let timed = time::<BenchmarkLanguage>(&text, repeats, warmups);
            (text, timed)
        }
    };
    let mut sorted = samples.clone();
    sorted.sort_by(f64::total_cmp);
    println!(
        "{}",
        serde_json::json!({
            "implementation": "rust", "family": family, "size": size,
            "statements": statements, "text_bytes": text.len(),
            "warmups": warmups, "median_seconds": sorted[sorted.len() / 2],
            "samples_seconds": samples,
        })
    );
}
