# Tech Stack

- **Language**: Rust 
- **UI**: `gpui-kit` (re-exports GPUI, platform, `gpui-base`, `gpui-component`, assets), the only UI dependency. Never depend on Zed's `gpui` or on `gpui-component` directly
- **Imports**: `gpui_kit::…` for GPUI, `gpui_kit::component::…` for components. Never `use gpui::…`
- **Backend**: GPUI Fast ([longbridge/gpui-fast](https://github.com/longbridge/gpui-fast)), the project default. See below
- **Styling**: gpui's Tailwind-like style methods + design tokens from `src/theme/`
- **Errors**: `thiserror` for typed errors in `lib/`, `anyhow` only in `main.rs`
- **Logging**: `tracing`
- **Package Manager**: cargo

## GPUI Fast

The project default. It is a performance fork of GPUI and still experimental. Requires `gpui-kit` 1.x:

```toml
[dependencies]
gpui-kit = { version = "1", default-features = false, features = ["gpui-fast", "component", "assets", "x11"] }
```

- `default-features = false` is required: the defaults include `gpui-pre`, which compiles upstream GPUI too
- The same applies to every other `gpui-kit` entry, including `[dev-dependencies]`:
  `gpui-kit = { version = "1", default-features = false, features = ["test-support"] }`
- Enable it only through this feature. Never add `gpui-fast` as a direct dependency or use `[patch]`
- Imports, `gpui_kit::init` and `#[gpui_kit::test]` stay the same
- Verify with `cargo tree -i gpui`: it should print no dependency tree (`Cargo.lock` may still list it)
- If GPUI Fast causes a bug, report it. Don't switch backends without permission

## Folder Structure

Mirrors the Inertia frontend layout (`inertia/` → `src/`). There is no server: `pages/` are screens, routing is client-side.

```text
Cargo.toml
assets/
  fonts/
  icons/                # SVG, loaded via the Assets source
src/
  main.rs               # Entry — init, assets, open window (≈ app.tsx)
  app.rs                # Root view: layout shell + router outlet
  routes.rs             # Route enum + route → page mapping
  theme/                # ≈ css/ — Tailwind v4 `@theme` equivalent
    tokens.rs           # SINGLE source of truth: palette, semantic colors, space, radius, font
    apply.rs            # Pushes tokens into gpui-kit's Theme at startup
  pages/                # Screens — one file per route, follows Next.js App Router structure
    home.rs
    auth/
      sign_in.rs
      sign_up.rs
      sign_up/          # Page-local parts (≈ _components/)
        password_field.rs
    auth.rs
  components/
    ui/                 # Shadcn-style primitives: owned, editable, wrap gpui-kit components
    {group}/            # App-specific components grouped by type
    ui.rs
  hooks/                # Reusable entity/subscription helpers (≈ React hooks)
  lib/
    ffi/                # The only place `unsafe` is allowed (see rust.md)
    validators/         # Pure validation functions for forms
    utils.rs            # `cx_merge`-style helpers, formatting
  providers/            # Globals & app-wide entities (router, session, settings)
  types/                # Shared domain types
  actions.rs            # `actions!` declarations + key bindings
tests/                  # Integration tests (logic only)
```

> [!NOTE] Non-UI business logic (storage, network, parsing) goes in `lib/` or a new top-level module such as `services/` only when asked. Views stay thin.
