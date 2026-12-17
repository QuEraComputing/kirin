"""Run from the workspace root. Pin this process to one CPU for timing."""
import csv
import io
import json
import os
import statistics
import subprocess
import sys
from collections import defaultdict
from pathlib import Path

# Rows ending in this suffix time a kernel against a copy of itself compiled
# to a separate function. Their worst per-process deviation from 1 sets the
# noise band of their family at each size.
AA = "_aa"

# A band wider than this means code placement dominates the family: one A/A
# layout cannot bound it, so rows outside the band are inconclusive rather
# than a difference.
PLACEMENT_LIMIT = 0.10


def family(kernel):
    """Container rows time a short loop whose speed depends on where it sits
    in the binary, so they get their own band rather than sharing the band of
    the graph walks."""
    return "container" if kernel.startswith("container") else "graph"


def executable():
    build = subprocess.check_output(
        ["cargo", "+1.98.0", "build", "--locked", "--release", "--bench",
         "operand_cost", "--message-format=json"], text=True)
    for line in build.splitlines():
        msg = json.loads(line)
        if msg.get("target", {}).get("name") == "operand_cost" and msg.get("executable"):
            return msg["executable"]
    raise RuntimeError("missing benchmark executable")


def jemalloc_report(stderr):
    """Return the jemalloc stats object, ignoring any other stderr output."""
    key = stderr.rfind('"jemalloc"')
    start = stderr.rfind("{", 0, key) if key >= 0 else -1
    if start >= 0:
        try:
            return json.JSONDecoder().raw_decode(stderr, start)[0]["jemalloc"]
        except (json.JSONDecodeError, KeyError):
            pass
    raise RuntimeError("no jemalloc JSON stats on stderr; is JEMALLOC a jemalloc "
                       f"library that LD_PRELOAD loaded?\n--- stderr ---\n{stderr}")


def snapshot(exe, size, case, mode, rounds, jemalloc):
    env = dict(os.environ, LD_PRELOAD=jemalloc,
               MALLOC_CONF="tcache:false,narenas:1,stats_print:true,stats_print_opts:J")
    run = subprocess.run([exe, size, "0", mode, case, str(rounds)],
                         capture_output=True, text=True, env=env)
    if run.returncode:
        raise RuntimeError(f"snapshot {case} {mode} exited with {run.returncode}"
                           f"\n--- stderr ---\n{run.stderr}")
    report = jemalloc_report(run.stderr)
    arenas = report["stats.arenas"]
    stats = arenas.get("merged") or arenas["0"]
    allocations = sum(stats[k]["nmalloc"] for k in ("small", "large"))
    return report["stats"]["allocated"], allocations


def heap(exe, size, path, jemalloc):
    with path.open("w") as out:
        print("case,mode,live_bytes,build_allocations,walk_allocations_8x", file=out)
        for case in ("chain", "dag", "mixed", "cfg"):
            empty, startup = snapshot(exe, size, case, "base", 0, jemalloc)
            for mode in ("auto", "hand"):
                live, setup = snapshot(exe, size, case, mode, 0, jemalloc)
                _, walked = snapshot(exe, size, case, mode, 8, jemalloc)
                print(case, mode, live - empty, setup - startup, walked - setup,
                      sep=",", file=out)


def verdict(ratio, wins, band):
    if abs(ratio - 1) <= band or 0 < wins < 8:
        return "noise"
    if band > PLACEMENT_LIMIT:
        return "inconclusive"
    return "subject slower" if ratio > 1 else "subject faster"


def timings(exe, size, path):
    times = defaultdict(list)
    with path.open("w") as out:
        for batch in range(8):
            raw = subprocess.check_output([exe, size, str(batch)], text=True)
            out.write(raw if batch == 0 else raw.split("\n", 1)[1])
            samples = defaultdict(list)
            for row in csv.DictReader(io.StringIO(raw)):
                key = row["case"], row["kernel"]
                samples[key].append(tuple(int(row[k]) / int(row["repeats"])
                                          for k in ("subject_ns", "control_ns")))
            for key, pairs in samples.items():
                assert len(pairs) == 7
                times[key].append(tuple(map(statistics.median, zip(*pairs))))
    band = defaultdict(float)
    for (_, kernel), pairs in times.items():
        if kernel.endswith(AA):
            band[family(kernel)] = max([band[family(kernel)]]
                                       + [abs(s / c - 1) for s, c in pairs])
    bands = ", ".join(f"{k} {v:.3f}" for k, v in sorted(band.items()))
    print(f"# size {size}: noise bands from A/A rows: {bands}", flush=True)
    for (case, kernel), pairs in sorted(times.items()):
        assert len(pairs) == 8
        s, c = map(statistics.median, zip(*pairs))
        wins = sum(a < b for a, b in pairs)
        label = ("a/a control" if kernel.endswith(AA)
                 else verdict(s / c, wins, band[family(kernel)]))
        print(f"{size},{case},{kernel},{s:.2f},{c:.2f},{s / c:.3f},{wins},{label}",
              flush=True)


if __name__ == "__main__":
    jemalloc = os.environ.get("JEMALLOC")
    if jemalloc and not Path(jemalloc).is_file():
        sys.exit(f"JEMALLOC={jemalloc} is not a file")
    binary = executable()
    dest = Path("target/operand-cost")
    dest.mkdir(parents=True, exist_ok=True)
    print("size,case,kernel,subject_ns,control_ns,ratio,subject_wins_of_8,verdict")
    for n in sys.argv[1:] or ["4096", "32000"]:
        timings(binary, n, dest / f"samples-{n}.csv")
        if jemalloc:
            heap(binary, n, dest / f"heap-{n}.csv", jemalloc)
