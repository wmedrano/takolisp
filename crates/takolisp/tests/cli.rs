use std::{
    io::{ErrorKind, Write},
    process::{Command, Stdio},
};

fn run_with_stdin(args: &[&str], input: &str) -> std::process::Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_takolisp"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    if let Err(err) = stdin.write_all(input.as_bytes())
        && err.kind() != ErrorKind::BrokenPipe
    {
        panic!("failed to write child stdin: {err}");
    }
    drop(stdin);
    child.wait_with_output().unwrap()
}

#[test]
fn cli_script_runs_and_prints_only_explicit_output() {
    let pid = std::process::id();
    let path = std::env::temp_dir().join(format!("takolisp_cli_ok_{pid}.tl"));
    std::fs::write(
        &path,
        r#"(import meta) (define x (+ 1 2)) (println "sum:" x) 999"#,
    )
    .unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_takolisp"))
        .arg("--script")
        .arg(&path)
        .output()
        .unwrap();

    let _ = std::fs::remove_file(&path);

    assert!(output.status.success(), "{output:?}");
    assert_eq!(String::from_utf8(output.stdout).unwrap(), "sum: 3\n");
    assert_eq!(String::from_utf8(output.stderr).unwrap(), "");
}

#[test]
fn cli_script_runtime_error_exits_nonzero_and_writes_stderr() {
    let pid = std::process::id();
    let path = std::env::temp_dir().join(format!("takolisp_cli_err_{pid}.tl"));
    std::fs::write(&path, "missing-symbol").unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_takolisp"))
        .arg("--script")
        .arg(&path)
        .output()
        .unwrap();

    let _ = std::fs::remove_file(&path);

    assert!(!output.status.success(), "{output:?}");
    assert_eq!(String::from_utf8(output.stdout).unwrap(), "");
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("error:"), "{stderr}");
    assert!(stderr.contains("missing-symbol"), "{stderr}");
}

#[test]
fn cli_missing_script_exits_nonzero_and_writes_stderr() {
    let pid = std::process::id();
    let path = std::env::temp_dir().join(format!("takolisp_cli_missing_{pid}.tl"));

    let output = Command::new(env!("CARGO_BIN_EXE_takolisp"))
        .arg("--script")
        .arg(&path)
        .output()
        .unwrap();

    assert!(!output.status.success(), "{output:?}");
    assert_eq!(String::from_utf8(output.stdout).unwrap(), "");
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("error:"), "{stderr}");
}

#[test]
fn cli_repl_evaluates_expressions_and_exits_on_eof() {
    let output = run_with_stdin(&["--repl"], "(define x 40)\n(+ x 2)\n");

    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("42\n"), "{stdout}");
    assert_eq!(String::from_utf8(output.stderr).unwrap(), "");
}

#[test]
fn cli_script_and_repl_runs_script_then_opens_repl_with_script_bindings() {
    let pid = std::process::id();
    let dir = std::env::temp_dir().join(format!("takolisp_cli_script_repl_{pid}"));
    std::fs::create_dir_all(&dir).unwrap();
    let helper_path = dir.join("helper.tl");
    let script_path = dir.join("script.tl");
    std::fs::write(&helper_path, "(define bonus 2)").unwrap();
    std::fs::write(
        &script_path,
        r#"(import "helper.tl" as h) (define base 40) (println "loaded")"#,
    )
    .unwrap();

    let script_str = script_path.to_str().unwrap();
    let output = run_with_stdin(&["--script", script_str, "--repl"], "(+ base h.bonus)\n");

    let _ = std::fs::remove_dir_all(&dir);

    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.starts_with("loaded\n"), "{stdout}");
    assert!(stdout.contains("42\n"), "{stdout}");
    assert_eq!(String::from_utf8(output.stderr).unwrap(), "");
}

#[test]
fn cli_script_and_repl_exits_nonzero_without_starting_repl_when_script_fails() {
    let pid = std::process::id();
    let path = std::env::temp_dir().join(format!("takolisp_cli_script_repl_err_{pid}.tl"));
    std::fs::write(&path, "missing-symbol").unwrap();

    let path_str = path.to_str().unwrap();
    let output = run_with_stdin(
        &["--script", path_str, "--repl"],
        "(println \"should-not-run\")\n",
    );

    let _ = std::fs::remove_file(&path);

    assert!(!output.status.success(), "{output:?}");
    assert_eq!(String::from_utf8(output.stdout).unwrap(), "");
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("error:"), "{stderr}");
    assert!(stderr.contains("missing-symbol"), "{stderr}");
}

#[test]
fn cli_default_enters_editor_mode() {
    let output = Command::new(env!("CARGO_BIN_EXE_takolisp"))
        .output()
        .unwrap();

    assert!(!output.status.success(), "{output:?}");
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("not yet implemented"), "{stderr}");
}

#[test]
fn cli_positional_files_enter_editor_mode() {
    let output = Command::new(env!("CARGO_BIN_EXE_takolisp"))
        .args(["file1.txt", "file2.txt"])
        .output()
        .unwrap();

    assert!(!output.status.success(), "{output:?}");
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("not yet implemented"), "{stderr}");
}

#[test]
fn cli_files_conflict_with_script_and_repl_flags() {
    for args in [
        &["--script", "a.tl", "b.txt"][..],
        &["--repl", "b.txt"][..],
        &["--script", "a.tl", "--repl", "b.txt"][..],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_takolisp"))
            .args(args)
            .output()
            .unwrap();

        assert!(!output.status.success(), "{args:?}: {output:?}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.contains("cannot be used with"), "{args:?}: {stderr}");
    }
}

#[test]
fn cli_help_flag_prints_usage_and_exits_zero() {
    let output = Command::new(env!("CARGO_BIN_EXE_takolisp"))
        .arg("--help")
        .output()
        .unwrap();

    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(
        stdout.contains("Usage: takolisp [OPTIONS] [FILES]..."),
        "{stdout}"
    );
    assert!(stdout.contains("--script"), "{stdout}");
    assert!(stdout.contains("--repl"), "{stdout}");
    assert_eq!(String::from_utf8(output.stderr).unwrap(), "");
}
