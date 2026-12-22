"""Compare the two kirin-ir use stores in alternating pairs on a single CPU."""

import argparse
import csv
import json
import random
import statistics
import subprocess
from collections import defaultdict


def build(indexed):
    command = ["cargo", "+1.98.0", "bench", "--locked", "-p", "kirin-ir",
               "--bench", "use_index", "--no-run", "--message-format=json"]
    if indexed:
        command.extend(["--features", "indexed-uses"])
    lines = subprocess.check_output(command, text=True).splitlines()
    target, = (obj for obj in map(json.loads, lines)
               if obj.get("executable") and obj["target"]["name"] == "use_index")
    assert ("indexed-uses" in target["features"]) == indexed
    return target["executable"]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cpu", type=int, required=True)
    parser.add_argument("--pairs", type=int, default=30)
    args = parser.parse_args()
    if args.pairs < 1:
        parser.error("--pairs must be positive")
    binaries = [build(False), build(True)]
    results = defaultdict(lambda: [[], []])
    for trial in range(-3, args.pairs):
        for mode in ([0, 1] if trial % 2 else [1, 0]):
            proc = subprocess.run(["taskset", "-c", str(args.cpu), binaries[mode]],
                                  capture_output=True, check=True, text=True)
            if trial == 0:
                print(("indexed" if mode else "default"), proc.stderr.strip())
            if trial < 0:
                continue
            for row in csv.DictReader(proc.stdout.splitlines()):
                fanout = int(row.pop("fanout"))
                for workload, value in row.items():
                    results[workload, fanout][mode].append(float(value))
    rng = random.Random(42)
    print("workload fanout default_p50 default_p95 indexed_p50 indexed_p95 indexed/default 95%_CI")
    for (workload, fanout), pair in sorted(results.items()):
        ratios = [b / a for a, b in zip(*pair, strict=True)]
        assert len(ratios) == args.pairs
        boot = sorted(statistics.median(rng.choices(ratios, k=args.pairs)) for _ in range(5000))
        stats = [x for xs in pair for x in (statistics.median(xs), sorted(xs)[-(args.pairs // 20 + 1)])]
        print(workload, fanout, *(f"{x:.1f}" for x in stats),
              f"{statistics.median(ratios):.3f} [{boot[124]:.3f}, {boot[4874]:.3f}]")


if __name__ == "__main__":
    main()
