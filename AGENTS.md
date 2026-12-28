## Rules

**Do:**

- No code duplication (check stdlib, library, user components, and user own function)
- [!IMPORTANT] Run `cargo fmt`, `cargo clippy --all-targets -- -D warnings` and `cargo check` after every implementation.
- [ALWAYS!] Clasify the task and read relevant guidelines
- [ALWAYS!] Always use relevant skills
- [ALWAYS!] Always use code-humanizer skills (Guard mode while implementing; scan or fix existing code only when asked)
- [ALWAYS!] Always ask user if prompts does not clear
- Prefer follow clippy best practice

**Don't:**

- [NEVER!] Write comments, except the code block not self described. `// SAFETY:` above `unsafe` is mandatory
- [NEVER!] Use `unsafe` outside the limits in [rust.md](.ai/guidelines/rust.md#g-unsafe), or without reporting it to the user
- Depend on Zed's `gpui` (or `gpui-component`, `gpui-fast`) directly; use `gpui-kit`
- Add crates or change features in `Cargo.toml` without permission
- Create other feature even it's related, it must be user asked
- Run the app `cargo run`
- Use `unwrap()` / `expect()` outside tests and `main`

## Skill precedence

When sources disagree, the higher one wins:

1. These guidelines
2. `gpui-kit` (coding) and `gpui-kit-design-guides` (UI): they cover different things, use both
3. `rust-skills`: Rust rule lookup

`code-humanizer` governs cleanup and the diff audit. `improve-codebase-architecture` runs only when the user invokes it.

Known conflicts, already decided here:

| A skill says                                         | Follow instead                                  |
| ---------------------------------------------------- | ----------------------------------------------- |
| Use `mod.rs` for larger modules                      | `foo.rs` + `foo/` ([general.md](.ai/guidelines/general.md)) |
| Document every public item / `missing_docs`          | The no-comments rule above                      |
| `expect()` is fine for documented invariants         | Not outside tests and `main`                    |
| `anyhow` for application errors                      | `thiserror` in modules, `anyhow` in `main.rs`   |
| Spacing with `.p_2()` / `.gap_3()` helpers           | `rems` tokens ([tokens.md](.ai/guidelines/frontend/tokens.md)) |

## Guidelines

| Topic                                                                  | File                                                    |
| ---------------------------------------------------------------------- | ------------------------------------------------------- |
| Module paths, naming, imports, app copy                                | [general.md](.ai/guidelines/general.md)                 |
| Tech stack & folder structure                                          | [stack.md](.ai/guidelines/stack.md)                     |
| Rust (ownership, errors, async, state, logic outside the UI)           | [rust.md](.ai/guidelines/rust.md)                       |
| Frontend (pages, components, views, styling, routing, forms)           | [frontend.md](.ai/guidelines/frontend.md)               |
| Design tokens — single source of truth (Tailwind `@theme` equivalent)  | [frontend/tokens.md](.ai/guidelines/frontend/tokens.md) |
| Page & routing examples                                                | [frontend/page.md](.ai/guidelines/frontend/page.md)     |
| Forms & validation                                                     | [frontend/form.md](.ai/guidelines/frontend/form.md)     |

