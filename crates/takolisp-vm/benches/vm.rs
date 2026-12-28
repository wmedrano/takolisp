use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use takolisp_vm::{ModuleSource, Val, Vm};

/// Stress tests heavy bytecode call/return overhead, branching (`if`), local
/// lookups, arithmetic (`+`, `-`, `<`), and frequent shallow stack churn
/// (~21.9k recursive calls) using pre-compiled naive Fibonacci.
fn bench_fib(c: &mut Criterion) {
    let mut vm = Vm::new();
    vm.eval_str(
        "
        (define (fib n)
          (if (< n 2)
            n
            (+ (fib (- n 1)) (fib (- n 2)))))
        ",
    )
    .unwrap();
    let fib = vm.get(&ModuleSource::USER, "fib").unwrap();
    assert_eq!(vm.call(fib, [Val::Int(20)]), Ok(Val::Int(6765)));

    c.bench_function("fib_20", |b| {
        b.iter(|| black_box(vm.call(fib, [Val::Int(black_box(20))]).unwrap()));
    });
}

/// Stress tests deep call stacks (~1000 nested frames), dynamic stack growth,
/// multi-argument local lookups, and frame unwinding via linear recursion.
fn bench_recursive_sum(c: &mut Criterion) {
    let mut vm = Vm::new();
    vm.eval_str(
        "
        (define (sum n acc)
          (if (<= n 0)
            acc
            (sum (- n 1) (+ acc n))))
        ",
    )
    .unwrap();
    let sum = vm.get(&ModuleSource::USER, "sum").unwrap();
    assert_eq!(
        vm.call(sum, [Val::Int(1000), Val::Int(0)]),
        Ok(Val::Int(500_500))
    );

    c.bench_function("sum_recursive_1000", |b| {
        b.iter(|| {
            black_box(
                vm.call(sum, [Val::Int(black_box(1000)), Val::Int(0)])
                    .unwrap(),
            )
        });
    });
}

/// Stress tests heap-allocated `Val::Pair` list and `Val::String` churn on the
/// VM stack, including intermediate `Pop` cleanup inside `begin` and drop behavior.
fn bench_list_churn(c: &mut Criterion) {
    let mut vm = Vm::new();
    vm.eval_str(
        r#"
        (define (churn n)
          (if (<= n 0)
            (begin)
            (begin
              (list "alpha" "beta" (list n (+ n 1) (+ n 2)))
              (churn (- n 1)))))
        "#,
    )
    .unwrap();
    let churn = vm.get(&ModuleSource::USER, "churn").unwrap();
    assert_eq!(vm.call(churn, [Val::Int(500)]), Ok(Val::Nil));

    c.bench_function("list_churn_500", |b| {
        b.iter(|| black_box(vm.call(churn, [Val::Int(black_box(500))]).unwrap()));
    });
}

/// Stress tests heap-allocated `Val::Vec` and `Val::String` churn on the VM
/// stack, including intermediate `Pop` cleanup inside `begin` and drop behavior.
fn bench_vec_churn(c: &mut Criterion) {
    let mut vm = Vm::new();
    vm.eval_str(
        r#"
        (define (churn n)
          (if (<= n 0)
            (begin)
            (begin
              (vec "alpha" "beta" (vec n (+ n 1) (+ n 2)))
              (churn (- n 1)))))
        "#,
    )
    .unwrap();
    let churn = vm.get(&ModuleSource::USER, "churn").unwrap();
    assert_eq!(vm.call(churn, [Val::Int(500)]), Ok(Val::Nil));

    c.bench_function("vec_churn_500", |b| {
        b.iter(|| black_box(vm.call(churn, [Val::Int(black_box(500))]).unwrap()));
    });
}

