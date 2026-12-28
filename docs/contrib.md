# Contributing

Please see [Installation](install.md) for instructions on how to set up your development environment.

## Pre-commit hooks

We use `pre-commit` to run the linter checks before you commit your changes. The pre-commit hooks are installed as part of the development dependencies. You can setup `pre-commit` using the following command:

```bash
pre-commit install
```

This will run the linter checks before you commit your changes. If the checks fail, the commit will be
rejected. Most of the following sections can be checked by the pre-commit hooks.

## Running the tests

We use `pytest` for testing. To run the tests, simply run:

```bash
pytest
```

or for a specific test file with the `-s` flag to show the output of the program:

```bash
pytest -s tests/test_program.py
```

lots of tests contains pretty printing of the IR themselves, so it's useful to see the output.

## Releases and backports

Use [Conventional Commit](https://www.conventionalcommits.org/en/v1.0.0/) titles for PRs
into `main`. Kirin uses the PR title and body when squash merging. During the
initial development phase of [Semantic Versioning](https://semver.org/#spec-item-4),
features and breaking changes bump the minor version (`0.24.x` to `0.25.0`).
Compatible fixes ship in patch releases. Maintainers choose when to declare a
stable public API with `1.0.0`. From `1.0.0` onward, a breaking change bumps the
major version. Mark breaking changes with a `!` after the type or scope or with a
`BREAKING CHANGE:` footer.

**Friday releases** runs at 5 p.m. Eastern time. It first cuts a patch from the most recently
released minor branch if it has changes since its last tag. It then creates a new
`release-MAJOR-MINOR` branch and its initial tag if `main` has a qualifying change.
The first run can promote the existing `0.24.0-dev` series to `v0.24.0`. Subsequent
runs read commits since the previous release's source commit on `main`. You can
run the workflow manually from `main` with **dry run** enabled to see the versions
and test the builds without pushing.

A merged `fix:` PR without a breaking-change marker opens a backport PR against
the last released minor line, such as `release-0-23` while `main` develops 0.24.
Use `no-backport` to opt out or an explicit label such as `backport 0.23` to
request a reviewed backport to that same line. Commits marked as breaking are
excluded from automated backports. Backport PRs go through ordinary
CI and review. Add `release-patch` before merging a backport PR to ship an urgent
patch, or leave it for the Friday batch.

The release and backport workflows share the repository's GitHub App. Its
installation needs write access to Contents and Pull requests. Give the
dedicated release App bypass access on the release-branch ruleset so tested
version bumps can publish directly. The workflow checks that the release commit
changes only the package version in `pyproject.toml` and `uv.lock`. Normal PRs
follow the repository's review rules. Run **App token check** after changing
the installation.

## Code style

We use `black` for code formatting. Besides the linter requirements, we also require the following
good-to-have practices:

### Naming

- try not to use abbreviation as names, unless it's a common abbreviation like `idx` for `index`
- try not create a lot of duplicated name prefix unless the extra information is necessary when accessing the class object.
- try to use `snake_case` for naming variables and functions, and `CamelCase` for classes.

### Comments

- try not to write comments, unless it's really necessary. The code should be self-explanatory.
- if you have to write comments, try to use `NOTE:`, `TODO:` `FIXME:` tags to make it easier to search for them.

## Documentation

We use `just` for mangaging command line tools and scripts. It should be installed when you run `uv sync`. To build the documentation, simply run:

```bash
just doc
```

This will launch a local server to preview the documentation. You can also run `just doc-build` to build the documentation without launching the server.

## License

By contributing to this project, you agree to license your contributions under the Apache License 2.0 with LLVM Exceptions.
