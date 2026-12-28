use rustyline::{DefaultEditor, error::ReadlineError};
use takolisp_vm::{Handle, Module, ModuleSource, Val, Vm};

pub struct Repl {
    vm: Vm,
    module_source: ModuleSource,
    module_handle: Handle<Module>,
    editor: DefaultEditor,
    color: bool,
    results_count: u32,
}

impl Repl {
    pub fn new(mut vm: Vm, module_source: ModuleSource, color: bool) -> rustyline::Result<Repl> {
        let (module_handle, _) = vm.heap_mut().modules.get_or_create(&module_source);
        Ok(Repl {
            vm,
            module_source,
            module_handle,
            editor: DefaultEditor::new()?,
            color,
            results_count: 0,
        })
    }

    pub fn run(&mut self) -> rustyline::Result<()> {
        const PROMPT: &str = "λ ";
        loop {
            self.vm.run_gc(std::iter::empty());
            match self.editor.readline(PROMPT) {
                // TODO: Handle multiline expressions.
                Ok(line) => {
                    if line.trim().is_empty() {
                        continue;
                    }
                    self.editor.add_history_entry(line.as_str())?;
                    match self.vm.eval_str_in(self.module_source.clone(), &line) {
                        Ok(Val::Undefined) => println!(),
                        Ok(val) => {
                            let heap = self.vm.heap_mut();
                            let Some(module) = heap.modules.get_mut(self.module_handle) else {
                                // UNREACHABLE: We allocate the module in `Self::new`.
                                std::hint::cold_path();
                                println!("{}", val.formatted(self.vm.heap()));
                                continue;
                            };
                            self.results_count += 1;
                            let variable_str = format!("${}", self.results_count);
                            let variable_sym = heap.symbols.intern(&variable_str);
                            module.insert(variable_sym, val);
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
