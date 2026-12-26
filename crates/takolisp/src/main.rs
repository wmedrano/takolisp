use std::{
    ffi::OsStr,
    io::{IsTerminal, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};

use clap::Parser;
use takolisp_vm::{ModuleSource, Vm};

mod repl;

#[derive(Debug, PartialEq, Eq, Parser)]
#[command(
    name = "takolisp",
    version,
    about = "Open the Takolisp text editor, run a script, or start an interactive REPL"
)]
struct Cli {
    /// Path to a Takolisp script to execute.
    #[arg(long)]
    script: Option<PathBuf>,

    /// Start an interactive REPL (if combined with --script, opens after running the script).
    #[arg(long)]
    repl: bool,

    /// Files to open in the text editor.
    #[arg(conflicts_with_all = ["script", "repl"])]
    files: Vec<PathBuf>,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let color = should_colorize(
        std::io::stderr().is_terminal(),
        std::env::var_os("NO_COLOR").as_deref(),
    );
    if cli.script.is_none() && !cli.repl {
        return run_editor(&cli.files);
    }

    let mut vm = Vm::new();
    let repl_module = if let Some(path) = &cli.script {
        let status = run_file(&mut vm, path, &mut std::io::stderr(), color);
        if status != ExitCode::SUCCESS || !cli.repl {
            return status;
        }
        ModuleSource::file(path)
    } else {
        ModuleSource::USER
    };

    let repl_result = repl::Repl::new(vm, repl_module, color).and_then(|mut repl| repl.run());
    match repl_result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{} {err}", repl::error_prefix(color));
            ExitCode::FAILURE
        }
    }
}

fn run_editor(_files: &[PathBuf]) -> ExitCode {
    todo!()
}

fn run_file(vm: &mut Vm, path: &Path, err_out: &mut impl Write, color: bool) -> ExitCode {
    match vm.load_file(path) {
        Ok(_) => ExitCode::SUCCESS,
        Err(err) => {
            let _ = writeln!(
                err_out,
                "{} {}",
                repl::error_prefix(color),
                err.formatted(vm).with_color(color)
            );
            ExitCode::FAILURE
        }
    }
}

fn should_colorize(is_tty: bool, no_color: Option<&OsStr>) -> bool {
    is_tty && no_color.is_none_or(OsStr::is_empty)
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::*;

    #[test]
    fn cli_definition_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn cli_parses_positional_files_for_editor_mode() {
        let cli = Cli::try_parse_from(["takolisp", "file1.txt", "file2.txt"]).unwrap();
        assert_eq!(
            cli,
            Cli {
                script: None,
                repl: false,
                files: vec![PathBuf::from("file1.txt"), PathBuf::from("file2.txt")],
            }
        );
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

        let mut vm = Vm::new();
        let mut err_buf = Vec::new();
        let status = run_file(&mut vm, &main_path, &mut err_buf, false);

        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(status, ExitCode::SUCCESS);
        assert!(err_buf.is_empty());
    }

    #[test]
    fn should_colorize_respects_tty_and_no_color() {
        assert!(should_colorize(true, None));
        assert!(should_colorize(true, Some(OsStr::new(""))));
        assert!(!should_colorize(false, None));
        assert!(!should_colorize(true, Some(OsStr::new("1"))));
    }

    #[test]
    fn run_file_colorizes_error_output_only_when_enabled() {
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("takolisp_main_color_{pid}.tl"));
        std::fs::write(&path, "(define m.x 1)").unwrap();

        let mut plain_vm = Vm::new();
        let mut plain_buf = Vec::new();
        let plain_status = run_file(&mut plain_vm, &path, &mut plain_buf, false);
        let mut color_vm = Vm::new();
        let mut color_buf = Vec::new();
        let color_status = run_file(&mut color_vm, &path, &mut color_buf, true);

        let _ = std::fs::remove_file(&path);

        assert_eq!(plain_status, ExitCode::FAILURE);
        assert_eq!(color_status, ExitCode::FAILURE);

        let plain = String::from_utf8(plain_buf).unwrap();
        let colored = String::from_utf8(color_buf).unwrap();
        assert!(plain.starts_with("error: parse error:"));
        assert!(!plain.contains('\x1b'));
        assert!(colored.starts_with("\x1b[1;31merror:\x1b[0m "));
        assert!(colored.contains("parse error: invalid define target"));
        assert!(!colored.contains("error: error:"));
    }
}
