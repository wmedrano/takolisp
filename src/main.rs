use std::{
    io::Write,
    path::{Path, PathBuf},
    process::ExitCode,
};

use clap::Parser;
use rustyline::{DefaultEditor, error::ReadlineError};
use takolisp::Vm;

const PROMPT: &str = "λ ";

#[derive(Debug, PartialEq, Eq, Parser)]
#[command(
    name = "takolisp",
    version,
    about = "Run a Takolisp script or start an interactive REPL"
)]
struct Cli {
    /// Path to a Takolisp script to execute (starts the REPL if omitted).
    script: Option<PathBuf>,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.script {
        Some(path) => run_file(&path, &mut std::io::stderr()),
        None => {
            if let Err(err) = run_repl() {
                eprintln!("error: {err}");
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            }
        }
    }
}

fn run_file(path: &Path, err_out: &mut impl Write) -> ExitCode {
    let mut vm = Vm::new();
    match vm.load_file(path) {
        Ok(_) => ExitCode::SUCCESS,
        Err(err) => {
            let _ = writeln!(err_out, "error: {}", err.formatted(&vm));
            ExitCode::FAILURE
        }
    }
}

fn run_repl() -> rustyline::Result<()> {
    let mut rl = DefaultEditor::new()?;
    let mut vm = Vm::new();
    loop {
        match rl.readline(PROMPT) {
            Ok(line) => {
                if line.trim().is_empty() {
                    continue;
                }
                rl.add_history_entry(line.as_str())?;
                match vm.eval_str(&line) {
                    Ok(val) => println!("{}", val.formatted(vm.heap())),
                    Err(err) => eprintln!("error: {}", err.formatted(&vm)),
                }
            }
            Err(ReadlineError::Interrupted) => continue,
            Err(ReadlineError::Eof) => break,
            Err(err) => return Err(err),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use clap::{CommandFactory, error::ErrorKind};

    use super::*;

    #[test]
    fn cli_definition_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn no_args_selects_repl() {
        assert_eq!(
            Cli::try_parse_from(["takolisp"]).unwrap(),
            Cli { script: None }
        );
    }

    #[test]
    fn help_flag_requests_display_help() {
        for flag in ["-h", "--help"] {
            let err = Cli::try_parse_from(["takolisp", flag]).unwrap_err();
            assert_eq!(err.kind(), ErrorKind::DisplayHelp);
        }
    }

    #[test]
    fn script_path_selects_run_file() {
        assert_eq!(
            Cli::try_parse_from(["takolisp", "script.tl"]).unwrap(),
            Cli {
                script: Some(PathBuf::from("script.tl")),
            }
        );
    }

    #[test]
    fn double_dash_allows_leading_dash_script_path() {
        assert_eq!(
            Cli::try_parse_from(["takolisp", "--", "-weird.tl"]).unwrap(),
            Cli {
                script: Some(PathBuf::from("-weird.tl")),
            }
        );
    }

    #[test]
    fn unknown_option_returns_error() {
        let err = Cli::try_parse_from(["takolisp", "--wat"]).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::UnknownArgument);
    }

    #[test]
    fn extra_arguments_returns_error() {
        let err = Cli::try_parse_from(["takolisp", "a.tl", "b.tl"]).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::UnknownArgument);
    }

    #[test]
    fn run_file_executes_script_and_returns_success() {
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("takolisp_main_run_{pid}.tl"));
        std::fs::write(&path, "(define x (+ 1 2)) x").unwrap();

        let mut err_buf = Vec::new();
        let status = run_file(&path, &mut err_buf);

        let _ = std::fs::remove_file(&path);

        assert_eq!(status, ExitCode::SUCCESS);
        assert!(err_buf.is_empty());
    }

    #[test]
    fn run_file_resolves_relative_imports_from_script_directory() {
        let pid = std::process::id();
        let dir = std::env::temp_dir().join(format!("takolisp_main_rel_{pid}"));
        std::fs::create_dir_all(&dir).unwrap();
        let helper_path = dir.join("helper.tl");
        let main_path = dir.join("main.tl");
        std::fs::write(&helper_path, "(define answer 42)").unwrap();
        std::fs::write(
            &main_path,
            r#"(import "helper.tl" as h) (if (= h.answer 42) 0 missing)"#,
        )
        .unwrap();

        let mut err_buf = Vec::new();
        let status = run_file(&main_path, &mut err_buf);

        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(status, ExitCode::SUCCESS);
        assert!(err_buf.is_empty());
    }

    #[test]
    fn run_file_missing_path_writes_error_and_returns_failure() {
        let pid = std::process::id();
        let missing = std::env::temp_dir().join(format!("takolisp_main_missing_{pid}.tl"));
        let mut err_buf = Vec::new();

        let status = run_file(&missing, &mut err_buf);
        let err_text = String::from_utf8(err_buf).unwrap();

        assert_eq!(status, ExitCode::FAILURE);
        assert!(err_text.starts_with("error: "), "{err_text}");
    }

    #[test]
    fn run_file_runtime_error_writes_formatted_error_and_returns_failure() {
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("takolisp_main_err_{pid}.tl"));
        std::fs::write(&path, "missing-symbol").unwrap();
        let mut err_buf = Vec::new();

        let status = run_file(&path, &mut err_buf);

        let _ = std::fs::remove_file(&path);

        let err_text = String::from_utf8(err_buf).unwrap();
        assert_eq!(status, ExitCode::FAILURE);
        assert!(err_text.starts_with("error: "), "{err_text}");
        assert!(err_text.contains("missing-symbol"), "{err_text}");
    }
}
