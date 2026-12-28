use rustyline::{DefaultEditor, error::ReadlineError};
use takolisp_vm::{ModuleSource, Vm};

pub struct Repl {
    vm: Vm,
    module_source: ModuleSource,
    editor: DefaultEditor,
    color: bool,
    results_count: u32,
}

impl Repl {
    pub fn new(vm: Vm, module_source: ModuleSource, color: bool) -> rustyline::Result<Repl> {
        Ok(Repl {
            vm,
            module_source,
            editor: DefaultEditor::new()?,
            color,
            results_count: 0,
        })
    }

    pub fn run(&mut self) -> rustyline::Result<()> {
        const PROMPT: &str = "λ ";
        loop {
            self.vm.gc();
            match self.editor.readline(PROMPT) {
                // TODO: Handle multiline expressions.
                Ok(line) => {
                    if line.trim().is_empty() {
                        continue;
                    }
                    self.editor.add_history_entry(line.as_str())?;
                    match self.vm.eval_str_in(&self.module_source, &line) {
                        Ok(val) if val.is_undefined() => println!(),
                        Ok(val) => {
                            self.results_count += 1;
                            let variable_str = format!("${}", self.results_count);
                            self.vm.define(&self.module_source, &variable_str, val);
                            println!("{variable_str} => {}", val.formatted(self.vm.heap()));
                        }
                        Err(err) => {
                            eprintln!(
                                "{} {}",
                                error_prefix(self.color),
                                err.formatted(&self.vm).with_color(self.color)
                            );
                        }
                    }
                }
                Err(ReadlineError::Interrupted) => continue,
                Err(ReadlineError::Eof) => break,
                Err(err) => return Err(err),
            }
        }
        Ok(())
    }
}

pub fn error_prefix(color: bool) -> &'static str {
    const ERROR_PREFIX_COLOR: &str = "\x1b[1;31merror:\x1b[0m";
    if color { ERROR_PREFIX_COLOR } else { "error:" }
}
