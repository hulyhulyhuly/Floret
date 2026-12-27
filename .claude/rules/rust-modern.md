---
paths:
  - "**/*.rs"
  - "**/Cargo.toml"
  - "Cargo.lock"
  - "rust-toolchain.toml"
  - "clippy.toml"
  - "deny.toml"
  - "rustfmt.toml"
  - ".cargo/config.toml"
---

# Modern Rust

Floret is written for the newest nightly and edition 2024. Older compilers do not matter, so
never choose an older way of writing something for their sake.

What a tool can check, a tool checks: the lints in the root `Cargo.toml` with `clippy.toml`,
the format in `rustfmt.toml`, and other people's crates in `deny.toml`. This file has only
the rest. If you notice an old habit that a lint could catch, switch that lint on instead of
adding a line here.

## Toolchain

- `rust-toolchain.toml` names one nightly by its date, for every machine, CI and the releases.
  Run plain `cargo`, never `cargo +something`.
- **Your memory of Rust is older than this compiler.** Look unstable or recent APIs up in its
  own source, `$(rustc --print sysroot)/lib/rustlib/src/rust/library`, and compile a small
  example before you say that something exists, is stable, or is gated.
- To raise the nightly, change the date, then run the checks below. The compiler names the
  gates that are not needed any more (`stable_features`) and new lints; remove and fix those
  in the same commit.
- Put a `-Z` flag that a build needs into `.cargo/config.toml`, not into commands.

## Unstable features

- Use one if it makes the code shorter, safer or clearer than the best stable way. Not to try
  it out, and not for a single line that is fine without it.
- Declare it in the crate root, with a comment that says what it is for. Look there first:
  what is on already may be used everywhere in that crate.
- Never one that the compiler calls incomplete (`incomplete_features`). Today these are, among
  others, `generic_const_exprs`, `specialization`, `guard_patterns`, `unsafe_fields`,
  `ergonomic_clones`, `move_expr`, `never_patterns` and `async_fn_in_dyn_trait`.

## Old habits, and what to write today

| Not | But | Gate |
| --- | --- | --- |
| `lazy_static!`, `once_cell` | `LazyLock`, `OnceLock`; `get_or_try_init` if it can fail | the latter: `once_cell_try` |
| `std::sync::Mutex` and `PoisonError`, `parking_lot` | `std::sync::nonpoison::{Mutex, RwLock, Condvar}` | `sync_nonpoison`, `nonpoison_*` |
| an `impl Default` that lists the fields | `field: T = value` and `derive(Default)`, if the value is const | `default_field_values` |
| a closure that is called at once, for `?` | `try { … }` | `try_blocks` |
| `as` between integers | `From`, `try_from`, `cast_signed`; `saturating_cast`, `wrapping_cast`, `strict_cast` | the latter three: `integer_casts` |
| `if !status.success() { bail!(…) }` | `status.exit_ok()?` | `exit_status_error` |
| `Infallible` | `!`, also as a type argument: `Result<T, !>` | |
| `assert!(matches!(…))`, `assert!(result.is_err())` | `assert_matches!(result, Err(TheError))` | |
| `cfg-if`, a ladder of `#[cfg]` | `cfg_select!` | |
| `scopeguard`, a struct only for its `Drop` | `std::mem::DropGuard`; `DropGuard::dismiss(guard)` | |
| `strip_prefix(x).unwrap_or(text)` | `trim_prefix(x)`, `trim_suffix(x)` | |
| `windows(2)` and indexes | `array_windows()` with `[a, b]` | |
| `retain` and a second list | `extract_if` (`Vec` and `BTreeMap` take a range first) | |
| `chrono`, `time` | `jiff`: `Timestamp`, `ZonedDateTime`, `SignedDuration` | |
| nested `if let`, `match` with an early `return` | `let … else`, `if let … && let …`, `if let` in the guard of a `match` | |

## Judgement

- **Edition 2024 drops earlier.** What the condition of `if let` borrows or locks is gone
  before `else`, and what the last expression of a block borrows before the locals are. The
  value of a `match` still lives until its end: do not lock in there.
- **`impl Trait` captures every lifetime.** A function that returns an element but keeps
  neither `self` nor `cx` says so, or its caller cannot use `cx` again:
  `impl IntoElement + use<>`, `+ use<V>`.
- **Errors.** Libraries have an enum with `thiserror`, whose variants say what was attempted
  and on what (path, id); programs add context with `anyhow`. `expect` is for what only a
  mistake in Floret itself can cause, with `#[expect(clippy::expect_used, reason = "…")]`.
  Everything else reaches the user as a message or the log.
- **Lints.** `#[expect(lint, reason = "…")]` right at the place, never `#[allow]`. If a lint
  is wrong in general, change the table in the root `Cargo.toml` and say there why.
- **`unsafe`.** The `SAFETY` comment says why each condition of the called function is met, not
  what the call does. No reference to a `static mut`; `&raw const` and `&raw mut` for pointers.
- **Dependencies.** First the standard library, then a crate that is in `Cargo.lock` already,
  only then a new one: looked after, with its default features off if they are not needed, and
  with its version in the root `Cargo.toml`. If `cargo-deny` rejects it, look for another one
  before you add an exception to `deny.toml`.
- **Imports** from a child module begin with `self::`, so that rustfmt puts them with those
  of the crate and not with those from other crates.
- **Comments** say why. The code says what.

## Concurrency

There is no Tokio. GPUI runs futures: `cx.spawn` on the main thread, `cx.background_spawn` on
its threads. Files, processes and the network belong on the latter.

- Keep the `Task` that you get, or `detach()` it. Dropping it cancels the work.
- Hold no lock and no `RefCell` borrow across an `.await` or a call that can come back to
  you, such as `update` or a callback.
- A public trait with an async function that runs on other threads returns
  `impl Future<Output = T> + Send`, because `async fn` there promises no `Send`.
- `std::env::set_var` is `unsafe`: other threads may read the environment. Tests pass such
  values as arguments.

## Before you are done

```sh
cargo fmt --all
cargo clippy --workspace --all-targets    # not a single warning
cargo test --workspace
```

Code for another system is not compiled here. On any system, this checks the crates that have
the most of it: `cargo clippy --target aarch64-apple-darwin -p floret-platform -p floret-core`.
docs/ARCHITECTURE.md, "Testing and CI", tells how to run everything on a Mac.
