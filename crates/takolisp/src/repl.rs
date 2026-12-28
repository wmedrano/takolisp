use rustyline::{DefaultEditor, error::ReadlineError};
use takolisp_vm::{ModuleSource, Val, Vm};

const PROMPT: &str = "λ ";
const ERROR_PREFIX_COLOR: &str = "\x1b[1;31merror:\x1b[0m";

pub struct Repl {
    vm: Vm,
    module_source: ModuleSource,
    color: bool,
    editor: DefaultEditor,
}

impl Repl {
    pub fn new(vm: Vm, module_source: ModuleSource, color: bool) -> rustyline::Result<Repl> {
        Ok(Repl {
            vm,
            module_source,
            color,
            editor: DefaultEditor::new()?,
        })
    }

    pub fn run(&mut self) -> rustyline::Result<()> {
        loop {
            match self.editor.readline(PROMPT) {
                // TODO: Handle multiline expressions.
                Ok(line) => {
                    if line.trim().is_empty() {
                        continue;
                    }
                    self.editor.add_history_entry(line.as_str())?;
                    match self.vm.eval_str_in(self.module_source.clone(), &line) {
                        Ok(Val::Undefined) => println!(),
                        Ok(val) => println!("{}", val.formatted(self.vm.heap())),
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
            self.vm.run_gc(std::iter::empty());
        }
        Ok(())
    }
}

pub fn error_prefix(color: bool) -> &'static str {
    if color { ERROR_PREFIX_COLOR } else { "error:" }
}
