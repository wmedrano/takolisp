use std::io::Write;

use crate::{
    Heap,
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
    heap: &Heap,
    args: &[Val],
    trailing_newline: bool,
) -> std::io::Result<()> {
    let mut formatted = String::new();
    for (i, arg) in args.iter().enumerate() {
        if i > 0 {
            formatted.push(' ');
        }
        write_val_unquoted(&mut formatted, heap, arg);
    }
    if trailing_newline {
        formatted.push('\n');
    }
    writer.write_all(formatted.as_bytes())?;
    writer.flush()
}

fn print_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let mut stdout = std::io::stdout().lock();
    write_vals(&mut stdout, heap, args, false)
        .map_err(|err| VmErrorKind::IoError(IoError::WriteStdout(err.kind())))?;
    Ok(Val::Nil)
}

fn println_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let mut stdout = std::io::stdout().lock();
    write_vals(&mut stdout, heap, args, true)
        .map_err(|err| VmErrorKind::IoError(IoError::WriteStdout(err.kind())))?;
    Ok(Val::Nil)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Vm;
    use smol_str::SmolStr;

    #[test]
    fn write_vals_formats_space_separated_unquoted_strings() {
        let mut heap = Heap::default();
        let count = Val::String(heap.strings.insert(SmolStr::new("count:")).unwrap());
        let hello = Val::String(heap.strings.insert(SmolStr::new("hello")).unwrap());
        let mut buf = Vec::new();
        write_vals(
            &mut buf,
            &heap,
            &[
                count,
                Val::Int(3),
                Val::Vec(vec![Val::Int(1), Val::Int(2)].into()),
            ],
            false,
        )
        .unwrap();
        assert_eq!(String::from_utf8(buf).unwrap(), "count: 3 (vec 1 2)");

        let mut buf = Vec::new();
        write_vals(&mut buf, &heap, &[hello], true).unwrap();
        assert_eq!(String::from_utf8(buf).unwrap(), "hello\n");

        let mut buf = Vec::new();
        write_vals(&mut buf, &heap, &[], true).unwrap();
        assert_eq!(String::from_utf8(buf).unwrap(), "\n");
    }

    #[test]
    fn print_and_println_return_nil() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(print)"), Ok(Val::Nil));
        assert_eq!(vm.eval_str("(println)"), Ok(Val::Nil));
    }
}
