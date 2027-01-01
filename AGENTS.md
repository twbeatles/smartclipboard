# AGENTS.md — SmartClipboard Pro

## Repository layout

Root Cargo workspace; build output is in `target/`.

- `crates/core/` — `smartclipboard-core`: database, vault, clipboard, paste,
  import/export, updater (`src/`, `tests/`, `fixtures/`). No UI dependency.
- `crates/desktop/` — `smartclipboard-desktop`: the GPUI app
- `tools/` — release-only helpers (signed update-manifest builder; the Python
  classic edition was retired after v11.0.1 and removed with its Tauri-era artifacts)
- `docs/` — `NATIVE_PARITY_MATRIX.md` (parity tracker), `gpui-ui-stack-design.md`
  (why and how the UI moved from Tauri to GPUI)
- `PRODUCT.md`, `DESIGN.md` — product truth and design system for UI work
- `PROJECT_AUDIT.md` — 기능·런타임 안정성 감사 보고서(6차 2026-12-30 작성 + 7차 2027-01-01 구조 분할 addendum, 링크 정정)
- `legacy/` is untracked local leftover (retired Python edition), not a build input; ignore it.

`claude.md` and `.gemini/GEMINI.md` are short pointers now; this file is the
authoritative agent guide. The native edition is the only development surface.

## Core conventions

- Single `Mutex<Connection>` in `database/connection.rs`; all DB access goes
  through `with_conn`. Never hold the guard across clipboard I/O.
- Manual `BEGIN IMMEDIATE`/`COMMIT` must always pair with `ROLLBACK` on error
  (see `vault/manager/password.rs`, `import_export/import_json.rs` for the IIFE pattern).
- Every internal clipboard write must use the shared `AppState.write_guard`
  and mark **after** writing with the real sequence number.
- No `.unwrap()` on untrusted/stored data in Vault/DB paths — return `AppError`.
- `Fernet::encrypt` IVs come from the OS CSPRNG; deterministic IVs are a bug.
- Import paths: dual-format read (`items`/`history`), collection remap by name,
  FILE signature rebuild, pre-import backup attempt, single transaction.
- Files use CRLF line endings; run `rustfmt --edition 2021` on touched files.
- Split a module by moving code into `<name>/` with a `mod.rs` facade that
  re-exports the old public paths; method bodies move verbatim, no caller changes.

- Logic shared by UI entry points lives in `services/` (one file per concern:
  `state`, `capture`, `settings`, `palette`, `secrets`, `title`); background changes
  reach the UI as `AppEvent`s. Copying (text and images) goes through
  `paste::copy_item`.

## Desktop UI conventions

- `shell/` owns hotkeys, tray and windows and handles every `Command`;
  `main_window/` (`state`, `window`, `actions`, `topbar`, `sidebar`,
  `list`, `render`, `preview`), `mini/`, `trash/`, `transform.rs`,
  `vault/` are the views; `widgets.rs`, `theme.rs` and
  `format.rs` are shared.
- Never call `ShowWindow`/`SetForegroundWindow`-style functions inside a GPUI
  update: they dispatch messages re-entrantly and GPUI drops them. Use
  `native_call` in `mini/` (`mod.rs`), or call from an async context.
- Database, file and network work runs through `jobs::run`, not on the UI thread.
  Notes and settings go through `Saver`, which writes them in order; `jobs::run`,
  export and quitting flush it first. Edits use `jobs::edit`, which tells every
  list to reload even if the dialog that started them is closed.
- Plain dialogs return `false` from `on_ok`, or Enter in an input closes them.
- Closing the main window frees it; the mini window is reused and hidden.
- Colors come from `Palette`. Red is only for the selected sticker and
  destructive actions.
- GPUI and gpui-kit break APIs often: versions are pinned, upgrade deliberately.
- UI tests that press transform or copy buttons write the real clipboard.
- Test new databases too: the fixture in `crates/core/fixtures` was created by the
  Python edition and hides mistakes in `init_schema`.

## Verification (needs network for first fetch)

```powershell
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
```

`PROJECT_AUDIT.md` §3 lists what could not be verified in an offline sandbox.
