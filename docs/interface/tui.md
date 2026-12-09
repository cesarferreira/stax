# Interactive TUI

Run `st` with no arguments to open the stack dashboard.

```bash
stax
```

![stax TUI](../assets/tui.png)

## Features

- Full-width stack tree across the top with ahead/behind counts (matching `st ls`), PR status, sync indicators, and live CI; it is only as tall as the stack (up to 40% of the screen, then it scrolls), with the summary and patch side by side below
- Selected-branch summary with the recommended next action and live CI progress; when the branch has a PR, the summary shows its link under the PR status (the full URL when it fits, otherwise `Open PR #N ↗`) and clicking it opens the PR
- Patch viewer with file banners instead of raw git headers, old/new line numbers, highlighted changed words in edited lines, and `{`/`}` to jump between files
- Hub for the rest of stax: sync, commit/amend, merge, undo/redo, split, and the PR browser, readiness, board, and worktree dashboards are one key away
- Command palette (`:`) that fuzzy-finds every action by name; the help overlay (`?`) is generated from the same key table
- Mouse support: click a branch to select it, click a pane to focus it, click the summary's PR link to open it, scroll the patch or branch list with the wheel
- Toast notifications for results and errors, and live progress lines while restack/submit run
- Runtime pane toggles for small terminals (`1` Stack, `2` Summary, `3` Patch), remembered per repo; the footer drops low-priority hints to fit narrow terminals but always keeps `:`, `?`, and `q`

The dashboard renders immediately from local stack data, then fetches live CI for the selected branch in the background. Diffs are loaded lazily and cached under the repo's common `.git/stax` directory, so reopening the TUI can show unchanged branch patches immediately. Pane visibility is also saved there, so `1`/`2`/`3` layouts stick across launches. While checks are running, the stack row shows a completed/total counter and the summary pane expands with pass/fail/running counts plus elapsed/ETA.

Actions that need the full terminal (sync, modify, merge, undo, and the other dashboards) leave the TUI, run the matching `stax` command, and return. Line-oriented commands wait for `Enter` so you can read their output first. If anything run from the dashboard (a restack, a move, or a handed-off command such as sync or merge) leaves a rebase stopped on conflicts, stax asks whether to undo the whole operation (`stax undo`), abort just the rebase (`stax abort`), or exit so you can resolve the conflicts and run `stax continue`.

Mouse capture means plain drag-selection is handled by the TUI; most terminals still select text with `Shift`+drag (`Option`+drag in some macOS terminals).

## Keybindings

| Key | Action |
|---|---|
| `j/k` or `↑/↓` | Navigate branches (scroll when the patch pane is focused) |
| `Enter` | Checkout branch |
| `[` / `]` | Check out parent / child of the current branch |
| `g` / `G` | Jump to first / last branch (top / bottom of the patch when focused) |
| `PgUp` / `PgDn` | Page through the patch or branch list |
| `{` / `}` | Previous / next file in the patch |
| `/` | Search / filter branches |
| `n` | Create branch |
| `c` | Commit or amend (`st modify`) |
| `e` | Rename current branch |
| `d` | Delete branch |
| `m` | Move branch onto a new parent |
| `O` (Shift+o) | Enter reorder mode |
| `x` | Split current branch (`st split`) |
| `r` | Restack selected branch |
| `R` (Shift+r) | Restack all branches in stack |
| `o` | Open selected branch PR in your browser |
| `s` | Submit stack |
| `f` | Sync trunk and clean merged branches (`st sync`) |
| `M` (Shift+m) | Merge stack PRs (`st merge`) |
| `u` / `U` | Undo / redo the last operation |
| `p` | PR browser and review (`st pr browse`) |
| `a` | PR readiness (`st ready`) |
| `b` | PR / issue board (`st board`) |
| `w` | Worktree dashboard (`st wt`) |
| `Tab` | Cycle focus between Stack, Summary, and Patch |
| `1` / `2` / `3` | Show/hide Stack, Summary, and Patch panes |
| `:` | Command palette |
| `?` | Show keybindings (scroll with `j/k`, `↑/↓`, `PgUp/PgDn`; any other key closes) |
| `q`/`Esc` | Quit |

## Reorder mode

![Reorder mode](../assets/reordering-stacks.png)

1. Select a branch and press `O`
2. Move with `Shift+↑/↓`
3. Review previewed reparent operations
4. Press `Enter` to apply and restack

## Split mode

Split a branch with multiple commits into stacked branches.

```bash
st split
```

| Key | Action |
|---|---|
| `j/k` or `↑/↓` | Navigate commits |
| `s` | Add split point at cursor |
| `d` | Remove split point |
| `S-J/K` | Move split point down/up |
| `Enter` | Execute split |
| `?` | Toggle help |
| `q`/`Esc` | Cancel |

Splits are transactional and recoverable with `st undo`.

## Hunk split mode

Split a single-commit branch by selecting individual diff hunks.

```bash
st split --hunk
```

Two-pane layout: file/hunk list on the left, diff preview on the right. Splitting happens in rounds — select hunks, name the new branch, repeat until all hunks are assigned.

### List mode (default)

| Key | Action |
|---|---|
| `j/k` or `↑/↓` | Navigate files and hunks |
| `Space` | Toggle hunk selection |
| `a` | Toggle all hunks in current file |
| `u` | Undo last selection change |
| `Tab` | Switch to sequential mode |
| `Enter` | Finish round (proceed to naming) |
| `?` | Show help |
| `q`/`Esc` | Abort |

### Sequential mode

Step through hunks one at a time with yes/no prompts. Press `Tab` to return to list mode.

| Key | Action |
|---|---|
| `y` | Accept hunk and advance |
| `n` | Skip hunk and advance |
| `a` | Toggle file and jump to next file |
| `u` | Undo |
| `Enter` | Finish round |

### Flow

1. Select hunks for the first new branch
2. Press `Enter`, confirm the branch name
3. Repeat for remaining hunks
4. stax creates the branch chain and updates stack metadata after the last round

Default branch name suggestion: `<original>_split_N` for intermediate rounds, original name for the final round. Recoverable with `st undo`.
