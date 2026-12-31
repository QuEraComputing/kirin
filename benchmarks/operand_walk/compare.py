"""Build the operand-walk driver at several revisions and time them in pairs."""
import argparse
import collections
import json
import os
import pathlib
import shutil
import statistics
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parents[2]
HARNESS = ["benchmarks/operand_walk", "benchmarks/common"]
EXAMPLE = """
[[example]]
name = "operand_walk"
path = "benchmarks/operand_walk/rust/main.rs"
required-features = ["serde", "parser", "pretty"]
"""


def build(rev, work, target):
    """Check out `rev`, overlay this harness, and build the release driver."""
    tree = work / rev.replace("/", "_")
    subprocess.run(["git", "-C", ROOT, "worktree", "add", "--detach", tree, rev], check=True)
    for part in HARNESS:
        shutil.rmtree(tree / part, ignore_errors=True)
        shutil.copytree(ROOT / part, tree / part, ignore=shutil.ignore_patterns("results", "__pycache__"))
    manifest = tree / "Cargo.toml"
    if 'name = "operand_walk"' not in manifest.read_text():
        manifest.write_text(manifest.read_text() + EXAMPLE)
    subprocess.run(
        ["cargo", "build", "--release", "--locked", "--example", "operand_walk", "--features", "serde,parser,pretty"],
        cwd=tree, check=True, env={**os.environ, "CARGO_TARGET_DIR": str(target)},
    )
    binary = work / f"operand_walk-{tree.name}"
    shutil.copy(target / "release" / "examples" / "operand_walk", binary)
    subprocess.run(["git", "-C", ROOT, "worktree", "remove", "--force", tree], check=True)
    return binary


def main():
    parser = argparse.ArgumentParser(description=__doc__, usage="%(prog)s REV... [options] [-- DRIVER-ARGS...]")
    parser.add_argument("revs", nargs="+", help="revisions to compare; the first is the baseline")
    parser.add_argument("--rounds", type=int, default=8, help="paired rounds; build order rotates")
    parser.add_argument("--cpu", default="2", help="CPU to pin every run to (taskset)")
    parser.add_argument("--output", type=pathlib.Path, help="write every raw row as JSON lines")
    # Everything after `--` goes to the driver unchanged.
    argv = sys.argv[1:]
    split = argv.index("--") if "--" in argv else len(argv)
    args = parser.parse_args(argv[:split])
    extra = argv[split + 1:]
    with tempfile.TemporaryDirectory() as tmp:
        work = pathlib.Path(tmp)
        binaries = {rev: build(rev, work, work / "target") for rev in args.revs}
        rows = []
        for round in range(args.rounds):
            order = args.revs[round % len(args.revs):] + args.revs[:round % len(args.revs)]
            for rev in order:
                out = subprocess.run(
                    ["taskset", "-c", args.cpu, binaries[rev], *extra], check=True, capture_output=True, text=True
                ).stdout
                rows += [dict(json.loads(line), rev=rev, round=round) for line in out.splitlines()]
    if args.output:
        args.output.write_text("".join(json.dumps(row) + "\n" for row in rows))
    times = collections.defaultdict(list)
    for row in rows:
        times[(row["family"], row["size"], row["walk"], row["rev"])].append(row["us_per_walk"])
    keys = sorted({key[:3] for key in times}, key=lambda k: (k[2], k[0], k[1]))
    print("| walk | family | size | " + " | ".join(args.revs) + " |")
    print("|---|---|---:|" + "---:|" * len(args.revs))
    for key in keys:
        cells = [f"{statistics.median(times[(*key, rev)]):.1f}" for rev in args.revs]
        print(f"| {key[2]} | {key[0]} | {key[1]} | " + " | ".join(cells) + " |")


if __name__ == "__main__":
    main()
