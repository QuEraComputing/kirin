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


def executable():
    build = subprocess.check_output(
        ["cargo", "+1.98.0", "build", "--locked", "--release", "--bench",
         "operand_cost", "--message-format=json"], text=True)
    for line in build.splitlines():
        msg = json.loads(line)
        if msg.get("target", {}).get("name") == "operand_cost" and msg.get("executable"):
            return msg["executable"]
    raise RuntimeError("missing benchmark executable")


def snapshot(exe, size, case, mode, rounds):
    env = dict(os.environ, LD_PRELOAD=os.environ["JEMALLOC"],
               MALLOC_CONF="tcache:false,narenas:1,stats_print:true,stats_print_opts:J")
    run = subprocess.run([exe, size, "0", mode, case, str(rounds)], check=True,
                         capture_output=True, text=True, env=env)
    report = json.loads(run.stderr)["jemalloc"]
    arenas = report["stats.arenas"]
    stats = arenas.get("merged") or arenas["0"]
    allocations = sum(stats[k]["nmalloc"] for k in ("small", "large"))
    return report["stats"]["allocated"], allocations


def heap(exe, size, path):
    with path.open("w") as out:
        print("case,mode,live_bytes,build_allocations,walk_allocations_8x", file=out)
        for case in ("chain", "dag", "mixed", "cfg"):
            empty, startup = snapshot(exe, size, case, "base", 0)
            for mode in ("auto", "hand"):
                live, setup = snapshot(exe, size, case, mode, 0)
                _, walked = snapshot(exe, size, case, mode, 8)
                print(case, mode, live - empty, setup - startup, walked - setup,
                      sep=",", file=out)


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
                                          for k in ("generated_ns", "hand_ns")))
            for key, pairs in samples.items():
                assert len(pairs) == 7
                times[key].append(tuple(map(statistics.median, zip(*pairs))))
    for (case, kernel), pairs in sorted(times.items()):
        assert len(pairs) == 8
        g, h = map(statistics.median, zip(*pairs))
        print(f"{size},{case},{kernel},{g:.2f},{h:.2f},{g / h:.3f},"
              f"{sum(a < b for a, b in pairs)}", flush=True)


if __name__ == "__main__":
    binary = executable()
    dest = Path("target/operand-cost")
    dest.mkdir(parents=True, exist_ok=True)
    print("size,case,kernel,generated_ns,hand_ns,ratio,generated_wins_of_8")
    for n in sys.argv[1:] or ["4096", "32000"]:
        timings(binary, n, dest / f"samples-{n}.csv")
        if os.environ.get("JEMALLOC"):
            heap(binary, n, dest / f"heap-{n}.csv")
