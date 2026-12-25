# AGENTS.md

Guidelines for AI agents working in the `takolisp` repository.

## Unit Tests

- Run the full test suite:
  ```bash
  cargo test
  ```
- Run a specific test or module by name:
  ```bash
  cargo test <test_name_or_module>
  ```
- Verify benchmark targets still compile:
  ```bash
  cargo bench --no-run
  ```

Ensure `cargo test` passes before finishing. Temporary tests written while debugging or verifying a change are welcome, but prune them before finishing unless they add lasting regression value.

### Test Design & Naming

- Test behaviors, not methods; each test should verify a single behavior.
- Prefer testing at the highest practical level (e.g., VM/public API). Don't duplicate coverage with lower-level unit tests unless isolating a subtle invariant or edge case that's hard to trigger from above.
- Only keep tests that guard against realistic, non-obvious regressions. Skip trivial getters/constructors, thin wrappers, static `Display` strings, and re-testing shared validation (like arity checks) on every caller.
- Use the `<scenario>_<expectation>` naming scheme.
- One-off testing is ok: Use the test framework for research, but clean up once verified.

## Formatting & Linting

CI enforces formatting and strict Clippy lints:

```bash
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
```

## Public API & Visibility

- Keep crate modules private in `lib.rs` and re-export all public types via `pub use` at the crate root (e.g., `crates/takolisp-vm/src/lib.rs`).
- Use the minimum visibility required for building and testing on all internal modules, types, fields, methods, functions, and statics (private, `pub(super)`, or `pub(crate)`). Gate test-only modules/items with `#[cfg(test)]`.
- When changing visibility or adding internal items, check for stray `pub` items:
  ```bash
  RUSTFLAGS="-W unreachable-pub -D warnings" cargo check -p takolisp-vm --all-targets
  ```
