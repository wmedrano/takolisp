use std::io::Write;

use crate::{
    Vm,
    builtins::write_val_unquoted,
    error::{IoError, VmErrorKind},
    val::{Val, function::NativeFunction},
};

pub static PRINT_FN: NativeFunction = NativeFunction::new(
    "print",
    print_fn,
    "(print val ...)\nPrint arguments to stdout separated by spaces (without quotes on strings) and return nil.",
);
pub static PRINTLN_FN: NativeFunction = NativeFunction::new(
    "println",
    println_fn,
    "(println val ...)\nPrint arguments to stdout separated by spaces followed by a newline and return nil.",
);

pub(crate) fn write_vals(
    writer: &mut impl Write,
    vm: &Vm,
    args: &[Val],
    trailing_newline: bool,
) -> std::io::Result<()> {
    let mut formatted = String::new();
    for (i, arg) in args.iter().enumerate() {
        if i > 0 {
            formatted.push(' ');
        }
        write_val_unquoted(&mut formatted, vm, arg);
    }
    if trailing_newline {
        formatted.push('\n');
    }
    writer.write_all(formatted.as_bytes())?;
    writer.flush()
}

fn print_fn(vm: &Vm, args: &[Val]) -> Result<Val, VmErrorKind> {
    let mut stdout = std::io::stdout().lock();
    write_vals(&mut stdout, vm, args, false)
        .map_err(|err| VmErrorKind::IoError(IoError::WriteStdout(err.kind())))?;
    Ok(Val::Nil)
}

fn println_fn(vm: &Vm, args: &[Val]) -> Result<Val, VmErrorKind> {
    let mut stdout = std::io::stdout().lock();
    write_vals(&mut stdout, vm, args, true)
        .map_err(|err| VmErrorKind::IoError(IoError::WriteStdout(err.kind())))?;
    Ok(Val::Nil)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_vals_formats_space_separated_unquoted_strings() {
        let vm = Vm::new();
        let mut buf = Vec::new();
        write_vals(
            &mut buf,
            &vm,
            &[
                Val::String("count:".into()),
                Val::Int(3),
                Val::Vec(vec![Val::Int(1), Val::Int(2)].into()),
            ],
            false,
        )
        .unwrap();
        assert_eq!(String::from_utf8(buf).unwrap(), "count: 3 (vec 1 2)");

        let mut buf = Vec::new();
        write_vals(&mut buf, &vm, &[Val::String("hello".into())], true).unwrap();
        assert_eq!(String::from_utf8(buf).unwrap(), "hello\n");

        let mut buf = Vec::new();
        write_vals(&mut buf, &vm, &[], true).unwrap();
        assert_eq!(String::from_utf8(buf).unwrap(), "\n");
    }

    #[test]
    fn print_and_println_return_nil() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(print)"), Ok(Val::Nil));
        assert_eq!(vm.eval_str("(println)"), Ok(Val::Nil));
    }
}
