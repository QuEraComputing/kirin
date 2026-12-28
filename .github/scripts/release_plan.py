#!/usr/bin/env python3
"""Plan Friday releases and select the one branch eligible for backports."""

import re
import sys
import json
import tomllib
import argparse
import subprocess
from pathlib import Path

from next_version import branch_minor, read_version, parse_version

CONVENTIONAL = re.compile(r"^([a-z]+)(?:\([^()]+\))?(!)?:\s+\S")
BREAKING = re.compile(r"^(?:BREAKING CHANGE|BREAKING-CHANGE):\s+\S", re.MULTILINE)
BACKPORT = re.compile(r"^backport v?(\d+)\.(\d+)$")


def git(*args):
    return subprocess.check_output(["git", *args], text=True).strip()


def commit_change(message):
    subject, _, body = message.partition("\n")
    header = CONVENTIONAL.match(subject)
    if BREAKING.search(body) or (header and header[2]):
        return "breaking"
    if header:
        return {"feat": "feature", "fix": "fix"}.get(header[1])
    return None


def release_tags():
    tags = [parse_version(tag[1:]) for tag in git("tag", "--list", "v*").splitlines()]
    return sorted(tag for tag in tags if tag is not None)


def release_branch(version):
    return f"release-{version[0]}-{version[1]}"


def latest_series(tags):
    series = [tag for tag in tags if tag[2] == 0]
    if not series:
        raise ValueError("no stable vMAJOR.MINOR.0 tag found")
    return series[-1]


def weekly_plan(tags):
    last_release = latest_series(tags)
    release_tag = "v" + ".".join(map(str, last_release))
    source = git("rev-parse", "HEAD")
    cutoff = git(
        "show",
        "-s",
        "--format=%(trailers:key=Release-Source,valueonly)",
        f"{release_tag}^{{commit}}",
    )
    if not cutoff:
        # Legacy releases were cut off main without recording their source.
        cutoff = git("merge-base", source, release_tag)
    if (
        not re.fullmatch(r"[0-9a-f]{40}", cutoff)
        or cutoff not in git("rev-list", "--first-parent", source).splitlines()
    ):
        raise ValueError(f"release source for {release_tag} is outside main's history")

    messages = git("log", "--first-parent", "-z", "--format=%B", f"{cutoff}..{source}")
    changes = {commit_change(message) for message in messages.split("\0") if message}
    previous_branch = release_branch(last_release)
    branches = git("for-each-ref", "--format=%(refname:strip=3)", "refs/remotes/origin")
    if previous_branch not in branches.splitlines():
        raise ValueError(f"{release_tag} has no {previous_branch} branch")

    current = read_version(Path("pyproject.toml").read_text(encoding="utf-8"))
    major, minor, _ = last_release
    next_series = None
    if major > 0 and "breaking" in changes:
        next_series = (major + 1, 0, 0)
    elif changes & {"feature", "breaking"} or (
        last_release == (0, 23, 0) and current == "0.24.0-dev" and messages
    ):
        # Start the existing 0.24 development series, then use commits alone.
        next_series = (major, minor + 1, 0)

    return {
        "patch_branch": previous_branch,
        "new_branch": release_branch(next_series) if next_series else "",
        "version": ".".join(map(str, next_series)) if next_series else "",
        "source": source,
    }


def backport_target(tags, commit, labels):
    if "no-backport" in labels:
        return ""
    latest = latest_series(tags)
    requested = {
        match.groups() for label in labels if (match := BACKPORT.fullmatch(label))
    }
    line = tuple(map(str, latest[:2]))
    invalid = requested - {line}
    if invalid:
        print(
            f"::warning::Ignoring backport labels outside {release_branch(latest)}.",
            file=sys.stderr,
        )
    change = commit_change(git("show", "-s", "--format=%B", commit))
    if change != "breaking" and (line in requested or change == "fix"):
        return release_branch(latest)
    return ""


def patch_pending(tags, branch):
    series = branch_minor(branch)
    if series is None:
        raise ValueError(f"invalid release branch {branch!r}")
    matching = [tag for tag in tags if tag[:2] == series]
    if not matching:
        # Preserve manual tagging for a release branch without any tags yet.
        return True
    tag = "v" + ".".join(map(str, matching[-1]))
    git("merge-base", "--is-ancestor", tag, "HEAD")
    return bool(git("diff", "--name-only", tag, "HEAD"))


def verify_version_change(version):
    changed = set(git("diff", "--name-only", "HEAD").splitlines())
    if changed != {"pyproject.toml", "uv.lock"}:
        raise ValueError(
            "automated releases must change only pyproject.toml and uv.lock"
        )

    project = tomllib.loads(git("show", "HEAD:pyproject.toml"))
    project["project"]["version"] = version
    if project != tomllib.loads(Path("pyproject.toml").read_text(encoding="utf-8")):
        raise ValueError("automated releases can change only the project version")

    lock = tomllib.loads(git("show", "HEAD:uv.lock"))
    (package,) = (
        entry
        for entry in lock["package"]
        if entry["name"] == project["project"]["name"]
        and entry.get("source") == {"editable": "."}
    )
    package["version"] = version
    if lock != tomllib.loads(Path("uv.lock").read_text(encoding="utf-8")):
        raise ValueError(
            "automated releases can change only the locked project version"
        )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("weekly")
    backport = commands.add_parser("backport")
    backport.add_argument("event", type=Path)
    patch = commands.add_parser("patch")
    patch.add_argument("branch")
    verify = commands.add_parser("verify")
    verify.add_argument("version")
    args = parser.parse_args()
    if args.command == "verify":
        try:
            verify_version_change(args.version)
        except ValueError as error:
            parser.exit(1, f"{error}\n")
        return

    tags = release_tags()
    if args.command == "weekly":
        outputs = weekly_plan(tags)
    elif args.command == "backport":
        pr = json.loads(args.event.read_text(encoding="utf-8"))["pull_request"]
        labels = {label["name"] for label in pr["labels"]}
        outputs = {"branch": backport_target(tags, pr["merge_commit_sha"], labels)}
    else:
        outputs = {"pending": str(patch_pending(tags, args.branch)).lower()}
    for name, value in outputs.items():
        print(f"{name}={value}")


if __name__ == "__main__":
    main()
