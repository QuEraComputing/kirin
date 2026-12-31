use assert_cmd::Command;
use predicates::prelude::*;

#[allow(deprecated)]
fn toy_lang() -> Command {
    Command::cargo_bin("toy-lang").unwrap()
}

#[test]
fn test_parse_add() {
    toy_lang()
        .args(["parse", "programs/add.kirin"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .assert()
        .success()
        .stdout(predicate::str::contains("add"));
}

#[test]
fn test_run_add() {
    toy_lang()
        .args([
            "run",
            "programs/add.kirin",
            "--stage",
            "source",
            "--function",
            "main",
            "3",
            "5",
        ])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .assert()
        .success()
        .stdout("8\n");
}

#[test]
fn test_run_factorial_5() {
    toy_lang()
        .args([
            "run",
            "programs/factorial.kirin",
            "--stage",
            "source",
            "--function",
            "factorial",
            "5",
        ])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .assert()
        .success()
        .stdout("120\n");
}

#[test]
fn test_run_factorial_0() {
    toy_lang()
        .args([
            "run",
            "programs/factorial.kirin",
            "--stage",
            "source",
            "--function",
            "factorial",
            "0",
        ])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .assert()
        .success()
        .stdout("1\n");
}

#[test]
fn test_run_factorial_1() {
    toy_lang()
        .args([
            "run",
            "programs/factorial.kirin",
            "--stage",
            "source",
            "--function",
            "factorial",
            "1",
        ])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .assert()
        .success()
        .stdout("1\n");
}

#[test]
fn test_run_abs_positive() {
    toy_lang()
        .args([
            "run",
            "programs/branching.kirin",
            "--stage",
            "source",
            "--function",
            "abs",
            "42",
        ])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .assert()
        .success()
        .stdout("42\n");
}

#[test]
fn test_run_abs_negative() {
    toy_lang()
        .args([
            "run",
            "programs/branching.kirin",
            "--stage",
            "source",
            "--function",
            "abs",
            "--",
            "-7",
        ])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .assert()
        .success()
        .stdout("7\n");
}

#[test]
fn test_run_abs_zero() {
    toy_lang()
        .args([
            "run",
            "programs/branching.kirin",
            "--stage",
            "source",
            "--function",
            "abs",
            "0",
        ])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .assert()
        .success()
        .stdout("0\n");
}

#[test]
fn test_run_missing_function() {
    toy_lang()
        .args([
            "run",
            "programs/add.kirin",
            "--stage",
            "source",
            "--function",
            "nonexistent",
            "1",
        ])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .assert()
        .failure();
}

#[test]
fn test_run_missing_stage() {
    toy_lang()
        .args([
            "run",
            "programs/add.kirin",
            "--stage",
            "nonexistent",
            "--function",
            "main",
            "1",
        ])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .assert()
        .failure();
}

#[test]
fn test_liveness_prints_dense_sets_without_demand() {
    // `--liveness` runs exactly one analysis: classic dense-backward
    // per-point liveness. It prints block boundary sets and must NOT run or
    // print the independent strong-demand analysis.
    toy_lang()
        .args([
            "run",
            "programs/branching.kirin",
            "--stage",
            "source",
            "--function",
            "abs",
            "--liveness",
        ])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .assert()
        .success()
        .stdout(
            predicate::str::contains("in=")
                .and(predicate::str::contains("out="))
                .and(predicate::str::contains("demanded:").not()),
        );
}

#[test]
fn constprop_respects_per_language() {
    let run = |stage: &str, function: &str| {
        let mut cmd = toy_lang();
        cmd.current_dir(env!("CARGO_MANIFEST_DIR")).args([
            "run",
            "programs/cross_stage.kirin",
            "--stage",
            stage,
            "--function",
            function,
            "--constprop",
            "6",
        ]);
        cmd
    };

    run("source", "main")
        .assert()
        .success()
        .stdout("Const(36)\n");
    run("source", "main")
        .arg("--per-language")
        .assert()
        .failure()
        .stdout("")
        .stderr(predicate::str::contains("no live specialization"));
    run("lowered", "square")
        .arg("--per-language")
        .assert()
        .success()
        .stdout("Const(36)\n");
}
