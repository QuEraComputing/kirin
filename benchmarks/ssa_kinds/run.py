"""Pinned, paired kind queries and optional separate jemalloc snapshots."""
import csv
import json
import os
import random
import subprocess
from collections import defaultdict
from pathlib import Path
from statistics import median

TARGET = Path(os.environ.get("CARGO_TARGET_DIR", "target"))
BIN = TARGET / "release/examples/ssa_kinds"
OUT = TARGET / "ssa-kinds"
CASES = [(kind, n) for n in (4096, 32000, 100000)
         for kind in ("chain", "dag", "mixed", "cfg")]


def fixture(kind, n):
    lines = ["stage @test fn @main(i64, i64) -> i64;",
             "specialize @test fn @main(i64, i64) -> i64 cfg {",
             "  ^entry(%a: i64, %b: i64) {"]
    a, b = "%a", "%b"
    if kind == "chain":
        for name, x in (("live", a), ("dead", b)):
            for i in range(n // 2):
                lines.append(f"    %{name}{i} = add {x}, %b -> i64;")
                x = f"%{name}{i}"
        a = f"%live{n // 2 - 1}"
    elif kind == "dag":
        rng = random.Random(715)
        values = [a, b]
        for i in range(n):
            lhs, rhs = rng.choices(values, k=2)
            lines.append(f"%v{i} = add {lhs}, {rhs} -> i64;")
            values.append(f"%v{i}")
        a = values[-1]
    else:
        rng = random.Random(752)
        for start in range(0, n, 16):
            if kind == "cfg" and start:
                lines.extend([f"br ^b{start}({a}, {b});", "}",
                              f"^b{start}(%x{start}: i64, %y{start}: i64) {{"])
                a, b = f"%x{start}", f"%y{start}"
            ops = ["constant", "call", "add", "sub"] * 4
            rng.shuffle(ops)
            for i, op in enumerate(ops, start):
                if op == "constant":
                    rhs, b = f"constant {i % 47 + 1}", f"%v{i}"
                else:
                    rhs = f"call.named @id({a})" if op == "call" else f"{op} {a}, {b}"
                    a = f"%v{i}"
                lines.append(f"    %v{i} = {rhs} -> i64;")
    lines.extend([f"    ret {a};", "  }", "}"])
    if kind in ("mixed", "cfg"):
        lines.extend(["stage @test fn @id(i64) -> i64;",
                      "specialize @test fn @id(i64) -> i64 cfg {",
                      "  ^entry(%arg: i64) { ret %arg; }", "}"])
    return "\n".join(lines) + "\n"


def allocated(path, mode):
    env = dict(os.environ, LD_PRELOAD=os.environ["JEMALLOC"],
               MALLOC_CONF="narenas:1,tcache:false,stats_print:true,stats_print_opts:J")
    run = subprocess.run([BIN, path, mode], check=True, env=env, stderr=subprocess.PIPE)
    return json.loads(run.stderr)["jemalloc"]["stats"]["allocated"]


if __name__ == "__main__":
    OUT.mkdir(parents=True, exist_ok=True)
    jobs = [(k, n, batch) for k, n in CASES for batch in range(8)]
    random.Random(715).shuffle(jobs)
    for kind, n in CASES:
        (OUT / f"{kind}-{n}.kirin").write_text(fixture(kind, n))

    samples = defaultdict(list)
    with (OUT / "samples.csv").open("w") as stream:
        writer = csv.writer(stream)
        writer.writerow(("kind", "n", "batch", "query", "repeat_or_slots", "ns_or_bytes"))
        for kind, n, batch in jobs:
            path = OUT / f"{kind}-{n}.kirin"
            rows = subprocess.check_output([BIN, path, str(batch)], text=True).splitlines()
            groups = defaultdict(list)
            for name, a, b in csv.reader(rows):
                writer.writerow((kind, n, batch, name, a, b))
                if name == "counts":
                    edges = 2 * n + 1 if kind in ("chain", "dag") else 5 * n // 4 + 2
                    if kind == "cfg":
                        edges += 2 * (n // 16 - 1)
                    assert int(a) == edges
                else:
                    groups[name].append(int(b) / int(a) / 1000)
            assert len(groups) == 5 and all(len(g) == 7 for g in groups.values())
            for name, times in groups.items():
                samples[kind, n, name].append(median(times))

    print("kind,n,build_us,typed_us,typed_index_us,generic_us,generic_index_us")
    for kind, n in CASES:
        print(kind, n, *(round(median(samples[kind, n, q]), 2) for q in
                         ("build", "typed", "typed_index", "generic", "generic_index")), sep=",")
    if os.environ.get("JEMALLOC"):
        print("kind,n,stage_bytes,indexed_bytes,delta_bytes")
        for kind, n in CASES:
            path = OUT / f"{kind}-{n}.kirin"
            empty, stage, indexed = (allocated(path, m) for m in ("empty", "stage", "indexed"))
            print(kind, n, stage - empty, indexed - empty, indexed - stage, sep=",")
