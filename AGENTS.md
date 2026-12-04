# AGENTS.md

stax: Rust CLI for stacked Git branches and PRs. Branch metadata lives in git refs (`refs/branch-metadata/<branch>`, trunk in `refs/stax/trunk`), compatible with freephite. Everything else is discoverable from `src/`; this file only covers what isn't.

## Layout

- `src/application/` — presentation-neutral use cases: no `println!`, stdin/stdout, `commands/`, `tui/`, or UI crates (`dialoguer`, `ratatui`, `console`). `make lint` enforces it. UI lives in `commands/` or `tui/`.
- `src/engine/`, `src/ops/`, `src/git/repo.rs` — core graph, operations, and git access. Changes here take the full local gate (below).
- `src/cli/mod.rs` — command dispatch. Commands that must work outside a repo (`setup`, `auth`, `config`, `doctor`, `web`) are dispatched before `ensure_initialized()`; add new repo-less commands there, or they trigger `init`.
- `src/commands/stack_palette.rs` — the only stack color source; no per-command palettes.
- `src/config/default_config.toml` — every config option needs an entry.
- `Cargo.toml` `include` — the published crate is an allowlist. A new `include_str!`/`include_bytes!` (or any build-time file) outside `src/` must be added there, or `cargo publish` verification fails at release; check with `cargo package --list`.
- `tests/all_tests.rs` — the single integration test binary (`autotests = false`). Register a new `tests/<name>_tests.rs` with `#[path = "<name>_tests.rs"] mod <name>_tests;` and import helpers with `use crate::common;`. Scope runs by module path (`cargo nextest run <name>_tests::`); `cargo test --test <name>` does not exist.

## Workflow

- Work in a dedicated stax worktree per task, on a branch stacked on its real parent.
- Before opening a PR for a non-trivial change, get one independent review from the `stax-reviewer` agent (`.claude/agents/stax-reviewer.md`). Fix blocking findings; fix doc wording and style directly without another review round.
- Submit only the current branch with `stax branch submit`. Plain `stax submit` submits the whole stack.
- Merging to main and marking a draft ready for review need explicit user approval.

## Verification

```bash
cargo nextest run <module>::   # scoped tests, e.g. status_tests::
make lint-fast                 # fmt + clippy on lib/bin targets; use while iterating
make lint                      # full lint gate
make test                      # full suite
```

| Gate | When | Commands |
|------|------|----------|
| Draft PR (default) | every change | `cargo check`, `make lint-fast`, `git diff --check`, focused `cargo nextest run <pattern>` for the changed behavior |
| Full local | change touches `engine/`, `git/repo.rs`, or `ops/` | `make lint` and `make test` locally before opening the draft |
| Full | before a draft is promoted to ready or merged | CI runs `make lint` and `make test`; if CI is unavailable, run both locally on the exact PR head |

- The PR description states which gate produced the evidence: scoped draft gate, full local gate, or CI.
- Use the Make lint targets, not ad hoc `cargo clippy`, so flags match CI.
- `make test` is the only way to run the full suite. The suite spawns `git` + `stax` subprocesses per test; a bare `cargo test` is slow, flaky, and exhausts file handles. `make test` uses the `test-container` Cargo profile and sanitized env (`STAX_DISABLE_UPDATE_CHECK`, `RUST_MIN_STACK`, capped `NEXTEST_TEST_THREADS`), matching CI.
- macOS: `make test` routes through Docker (native macOS is slow and sensitive to endpoint-security tooling). If the Docker daemon is down, ask the user to start Docker Desktop; `make test-native` is not a fallback.
- Linux: `make test` runs natively and the native filesystem is the fast path. `make test-docker` exists only to reproduce CI's container. Inside tmux, unset `TMUX` and `TMUX_PANE` first; worktree lane tests inherit them.
- PTY tests (`test_sync_interactive_*`) timing out natively on Linux have two known causes, check in order: (1) a test helper without a temp `HOME` reads `~/.config/stax/config.toml`, where e.g. `[sync] confirm_delete = false` changes the prompt flow so the input script waits forever; (2) a non-system `script` ahead of `/usr/bin/script` (`which -a script`, fix `PATH`).

## Rules that aren't obvious from the code