/// Stress tests dynamic `Val::String` allocation, slicing, splitting, trimming,
/// substring checks, length queries, and drop churn on the VM stack.
fn bench_string_churn(c: &mut Criterion) {
    let mut vm = Vm::new();
    vm.eval_str(
        r#"
        (import str)
        (define (churn n acc)
          (if (<= n 0)
            acc
            (let ((s (str.trim (str "  item-" n ",alpha,beta  "))))
              (let ((parts (str.split s ",")))
                (let ((head (str.slice (first parts) 0 4)))
                  (churn (- n 1)
                    (+ acc
                      (if (str.contains? s head) (len s) 0)
                      (len (last parts)))))))))
        "#,
    )
    .unwrap();
    let churn = vm.get(&ModuleSource::USER, "churn").unwrap();
    // For n in 1..=500: (len s) is 17 (9x), 18 (90x), 19 (401x) => 9392;
    // (len (last parts)) is 4 (500x) => 2000; total = 11392.
    assert_eq!(
        vm.call(churn, [Val::Int(500), Val::Int(0)]),
        Ok(Val::Int(11_392))
    );

    c.bench_function("string_churn_500", |b| {
        b.iter(|| {
            black_box(
                vm.call(churn, [Val::Int(black_box(500)), Val::Int(0)])
                    .unwrap(),
            )
        });
    });
}

/// Stress tests `and`/`or` short-circuit jumps (`JumpIfFalseOrPop` /
/// `JumpIfTrueOrPop`), boolean negation (`not`), and numeric comparisons.
fn bench_short_circuit(c: &mut Criterion) {
    let mut vm = Vm::new();
    vm.eval_str(
        "
        (define (logic n acc)
          (if (<= n 0)
            acc
            (logic (- n 1)
              (if (or (= n 0) (and (> n 0) (not (= n 42))))
                (+ acc 1)
                acc))))
        ",
    )
    .unwrap();
    let logic = vm.get(&ModuleSource::USER, "logic").unwrap();
    assert_eq!(
        vm.call(logic, [Val::Int(500), Val::Int(0)]),
        Ok(Val::Int(499))
    );

    c.bench_function("short_circuit_500", |b| {
        b.iter(|| {
            black_box(
                vm.call(logic, [Val::Int(black_box(500)), Val::Int(0)])
                    .unwrap(),
            )
        });
    });
}

/// Stress tests closure creation (`MakeClosure`), open-upvalue deduplication
/// and lookups, upvalue closing on frame return, multi-level capture chaining,
/// and repeated closed-closure calls (`LookupUpvalue`).
fn bench_closure_churn(c: &mut Criterion) {
    let mut vm = Vm::new();
    vm.eval_str(
        "
        (define (make-stepper a b)
          (let ((c ((lambda () (+ a b)))))
            (lambda (x)
              (lambda (y)
                (+ a b c x y)))))
        (define (run n acc)
          (if (<= n 0)
            acc
            (let ((step ((make-stepper n 1) 2)))
              (run (- n 1) (+ acc (step 1) (step 2) (step 3))))))
        ",
    )
    .unwrap();
    let run = vm.get(&ModuleSource::USER, "run").unwrap();
    // Each iteration adds (2n + 5) + (2n + 6) + (2n + 7) = 6n + 18;
    // sum_{n=1}^{500} (6n + 18) = 3 * 500 * 501 + 9000 = 760_500.
    assert_eq!(
        vm.call(run, [Val::Int(500), Val::Int(0)]),
        Ok(Val::Int(760_500))
    );

    c.bench_function("closure_churn_500", |b| {
        b.iter(|| {
            black_box(
                vm.call(run, [Val::Int(black_box(500)), Val::Int(0)])
                    .unwrap(),
            )
        });
    });
}

/// Stress tests the full end-to-end pipeline on a fresh `Vm`: initialization,
/// tokenizing, AST parsing, bytecode compilation, and evaluation.
fn bench_parse_compile_eval(c: &mut Criterion) {
    let source = "
        (define (fib n)
          (if (< n 2)
            n
            (+ (fib (- n 1)) (fib (- n 2)))))
        (fib 10)
    ";
    assert_eq!(Vm::new().eval_str(source), Ok(Val::Int(55)));

    c.bench_function("parse_compile_eval_fib_10", |b| {
        b.iter(|| black_box(Vm::new().eval_str(black_box(source)).unwrap()));
    });
}

criterion_group!(
    benches,
    bench_fib,
    bench_recursive_sum,
    bench_list_churn,
    bench_vec_churn,
    bench_string_churn,
    bench_short_circuit,
    bench_closure_churn,
    bench_parse_compile_eval
);
criterion_main!(benches);
