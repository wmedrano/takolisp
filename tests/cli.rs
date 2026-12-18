use std::process::Command;

#[test]
fn cli_runs_script_and_prints_only_explicit_output() {
    let pid = std::process::id();
    let path = std::env::temp_dir().join(format!("takolisp_cli_ok_{pid}.tl"));
    std::fs::write(
        &path,
        r#"(import meta) (define x (+ 1 2)) (println "sum:" x) 999"#,
    )
    .unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_takolisp"))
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
        .arg(&path)
        .output()
        .unwrap();

    assert!(!output.status.success(), "{output:?}");
    assert_eq!(String::from_utf8(output.stdout).unwrap(), "");
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("error:"), "{stderr}");
}

#[test]
fn cli_help_flag_prints_usage_and_exits_zero() {
    let output = Command::new(env!("CARGO_BIN_EXE_takolisp"))
        .arg("--help")
        .output()
        .unwrap();

    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("Usage: takolisp [SCRIPT]"), "{stdout}");
    assert_eq!(String::from_utf8(output.stderr).unwrap(), "");
}

#[test]
fn cli_extra_arguments_exit_nonzero_and_write_usage_to_stderr() {
    let output = Command::new(env!("CARGO_BIN_EXE_takolisp"))
        .args(["a.tl", "b.tl"])
        .output()
        .unwrap();

    assert!(!output.status.success(), "{output:?}");
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("Usage: takolisp [SCRIPT]"), "{stderr}");
}