- Rebasing descendants (`restack`, `merge`, `sync --restack`) must preserve `parent_branch_revision` and use `git rebase --onto <new> <old>`. A plain `git rebase <trunk>` replays squash-merged history.
- When merging stacks, rebase and retarget children before deleting the base branch, or GitHub auto-closes their PRs.
- Walk the branch graph iteratively with cycle detection. Metadata can be corrupted, so never recurse over it.
- Send progress and prompts to stderr so `--json` and piped stdout stay clean.
- Interactive pickers and TUIs: gate on `stdin` + `stderr`/`stdout` being terminals and preflight the input backend before entering the alternate screen (`isatty` alone is not enough), falling back to non-interactive output; style prompt text against the stream it renders on; keep `st co` and `st ls` visually aligned (same tree/colors, both renderers updated together); check layouts at ~80 columns.
- `dialoguer::FuzzySelect` items stay plain and let the picker own highlighting; clear and position the cursor before invoking a dialog so navigation doesn't scroll the terminal.
- TUI startup paints from cheap repo data first and defers per-item Git/tmux inspection; background loaders mark an item `loading` only once its worker starts, not when queued.
- TUI actions that shell back into `stax` must leave the alternate screen and drop live app/repo state before spawning the child.
- Read-only commands (`ls`, `ll`, `log`) read from libgit2 and batch or parallelize anything else; no broad `git` subprocess scans. Sync metadata refresh scales with local tracked branches (look up known PR numbers), never lists every open PR.
- Completion footers print after all foreground work; a best-effort refresh that can block shows as a timed progress step.
- Amend-style commands (`modify`, `create -m`) detect zero-ahead tracked branches and create a first branch-local commit instead of rewriting the inherited parent commit.
- Route to worktrees by path or checked-out branch, never by display basename (two worktrees can share one).
- Stack-link comments/bodies render each PR's own chain, not a trunk-wide `current_stack`. `Stack::load` derives child lists from normalized records only; adding synthetic edges duplicates nodes in status/log.
- Branch cleanup computes the confirmed deletion set before reparenting descendants or retargeting PR bases. Once the user confirms "remove anyway" or passes `--force`, the final `git worktree remove` is forced too.
- Drop live libgit2 handles before spawning `git checkout`/`git worktree remove`; reopen from a saved repo path, not `Repository::discover(".")`, since the current worktree directory may be gone. Branch cleanup verifies refs with `git show-ref` and deletes with `git branch -D`, and names the owning worktree plus recovery commands when a linked worktree blocks a destructive action.
- Shared bash/zsh shell snippets: clear conflicting aliases (`stax`, `st`, `sw`) first, use `whence -p` (zsh) / `type -P` (bash) for the real binary, and avoid zsh-special locals like `path`. Only `wt go/create`, `lane`, and removing the current worktree need shell-side handling; everything else goes straight to the binary.
- Forge clients set explicit connect/read/write timeouts; duplicate-PR responses for the same head are idempotent (look up the existing PR and continue).

## Tests

- Cover the happy path, the error path, and edge cases. Prefer integration tests that run the real `stax` binary in a temp repo; a new command or flag needs at least one.
- Tests must be hermetic: no GitHub tokens, no user `STAX_*` env, null `GIT_CONFIG_GLOBAL`/`GIT_CONFIG_SYSTEM`. Configure the child command instead of calling `env::set_var`/`remove_var` (lint enforces this). Helpers that spawn stax (including PTY/`script` wrappers) point `HOME` at a temp dir and drop `XDG_CONFIG_HOME`/`GH_CONFIG_DIR`; prefer a temp `HOME` over `STAX_CONFIG_DIR`, which disables the repo `stax.toml` overlay.
- Tests that must run outside any Git repo need temp dirs outside the workspace; `git discover` walks up into the repo.

## Documentation Policy

When a change touches user-visible behaviour — new commands, changed flags, renamed concepts, removed features, or updated defaults — update in the same PR:

- **`README.md`** — if the change affects the quick-start, core commands table, key capabilities, or any section a first-time user would read.
- **`docs/`** — the relevant page(s) under `docs/commands/`, `docs/workflows/`, `docs/configuration/`, etc.; one canonical page per command.
- **`skills.md`** — the command map, high-value flags, workflow examples, best practices, or tips that reference the changed behaviour. AI coding agents consume this file, so stale entries actively cause failures.

If none need updating, leave a one-line note in the PR description explaining why. Check flags against `stax --help`.
