# Rust Guidelines

Rules:

- Use `leonardomso/rust-skills` for rule lookup. This file only contains project-specific decisions.

## A. Ownership & State

- Borrow in function parameters (`&str`, `&[T]`, `&Path`); own in struct fields.
- UI state lives in gpui entities (`Entity<T>`), not in `Rc<RefCell<_>>` / `Arc<Mutex<_>>`.
- Back-references from child to parent: `WeakEntity<T>`. Never a strong cycle.
- Use `SharedString` for any text rendered in the UI that's cloned per frame.
- Call `cx.notify()` after every state mutation that affects rendering.
- `Clone` on a hot path (render) needs a reason; prefer borrowing or `Arc`.

## B. Errors

- Library-style modules (`lib/`, `providers/`): `thiserror` enum per module, `Result<T, ModuleError>`.
- `main.rs` only: `anyhow::Result`.
- Never `unwrap()`/`expect()` outside tests and `main`. Use `?`, or `let Some(x) = … else { return }` in event handlers.
- Errors surfaced to users are mapped in the view into a notification — never `Display` of internals.
- Expected failure → `Result`. Bug → `panic!`/`debug_assert!`.

## C. Types

- Newtype for IDs and units (`UserId(Uuid)`), not bare primitives.
- Enums over `bool` pairs and stringly-typed state.
- Make invalid states unrepresentable.
- Derive order: `Debug, Clone, PartialEq, Eq, Hash, Default, Serialize, Deserialize`.

## D. Async

- UI-thread work: `cx.spawn` / `cx.spawn_in`. CPU or blocking IO: `cx.background_spawn`.
- Always store the returned `Task` in a field, or `.detach()` deliberately. A dropped `Task` cancels the work.
- Never block inside `render`. Never hold an entity borrow across an `.await`.
- Don't mix in `tokio` unless a crate needs it and it was approved. Follow `gpui-kit` → `references/gpui/async.md`.

## E. Lints

`Cargo.toml`:

```toml
[lints.rust]
unsafe_code = "deny"
unsafe_op_in_unsafe_fn = "deny"

[lints.clippy]
all = { level = "warn", priority = -1 }
pedantic = { level = "warn", priority = -1 }
unwrap_used = "deny"
expect_used = "deny"
dbg_macro = "deny"
todo = "deny"
undocumented_unsafe_blocks = "deny"
multiple_unsafe_ops_per_block = "deny"
module_name_repetitions = "allow"
missing_errors_doc = "allow"
missing_panics_doc = "allow"
must_use_candidate = "allow"
```

- `#[allow(...)]` needs approval, and must be as narrow as possible. The one exception is `#[expect(unsafe_code, reason = "…")]` under the rules in [G. Unsafe](#g-unsafe): no approval, but it must be reported.

## F. Testing

- Unit tests: `#[cfg(test)] mod tests` at the bottom of the file, logic only (validators, formatting, state transitions).
- gpui view/entity tests: `#[gpui_kit::test]` with `TestAppContext`. Import Kit types by name in test modules (a `gpui_kit::*` glob can shadow `#[test]`). Follow `gpui-kit` → `references/gpui/test.md`.
- Test names describe behavior: `rejects_short_password`, not `test1`.
- Don't test rendering output pixels.

## G. Unsafe

`unsafe` is allowed without asking first, as long as it stays limited **and** is reported.

Use it only when neither `std`, `gpui-kit` nor an existing dependency offers a safe way (FFI, native platform APIs). Never to satisfy the borrow checker or for unmeasured speed.

Limits:

- Lives in `src/lib/ffi/{name}.rs`, behind a safe function. Pages, components and providers never contain `unsafe`
- `#[expect(unsafe_code, reason = "…")]` goes on the single function, never on a module, `impl` or crate
- One unsafe operation per block; the block holds nothing else
- `// SAFETY:` above each block states why the invariants hold here
- The safe wrapper must be sound for every input

Ask the user **before** writing any of these: `unsafe impl Send`/`Sync`, `transmute`, `static mut`, a `pub unsafe fn`, or anything that needs a new crate.

Report at the end of every task that adds or changes `unsafe`:

```text
Unsafe report
- Where: file:line, function
- What: the unsafe operation
- Why: the safe options checked and why they don't work
- Invariants: what must stay true, and who guarantees it
- Verified: what was tested (Miri if it can run this code), and what was not
```
