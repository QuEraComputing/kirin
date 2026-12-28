"""Exercise release planning against small histories with real branches and tags."""

import sys
import json
import subprocess
from pathlib import Path

import pytest

SCRIPT = Path(__file__).resolve().parents[1] / ".github/scripts/release_plan.py"


def git(repo, *args):
    return subprocess.check_output(["git", "-C", str(repo), *args], text=True).strip()


def commit(repo, message):
    git(repo, "commit", "--allow-empty", "-qm", message)
    return git(repo, "rev-parse", "HEAD")


def run_plan(repo, *args):
    result = subprocess.run(
        [sys.executable, str(SCRIPT), *args],
        cwd=repo,
        check=True,
        text=True,
        capture_output=True,
    )
    return dict(line.split("=", 1) for line in result.stdout.splitlines())


@pytest.fixture
def repo(tmp_path):
    git(tmp_path, "init", "-qb", "main")
    git(tmp_path, "config", "user.name", "Release test")
    git(tmp_path, "config", "user.email", "release-test@example.org")
    git(tmp_path, "config", "commit.gpgsign", "false")
    project = tmp_path / "pyproject.toml"
    project.write_text('[project]\nversion = "0.24.0-dev"\n', encoding="utf-8")
    git(tmp_path, "add", "pyproject.toml")
    commit(tmp_path, "chore: initialize project")
    return tmp_path


def release_from(repo, version, source, message):
    branch = "release-" + version.rsplit(".", 1)[0].replace(".", "-")
    git(repo, "switch", "-q", "-c", branch, source)
    release = commit(repo, message)
    git(repo, "tag", f"v{version}", release)
    git(repo, "update-ref", f"refs/remotes/origin/{branch}", release)
    git(repo, "switch", "-q", "main")
    return release


def test_bootstrap_from_legacy_tag_off_main(repo):
    source = git(repo, "rev-parse", "HEAD")
    release_from(repo, "0.23.0", source, "chore: release 0.23.0")
    tip = commit(repo, "fix(ir): preserve order")
    assert run_plan(repo, "weekly") == {
        "patch_branch": "release-0-23",
        "new_branch": "release-0-24",
        "version": "0.24.0",
        "source": tip,
    }


@pytest.mark.parametrize(
    ("message", "version"),
    [
        ("docs: explain usage", ""),
        ("fix: preserve order", ""),
        ("feat(ir): add a pass", "0.25.0"),
        ("feat(ir)!: remove an opcode", "0.25.0"),
        ("fix: remove an opcode\n\nBREAKING CHANGE: update callers", "0.25.0"),
    ],
)
def test_weekly_uses_only_commits_after_the_release_source(repo, message, version):
    source = commit(repo, "feat: already released")
    release_from(
        repo, "0.24.0", source, f"chore: release 0.24.0\n\nRelease-Source: {source}"
    )
    commit(repo, message)
    result = run_plan(repo, "weekly")
    assert result["patch_branch"] == "release-0-24"
    assert result["version"] == version


def test_breaking_changes_bump_major_after_stable_release(repo):
    source = git(repo, "rev-parse", "HEAD")
    release_from(
        repo, "1.2.0", source, f"chore: release 1.2.0\n\nRelease-Source: {source}"
    )
    commit(repo, "fix!: remove an opcode")
    result = run_plan(repo, "weekly")
    assert result["new_branch"] == "release-2-0"
    assert result["version"] == "2.0.0"


@pytest.mark.parametrize(
    ("message", "labels", "branch"),
    [
        ("fix(ir): preserve order", [], "release-0-23"),
        ("fix: preserve order", ["no-backport"], ""),
        ("fix: preserve order", ["no-backport", "backport 0.23"], ""),
        ("fix!: remove an opcode", [], ""),
        ("fix!: remove an opcode", ["backport 0.23"], ""),
        ("fix: remove an opcode\n\nBREAKING-CHANGE: update callers", [], ""),
        ("docs: explain usage", ["backport 0.22"], ""),
        ("docs: explain usage", ["backport v0.23"], "release-0-23"),
        ("fix: preserve order", ["backport 0.22"], "release-0-23"),
    ],
)
def test_backport_only_targets_latest_released_minor(repo, message, labels, branch):
    source = git(repo, "rev-parse", "HEAD")
    release_from(repo, "0.22.0", source, "chore: release 0.22.0")
    release_from(repo, "0.23.0", source, "chore: release 0.23.0")
    git(repo, "tag", "v0.22.19", "release-0-22")
    event = repo / "event.json"
    event.write_text(
        json.dumps(
            {
                "pull_request": {
                    "merge_commit_sha": commit(repo, message),
                    "labels": [{"name": label} for label in labels],
                }
            }
        ),
        encoding="utf-8",
    )
    assert run_plan(repo, "backport", str(event)) == {"branch": branch}


def test_patch_skips_a_tagged_branch_until_its_tree_changes(repo):
    source = git(repo, "rev-parse", "HEAD")
    release_from(repo, "0.23.0", source, "chore: release 0.23.0")
    git(repo, "switch", "-q", "release-0-23")
    assert run_plan(repo, "patch", "release-0-23") == {"pending": "false"}

    (repo / "fix.txt").write_text("fix", encoding="utf-8")
    git(repo, "add", "fix.txt")
    fix = commit(repo, "fix: backport to the previous minor")
    assert run_plan(repo, "patch", "release-0-23") == {"pending": "true"}

    git(repo, "tag", "v0.23.1", fix)
    assert run_plan(repo, "patch", "release-0-23") == {"pending": "false"}


@pytest.mark.parametrize(
    "edit", [None, "metadata", "dependency", "wrong-version", "other-file"]
)
def test_verify_automated_release_is_version_only(repo, edit):
    project = repo / "pyproject.toml"
    lock = repo / "uv.lock"
    other = repo / "other.txt"
    project.write_text(
        '[project]\nname = "kirin-toolchain"\nversion = "0.23.0"\n', encoding="utf-8"
    )
    lock.write_text(
        '[[package]]\nname = "kirin-toolchain"\nversion = "0.23.0"\n'
        'source = { editable = "." }\n'
        '[[package]]\nname = "example"\nversion = "2.0.0"\n',
        encoding="utf-8",
    )
    other.write_text("before", encoding="utf-8")
    git(repo, "add", "pyproject.toml", "uv.lock", "other.txt")
    commit(repo, "chore: prepare release files")

    project_text = project.read_text(encoding="utf-8").replace("0.23.0", "0.23.1")
    lock_text = lock.read_text(encoding="utf-8").replace("0.23.0", "0.23.1")
    if edit == "metadata":
        project_text += 'description = "unexpected change"\n'
    elif edit == "dependency":
        lock_text = lock_text.replace("2.0.0", "2.1.0")
    elif edit == "wrong-version":
        lock_text = lock_text.replace("0.23.1", "0.23.2")
    elif edit == "other-file":
        other.write_text("after", encoding="utf-8")
    project.write_text(project_text, encoding="utf-8")
    lock.write_text(lock_text, encoding="utf-8")

    result = subprocess.run([sys.executable, str(SCRIPT), "verify", "0.23.1"], cwd=repo)
    assert (result.returncode == 0) == (edit is None)
