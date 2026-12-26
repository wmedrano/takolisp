<p align="center">
  <img src="assets/logo.svg" alt="Takolisp logo" width="140">
</p>

<h1 align="center">Takolisp</h1>

<p align="center">
  A bytecode-compiled Lisp with a garbage-collected VM written in Rust.
</p>

<p align="center">
  <a href="https://wmedrano.github.io/takolisp/"><strong>Standard Library Documentation »</strong></a>
</p>

## Usage

Start the interactive REPL:

```bash
cargo run -- --repl
```

```lisp
λ (define (make-adder x) (lambda (y) (+ x y)))
λ (define add10 (make-adder 10))
λ (add10 5)
15
```

Run a script file:

```bash
cargo run -- --script path/to/script.tl
```

## Documentation

Browse the full [Standard Library Reference](https://wmedrano.github.io/takolisp/) on GitHub Pages, or generate it locally to `docs/index.html` using Takolisp itself:

```bash
cargo run -- --script tools/generate-docs.tl
```

## Development

```bash
cargo test
```
