# Changelog

All notable changes to this project will be documented in this file.

## [0.126.0] - 2026-12-22

### 🚀 Features

- *(sync)* Add sync.remove_worktrees to remove linked worktrees without prompting ([#1032](https://github.com/cesarferreira/stax/issues/1032))

### 🐛 Bug Fixes

- Discover SHA-256 repositories and parse their commit IDs ([#1029](https://github.com/cesarferreira/stax/issues/1029))

### 💼 Other

- Allow sync to fetch all tags by default with sync.fetch_tags ([#1027](https://github.com/cesarferreira/stax/issues/1027))
- Detect merged/closed PRs by head branch in sweep and sync ([#1030](https://github.com/cesarferreira/stax/issues/1030))
- Unpublished-commit guard and cache for no-PR lookups ([#1031](https://github.com/cesarferreira/stax/issues/1031))
## [0.125.0] - 2026-12-16

### 🚀 Features

- Make install use the release recipe ([#1011](https://github.com/cesarferreira/stax/issues/1011))

### 🐛 Bug Fixes

- Anchor Cargo include patterns to the crate root ([#1009](https://github.com/cesarferreira/stax/issues/1009))
- *(wt)* Align worktree picker columns for long names and branches ([#1016](https://github.com/cesarferreira/stax/issues/1016))

### 📚 Documentation

- Replace static README hero with animated k7 demo ([#1010](https://github.com/cesarferreira/stax/issues/1010))

### ⚡ Performance

- Speed up stack reads, navigation and branch cleanup ([#1012](https://github.com/cesarferreira/stax/issues/1012))
- Batch stack diffs, validate metadata once and reuse patch scans ([#1013](https://github.com/cesarferreira/stax/issues/1013))
- Speed up sync planning and sweep by sharing Git history checks ([#1015](https://github.com/cesarferreira/stax/issues/1015))
- Trace Git staging and submit costs and add a monorepo benchmark ([#1017](https://github.com/cesarferreira/stax/issues/1017))
- Fetch only changed submit refs for standard remotes
- Skip redundant index and worktree scans during create and amend
- Use native Git checkout for same-tip branch creation
- Avoid loading the full index into libgit2 for conflict checks
- Stop sync tree scans at the first blob difference and overlap read-only probes

### 🎨 Styling

- Simplify the up-to-date ref match arm

### 🧪 Testing

- Cover unchanged and deleted submit heads
- Report and verify merge-base reuse during sync planning

### ⚙️ Miscellaneous Tasks

- Release
## [0.124.0] - 2026-12-10

### 🚀 Features

- *(tui)* Make the dashboard a stax hub with a command palette, richer patch view, and mouse support ([#1003](https://github.com/cesarferreira/stax/issues/1003))
- *(tui)* Show the stack as a full-width band so branch names and PR numbers stop getting cut off ([#1004](https://github.com/cesarferreira/stax/issues/1004))

### 🐛 Bug Fixes

- *(merge)* Remove macOS desktop notifications
- Clear Rust compiler deprecation warnings ([#1006](https://github.com/cesarferreira/stax/issues/1006))

### 💼 Other

- Publish the crate from an include allowlist ([#1001](https://github.com/cesarferreira/stax/issues/1001))
- Show a clickable PR link in the TUI summary pane ([#1005](https://github.com/cesarferreira/stax/issues/1005))
- Updated cargo lock
- Show progress during slow sync working-tree checks ([#1008](https://github.com/cesarferreira/stax/issues/1008))

### ⚙️ Miscellaneous Tasks

- Release
## [0.123.1] - 2026-12-03

### 🐛 Bug Fixes

- *(sync)* Reset trunk when its local-only commits already landed upstream ([#996](https://github.com/cesarferreira/stax/issues/996))
- *(tui)* Keep branch names visible in wide stacks ([#957](https://github.com/cesarferreira/stax/issues/957)) ([#997](https://github.com/cesarferreira/stax/issues/997))

### ⚙️ Miscellaneous Tasks

- Release
- Release
## [0.123.0] - 2026-12-01

### 🐛 Bug Fixes

- *(worktree)* Claim excess idle slots under pool lock before eviction
- *(worktree)* Detach parked slots onto trunk instead of checking it out
- *(auth)* Create credentials file with 0600 permissions before writing token
- *(merge)* Preserve metadata when local branch deletion fails and share cleanup
- *(checkout)* Make branch tree traversal iterative to prevent stack overflow
- *(ops)* Save receipts atomically and use getrandom for op IDs
- Close audit findings in undo, merge cleanup, forge paging and worktree pool
- Close the remaining audit findings in sync, undo, merge, tmux and status
- *(sync)* Keep the tracking ref when the pushed tip cannot be saved; drop saved tips of deleted branches

### 💼 Other

- Add `st rs --tags` to fetch all remote tags ([#975](https://github.com/cesarferreira/stax/issues/975))
- Consolidate project guidance in AGENTS.md ([#985](https://github.com/cesarferreira/stax/issues/985))

### ⚡ Performance

- *(log)* Compute subtree sizes once per root instead of per child
- *(merge)* Parallelize pre-flight PR lookup and status fetches
- *(submit)* Parallelize --no-pr PR discovery and stack-link body prefetch
- *(worktree)* Inspect worktrees concurrently in stax wt ll
- *(worktree)* Skip up-to-date worktrees in stax wt rs

### ⚙️ Miscellaneous Tasks

- Release
## [0.122.0] - 2026-11-27

### 💼 Other

- Expose structured Stax checkout for pickers ([#958](https://github.com/cesarferreira/stax/issues/958))
- Isolate integration tests from developer config ([#962](https://github.com/cesarferreira/stax/issues/962))
- Reconcile all tracked branches with sync --get ([#959](https://github.com/cesarferreira/stax/issues/959))
- Show local and remote branch drift in status ([#960](https://github.com/cesarferreira/stax/issues/960))
- Add `st pull` to reconcile and restack every stack ([#963](https://github.com/cesarferreira/stax/issues/963))
- Keep merged branches when sync runs without a terminal ([#964](https://github.com/cesarferreira/stax/issues/964))
- Handle dirty trees cleanly in non-interactive sync commands ([#965](https://github.com/cesarferreira/stax/issues/965))
- Speed up stax-dev for small fixes ([#966](https://github.com/cesarferreira/stax/issues/966))
- Replace the stax-dev pipeline with a lighter workflow ([#967](https://github.com/cesarferreira/stax/issues/967))
- Add `stax history` for a compact one-line git log
- Show release notes on the first run after an upgrade ([#973](https://github.com/cesarferreira/stax/issues/973))
- Show durations over a minute as minutes and seconds ([#974](https://github.com/cesarferreira/stax/issues/974))

### ⚙️ Miscellaneous Tasks

- Release
## [0.121.0] - 2026-11-20

### 💼 Other

- Add `stax pr browse`, an interactive PR browser and reviewer ([#948](https://github.com/cesarferreira/stax/issues/948))
- Add non-interactive `pr show`, `pr diff`, `pr comment` and `pr approve` commands ([#952](https://github.com/cesarferreira/stax/issues/952))
- Rewrite the README around the stacked PR workflow ([#954](https://github.com/cesarferreira/stax/issues/954))
- Add a stax logo to the README header ([#955](https://github.com/cesarferreira/stax/issues/955))
- Show a helpful link when browser launch fails ([#956](https://github.com/cesarferreira/stax/issues/956))

### ⚙️ Miscellaneous Tasks

- Release
## [0.120.0] - 2026-11-14

### 🚀 Features

- *(wt)* Add unlock action to worktree dashboard ([#949](https://github.com/cesarferreira/stax/issues/949))
- *(wt)* Add lock/unlock CLI commands and dashboard lock key ([#950](https://github.com/cesarferreira/stax/issues/950))

### ⚙️ Miscellaneous Tasks

- Release
## [0.119.1] - 2026-11-12

### 💼 Other

- Stop sync patch-id detection from lazy-fetching blobs in partial clones

### ⚙️ Miscellaneous Tasks

- Release
## [0.119.0] - 2026-11-10

### 💼 Other

- Show fetch and remote probe timings in sync traces ([#940](https://github.com/cesarferreira/stax/issues/940))
- Show CI fetch and history timings in sync traces ([#941](https://github.com/cesarferreira/stax/issues/941))
- Speed up sync and throttle CI history recording ([#942](https://github.com/cesarferreira/stax/issues/942))
- Document native Linux test workflow ([#944](https://github.com/cesarferreira/stax/issues/944))
- Keep undo history focused and prune old backups ([#943](https://github.com/cesarferreira/stax/issues/943))
- Show finish-transaction and trunk-summary waits in sync timings
- Time every sync phase in trace and verbose timing summary
- Bound the trunk summary wait in human-readable sync output
- Trace each merged-branch detection step in sync
- Run merged-branch git listings in parallel during sync
- Fix submit replaying trunk history when the stored boundary is stale ([#945](https://github.com/cesarferreira/stax/issues/945))
- Detect and repair stale parent boundaries in validate and fix ([#946](https://github.com/cesarferreira/stax/issues/946))
- Added make release

### ⚙️ Miscellaneous Tasks

- Release
## [0.118.2] - 2026-11-04

### 🚀 Features

- *(submit)* Add --no-restack to publish local heads ([#937](https://github.com/cesarferreira/stax/issues/937))

### ⚙️ Miscellaneous Tasks

- Release
## [0.118.1] - 2026-10-26

### 🐛 Bug Fixes

- *(branch)* Honor lowercase config in mutations ([#902](https://github.com/cesarferreira/stax/issues/902))

### 🧪 Testing

- *(refresh)* Cover --get scope with all stacks ([#893](https://github.com/cesarferreira/stax/issues/893))

### ⚙️ Miscellaneous Tasks

- Silence yanked clipboard-win and stale git-cliff release notices ([#935](https://github.com/cesarferreira/stax/issues/935))
- Release
## [0.118.0] - 2026-10-25

### 💼 Other

- Added preflight

### ⚙️ Miscellaneous Tasks

- Release
## [0.117.0] - 2026-10-16

### 🚀 Features

- *(gh-stack)* Recommend gh-stack v0.2.1 and silence its upgrade notifier ([#923](https://github.com/cesarferreira/stax/issues/923))
- *(tui)* Open PR with o, move reorder to O ([#927](https://github.com/cesarferreira/stax/issues/927))

### 💼 Other

- Document current-work PR submission flow ([#818](https://github.com/cesarferreira/stax/issues/818))

### 📚 Documentation

- Document refresh --get reconciliation ([#891](https://github.com/cesarferreira/stax/issues/891))

### ⚙️ Miscellaneous Tasks

- Release
## [0.116.0] - 2026-10-13

### 🚀 Features

- *(sync)* Show what a restack is doing under the spinner ([#921](https://github.com/cesarferreira/stax/issues/921))

### 📚 Documentation

- *(ai)* Complete Hermes agent references ([#919](https://github.com/cesarferreira/stax/issues/919))

### ⚙️ Miscellaneous Tasks

- Release
## [0.115.0] - 2026-10-09

### 🚀 Features

- *(sync)* Continue on the next branch when cleanup deletes the current one ([#917](https://github.com/cesarferreira/stax/issues/917))

### 🐛 Bug Fixes

- *(restack)* Skip leading commits already squash-merged into the parent ([#916](https://github.com/cesarferreira/stax/issues/916))
- Fixed tests

### 💼 Other

- Removed bd
- Updated agents.md

### ⚙️ Miscellaneous Tasks

- Release
## [0.114.0] - 2026-10-05

### 🚀 Features

- *(sync)* Add --get flag to reconcile stack branches against remote ([#883](https://github.com/cesarferreira/stax/issues/883))
- *(refresh)* Add --get flag to reconcile stack branches against remote
- *(sync)* Add confirm_delete config to skip merged-branch prompts ([#901](https://github.com/cesarferreira/stax/issues/901))
- Add Hermes agent integration ([#905](https://github.com/cesarferreira/stax/issues/905))

### 🐛 Bug Fixes

- *(get)* Scope --force dirty-tree guard to tracked changes with a clearer error ([#884](https://github.com/cesarferreira/stax/issues/884))
- *(sync)* Retain and report closed unmerged PR branches ([#898](https://github.com/cesarferreira/stax/issues/898))
- *(sync)* Report --get skips in JSON ([#899](https://github.com/cesarferreira/stax/issues/899))

### 💼 Other

- Removed beads

### ⚙️ Miscellaneous Tasks

- Release
## [0.113.1] - 2026-09-15

### 🐛 Bug Fixes

- Lowercase generated branch names ([#876](https://github.com/cesarferreira/stax/issues/876))

### 💼 Other

- Bd init: initialize beads issue tracking
- Bd integration
- Added multi machine docs

### ⚙️ Miscellaneous Tasks

- Release
## [0.113.0] - 2026-09-09

### 🚀 Features

- *(ai)* Refresh LLM picker model IDs to current catalogs ([#875](https://github.com/cesarferreira/stax/issues/875))

### 🐛 Bug Fixes

- *(skills)* Repair broken symlinks and keep per-harness failures non-fatal ([#868](https://github.com/cesarferreira/stax/issues/868))
- *(board)* Commit label state after mutation succeeds ([#850](https://github.com/cesarferreira/stax/issues/850))

### 💼 Other

- Bump libraries ([#874](https://github.com/cesarferreira/stax/issues/874))

### 🧪 Testing

- *(refresh)* Cover all-stacks delete merged ([#863](https://github.com/cesarferreira/stax/issues/863))
- *(merge)* Cover ignore failed CI merge modes ([#859](https://github.com/cesarferreira/stax/issues/859))

### ⚙️ Miscellaneous Tasks

- Release
## [0.112.0] - 2026-09-07

### 🚀 Features

- *(stats)* Add local stacking health snapshot ([#866](https://github.com/cesarferreira/stax/issues/866))

### 🐛 Bug Fixes

- *(sweep)* Stop parsing the worktree marker into branch names ([#861](https://github.com/cesarferreira/stax/issues/861))

### ⚙️ Miscellaneous Tasks

- Release
- Release
## [0.110.0] - 2026-09-02

### 🚀 Features

- *(merge)* Add --ignore-failed-ci to override a red CI rollup ([#855](https://github.com/cesarferreira/stax/issues/855))
- *(refresh)* Add opt-in --delete-merged flag ([#858](https://github.com/cesarferreira/stax/issues/858))

### 🐛 Bug Fixes

- *(github)* Route GitHub API calls through the configured HTTP proxy ([#852](https://github.com/cesarferreira/stax/issues/852))
- *(continue)* Reparent orphaned branches onto trunk when recorded parent is gone ([#856](https://github.com/cesarferreira/stax/issues/856))

### 🚜 Refactor

- *(github)* Make the reqwest transport the only GitHub transport (stacked on #852) ([#853](https://github.com/cesarferreira/stax/issues/853))

### ⚙️ Miscellaneous Tasks

- Release
- Release
## [0.109.0] - 2026-08-31

### 🚀 Features

- *(board)* Add stax board dashboard for PRs and issues ([#831](https://github.com/cesarferreira/stax/issues/831))
- *(user)* Add `stax user` command for personal preferences ([#849](https://github.com/cesarferreira/stax/issues/849))

### 🐛 Bug Fixes

- *(sync)* Include tags when fetching with --full ([#832](https://github.com/cesarferreira/stax/issues/832))
- *(sync)* Persist ancestry-verified parentBranchRevision after squash-merge cleanup ([#834](https://github.com/cesarferreira/stax/issues/834))
- *(ops)* Track metadata-ref before/after OIDs at 3 more parentBranchRevision write sites ([#838](https://github.com/cesarferreira/stax/issues/838))
- *(create)* Wrap stax create in a Transaction, closing the last of #830's write sites ([#840](https://github.com/cesarferreira/stax/issues/840))
- *(detach)* Track metadata refs so undo actually reverses detach ([#842](https://github.com/cesarferreira/stax/issues/842))
- *(edit)* Track metadata ref for undo, and fix a real cp bug in the rebase editor ([#844](https://github.com/cesarferreira/stax/issues/844))
- *(restack)* Verify ancestry when recovering metadata after a manual rebase --continue ([#845](https://github.com/cesarferreira/stax/issues/845))
- *(split)* Verify ancestry and track metadata refs in the interactive split TUI ([#846](https://github.com/cesarferreira/stax/issues/846))

### 🧪 Testing

- *(sync)* Cover full fetch of remote-only tags ([#836](https://github.com/cesarferreira/stax/issues/836))
- *(reorder)* Pin the metadata-ref after-OID invariant, confirmed safe not buggy ([#847](https://github.com/cesarferreira/stax/issues/847))

### ⚙️ Miscellaneous Tasks

- Release
## [0.108.0] - 2026-08-28

### 🚀 Features

- *(cli)* Repurpose `st update` as CLI upgrade + skills-update proposal ([#812](https://github.com/cesarferreira/stax/issues/812))
- *(cli)* Add r alias for refresh ([#816](https://github.com/cesarferreira/stax/issues/816))
- *(branch)* Track all local branches ([#821](https://github.com/cesarferreira/stax/issues/821))

### 🐛 Bug Fixes

- *(gitlab)* Include head SHA when merging ([#820](https://github.com/cesarferreira/stax/issues/820))
- Fix st web linux tests
- *(sync)* Snapshot branch metadata in restack transaction, harden needs_restack ([#826](https://github.com/cesarferreira/stax/issues/826))
- *(release)* Auto-install cargo-release like git-cliff ([#829](https://github.com/cesarferreira/stax/issues/829))

### 💼 Other

- Let `st web` open any path inside a Git worktree ([#817](https://github.com/cesarferreira/stax/issues/817))
- Add resizable stack pane and safe web sync ([#823](https://github.com/cesarferreira/stax/issues/823))

### 🚜 Refactor

- *(cli)* Remove the now-redundant `st cli upgrade` subcommand ([#815](https://github.com/cesarferreira/stax/issues/815))

### 🧪 Testing

- Cover multi-branch undo and cross-phase metadata idempotency ([#827](https://github.com/cesarferreira/stax/issues/827))

### ⚙️ Miscellaneous Tasks

- Release
## [0.107.1] - 2026-08-27

### 🐛 Bug Fixes

- *(gitlab)* Retry transient MR source race ([#814](https://github.com/cesarferreira/stax/issues/814))

### ⚙️ Miscellaneous Tasks

- Release
## [0.107.0] - 2026-08-27

### 🚀 Features

- *(ai)* Support PR generation instructions ([#803](https://github.com/cesarferreira/stax/issues/803))

### 🐛 Bug Fixes

- *(ci)* Paginate GitHub status retrieval ([#798](https://github.com/cesarferreira/stax/issues/798))
- *(web)* Validate origins on session routes ([#799](https://github.com/cesarferreira/stax/issues/799))
- *(merge)* Enforce queue timeout deadline ([#800](https://github.com/cesarferreira/stax/issues/800))
- *(skills)* Refresh changed same-version content ([#801](https://github.com/cesarferreira/stax/issues/801))
- *(github)* Clarify repository authorization errors ([#802](https://github.com/cesarferreira/stax/issues/802))
- *(standup)* Report available review and CI signals ([#805](https://github.com/cesarferreira/stax/issues/805))
- *(submit)* Open a PR via a fork when you lack write access ([#808](https://github.com/cesarferreira/stax/issues/808))
- *(readme)* Match Tests badge style to the other badges

### 💼 Other

- Revise README badges for tests and downloads
- Fix badge link formatting in README.md

### 📚 Documentation

- *(watch)* Clarify iteration semantics ([#806](https://github.com/cesarferreira/stax/issues/806))

### 🧪 Testing

- *(submit)* Cover ODB replay fallback guards ([#804](https://github.com/cesarferreira/stax/issues/804))

### ⚙️ Miscellaneous Tasks

- Remove .pi/ (moved to dotfiles/pi for stow) ([#807](https://github.com/cesarferreira/stax/issues/807))
- Release
## [0.106.0] - 2026-08-26

### 🚀 Features

- *(gh-stack)* Support gh-stack v0.1.0 atomic stack merges ([#794](https://github.com/cesarferreira/stax/issues/794))

### 🐛 Bug Fixes

- Fix ready refresh after PR merges ([#796](https://github.com/cesarferreira/stax/issues/796))

### 💼 Other

- Add localhost web workspace with redesigned layout ([#791](https://github.com/cesarferreira/stax/issues/791))
- Remove the native macOS desktop app now that st web is the graphical workspace. ([#792](https://github.com/cesarferreira/stax/issues/792))
- Add screenshot to README for visual reference
- Removed plans
- New screenshot

### 🧪 Testing

- Isolate GitHub CLI auth in test repos ([#789](https://github.com/cesarferreira/stax/issues/789))

### ⚙️ Miscellaneous Tasks

- *(harness)* Tier draft PR verification ([#797](https://github.com/cesarferreira/stax/issues/797))
- Release
## [0.105.1] - 2026-08-23

### 🧪 Testing

- *(ci)* Make stax ci integration coverage deterministic ([#788](https://github.com/cesarferreira/stax/issues/788))

### ⚙️ Miscellaneous Tasks

- Release
## [0.105.0] - 2026-08-23

### 🐛 Bug Fixes

- Report installed skills correctly ([#779](https://github.com/cesarferreira/stax/issues/779))

### 💼 Other

- Improve error outside Git repositories ([#784](https://github.com/cesarferreira/stax/issues/784))
- Octocrab 0.54.1, adapt to newly-required PR fields ([#785](https://github.com/cesarferreira/stax/issues/785))

### 🧪 Testing

- Cover every skills update --all harness ([#782](https://github.com/cesarferreira/stax/issues/782))

### ⚙️ Miscellaneous Tasks

- Move the toolchain to 1.98.0 everywhere ([#786](https://github.com/cesarferreira/stax/issues/786))
- Release
## [0.104.8] - 2026-08-19

### ⚡ Performance

- Replay temporary submit restacks in the object database ([#776](https://github.com/cesarferreira/stax/issues/776))

### ⚙️ Miscellaneous Tasks

- Release
## [0.104.7] - 2026-08-18

### 🐛 Bug Fixes

- Parse commented skill versions ([#772](https://github.com/cesarferreira/stax/issues/772))
- Reject non-positive standup hours ([#770](https://github.com/cesarferreira/stax/issues/770))
- Stop submit stalling silently on temporary restacks ([#775](https://github.com/cesarferreira/stax/issues/775))

### ⚙️ Miscellaneous Tasks

- Release
## [0.104.6] - 2026-08-14

### 🐛 Bug Fixes

- Stop the Windows CI check-runs mock from losing responses ([#769](https://github.com/cesarferreira/stax/issues/769))

### 💼 Other

- Bump version
- Bump version

### ⚙️ Miscellaneous Tasks

- Release
## [0.104.4] - 2026-08-14

### ⚙️ Miscellaneous Tasks

- Release
## [0.104.3] - 2026-08-14

### 💼 Other

- --skill feature
- Fix standup forge mock timestamps so they stay within --hours window.

### 🧪 Testing

- Cover single-quoted skill versions ([#767](https://github.com/cesarferreira/stax/issues/767))

### ⚙️ Miscellaneous Tasks

- Release
- Release
## [0.104.1] - 2026-08-10

### 🚀 Features

- Add stax watch --iterations to bound the refresh loop ([#748](https://github.com/cesarferreira/stax/issues/748))

### 🐛 Bug Fixes

- Remove the last if_same_then_else site and enforce the lint ([#750](https://github.com/cesarferreira/stax/issues/750))
- Surface the token-permissions hint on pr list and issue list ([#751](https://github.com/cesarferreira/stax/issues/751))
- Stop stax ci and stax ready reporting "no CI" when the API call failed ([#754](https://github.com/cesarferreira/stax/issues/754))
- Enrich authenticated-user lookup errors ([#760](https://github.com/cesarferreira/stax/issues/760))

### 📚 Documentation

- Document refresh --all-stacks workflow ([#753](https://github.com/cesarferreira/stax/issues/753))

### 🧪 Testing

- Cover mutually-exclusive flag validation across 8 commands ([#743](https://github.com/cesarferreira/stax/issues/743))
- Cover dirty-working-tree and main-worktree guard rails ([#744](https://github.com/cesarferreira/stax/issues/744))
- Cover GitHub API failure modes (403, 404, 409, unreachable host) ([#745](https://github.com/cesarferreira/stax/issues/745))
- Cover stax prev, tmux popup guard, and watch interval selection ([#746](https://github.com/cesarferreira/stax/issues/746))
- Cover Transaction rollback-on-drop and the unexercised tx API ([#747](https://github.com/cesarferreira/stax/issues/747))
- Make the CLI-unreachable guards reachable instead of deleting them ([#752](https://github.com/cesarferreira/stax/issues/752))
- Add standup output contracts ([#742](https://github.com/cesarferreira/stax/issues/742))
- Cover branch track --all-prs import workflow ([#759](https://github.com/cesarferreira/stax/issues/759))
- Cover refresh --all-stacks conflict recovery ([#758](https://github.com/cesarferreira/stax/issues/758))

### ⚙️ Miscellaneous Tasks

- Close the gaps in forge API call accounting ([#755](https://github.com/cesarferreira/stax/issues/755))
- Release
- Release
## [0.103.1] - 2026-08-09

### 🐛 Bug Fixes

- Preserve stacked PR merged state ([#739](https://github.com/cesarferreira/stax/issues/739))

### 🧪 Testing

- Cover refresh --all-stacks submission ([#740](https://github.com/cesarferreira/stax/issues/740))

### ⚙️ Miscellaneous Tasks

- Release
## [0.103.0] - 2026-08-05

### 🚀 Features

- *(refresh)* Add --all-stacks to refresh every stack in one pass ([#730](https://github.com/cesarferreira/stax/issues/730))

### 🧪 Testing

- Lock down sync dry-run no-fetch guarantee ([#732](https://github.com/cesarferreira/stax/issues/732))

### ⚙️ Miscellaneous Tasks

- Release
## [0.102.2] - 2026-07-31

### 🐛 Bug Fixes

- *(restack)* Drop become-empty commits instead of erroring ([#728](https://github.com/cesarferreira/stax/issues/728))

### ⚙️ Miscellaneous Tasks

- Release
## [0.102.1] - 2026-07-31

### 💼 Other

- Let setup and skills update target selected agent harnesses only. ([#727](https://github.com/cesarferreira/stax/issues/727))

### ⚙️ Miscellaneous Tasks

- Release
## [0.102.0] - 2026-07-30

### 🚀 Features

- *(sync)* Warn on leaked auto-stash, stale stack fallback, and show deleted tip SHAs ([#714](https://github.com/cesarferreira/stax/issues/714))
- *(sync)* Make sync undoable and add GitRepo::refresh() ([#715](https://github.com/cesarferreira/stax/issues/715))
- *(sync)* Add --dry-run/--plan preview to stax sync ([#716](https://github.com/cesarferreira/stax/issues/716))
- *(sync)* Add --json machine-readable output ([#717](https://github.com/cesarferreira/stax/issues/717))
- *(sync)* Add --stash/--no-stash, actionable dirty-tree error, deprecate --prune ([#718](https://github.com/cesarferreira/stax/issues/718))
- *(sync)* Show one interactive Sync plan before trunk update and deletions ([#719](https://github.com/cesarferreira/stax/issues/719))

### 🐛 Bug Fixes

- *(track)* Stop --all-prs flattening stacked PRs onto trunk ([#721](https://github.com/cesarferreira/stax/issues/721))
- *(sync)* Don't prompt when the only change is a trunk fast-forward ([#723](https://github.com/cesarferreira/stax/issues/723))
- *(track)* Set upstream on branches fetched by --all-prs ([#724](https://github.com/cesarferreira/stax/issues/724))

### 💼 Other

- Improve --default-config ([#722](https://github.com/cesarferreira/stax/issues/722))
- Reuse sync plan merged detection after trunk update ([#725](https://github.com/cesarferreira/stax/issues/725))

### 🚜 Refactor

- *(sync)* Extract SyncContext and split run() into phase methods ([#711](https://github.com/cesarferreira/stax/issues/711))
- *(sync)* Dedupe trunk fast-forward ladders into one helper ([#712](https://github.com/cesarferreira/stax/issues/712))
- *(sync)* Dedupe merged and upstream-gone cleanup pipelines ([#713](https://github.com/cesarferreira/stax/issues/713))

### ⚙️ Miscellaneous Tasks

- Release
## [0.101.1] - 2026-07-30

### 🚀 Features

- Support GitLab stack merges ([#701](https://github.com/cesarferreira/stax/issues/701))

### 🐛 Bug Fixes

- *(sync)* Detect squash-merged branches on first rs ([#702](https://github.com/cesarferreira/stax/issues/702))
- Preserve stacked PR merged state ([#699](https://github.com/cesarferreira/stax/issues/699))
- *(test)* Make native tests resilient to PATH clobbering ([#710](https://github.com/cesarferreira/stax/issues/710))

### ⚙️ Miscellaneous Tasks

- Release
## [0.101.0] - 2026-07-28

### 🚀 Features

- *(ready)* Make `st ready` the `st ci -1 -w` oneline watch view over all tracked branches ([#694](https://github.com/cesarferreira/stax/issues/694))

### 🐛 Bug Fixes

- *(sync)* Skip push-delete for merged branches already gone from remote ([#691](https://github.com/cesarferreira/stax/issues/691))
- *(create)* Honor -m message with explicit name; dedupe doubled user prefix ([#692](https://github.com/cesarferreira/stax/issues/692))
- *(cli)* Allow read-only commands during an active rebase ([#696](https://github.com/cesarferreira/stax/issues/696))
- *(ready)* Readable selection bg, live scope refresh, safe merge cleanup, draft/undraft shortcut ([#698](https://github.com/cesarferreira/stax/issues/698))

### 💼 Other

- Use ⎇ as the linked-worktree indicator in stack views ([#693](https://github.com/cesarferreira/stax/issues/693))
- Warn when a merged/closed-PR branch has unpushed commits ([#695](https://github.com/cesarferreira/stax/issues/695))

### ⚙️ Miscellaneous Tasks

- Release
## [0.100.0] - 2026-07-27

### 🚀 Features

- *(agents)* Support pi as an AI agent and skills install target ([#690](https://github.com/cesarferreira/stax/issues/690))

### ⚙️ Miscellaneous Tasks

- Release
## [0.99.0] - 2026-07-27

### 🚀 Features

- *(update)* Polish `st update` header with tree-glyph step rendering ([#688](https://github.com/cesarferreira/stax/issues/688))
- *(cli)* Make `refresh` the primary name for `st update` (kept as alias) + clarify cascade help ([#689](https://github.com/cesarferreira/stax/issues/689))

### 🐛 Bug Fixes

- *(merge)* Show what the merge is waiting for instead of 'Waiting for waiting' ([#687](https://github.com/cesarferreira/stax/issues/687))

### 💼 Other

- Updated skills

### ⚙️ Miscellaneous Tasks

- *(harness)* Add git-native stax-dev multi-agent pipeline ([#686](https://github.com/cesarferreira/stax/issues/686))
- Gitignore stax-dev harness run artifacts (_workspace, .pi-subagents)
- *(harness)* Set cross-model matrix for stax-dev agents (opus 5 for plan/review, composer-2.5 elsewhere)
- Release
## [0.98.2] - 2026-07-25

### 🚀 Features

- *(resolve)* Retry AI conflict resolution with feedback on invalid output ([#659](https://github.com/cesarferreira/stax/issues/659))
- *(resolve)* Retry AI conflict resolution with feedback on invalid output ([#683](https://github.com/cesarferreira/stax/issues/683))

### 💼 Other

- Add `st --default-config` flag to print default config.toml ([#684](https://github.com/cesarferreira/stax/issues/684))

### ⚙️ Miscellaneous Tasks

- *(harness)* Track stax-dev pipeline and use sonnet for implementer ([#685](https://github.com/cesarferreira/stax/issues/685))
- Release
## [0.98.1] - 2026-07-24

### 🚀 Features

- Add curl-install script for the macOS GUI ([#680](https://github.com/cesarferreira/stax/issues/680))

### 🐛 Bug Fixes

- *(restack)* Repair stale parent metadata after external rebase ([#682](https://github.com/cesarferreira/stax/issues/682))

### 💼 Other

- Add bug report issue template modeled on #679 ([#681](https://github.com/cesarferreira/stax/issues/681))

### ⚙️ Miscellaneous Tasks

- Release
## [0.98.0] - 2026-07-23

### 🚀 Features

- *(gui)* Persist window size ([#666](https://github.com/cesarferreira/stax/issues/666))
- Unstack native stacks by number ([#668](https://github.com/cesarferreira/stax/issues/668))
- Add --stack to draft and undraft commands ([#676](https://github.com/cesarferreira/stax/issues/676))

### 🐛 Bug Fixes

- Support gh-stack v0.0.8 authentication ([#667](https://github.com/cesarferreira/stax/issues/667))
- Handle append-only native stack updates ([#669](https://github.com/cesarferreira/stax/issues/669))

### ⚡ Performance

- Strip symbols from released binaries

### 🧪 Testing

- Cover parallel untracked worktree recovery ([#662](https://github.com/cesarferreira/stax/issues/662))

### ⚙️ Miscellaneous Tasks

- Split macOS GUI checks into fast PR and packaging jobs ([#677](https://github.com/cesarferreira/stax/issues/677))
- Drop main-branch GUI packaging job ([#678](https://github.com/cesarferreira/stax/issues/678))
- Release
## [0.97.1] - 2026-07-21

### ⚙️ Miscellaneous Tasks

- Release
## [0.97.0] - 2026-07-21

### 🚀 Features

- *(generate)* Refresh Claude models, add live Anthropic Models API fetch ([#655](https://github.com/cesarferreira/stax/issues/655))

### 🐛 Bug Fixes

- Describe native stack commands in help ([#639](https://github.com/cesarferreira/stax/issues/639))
- Preserve auth for gh-stack probes ([#648](https://github.com/cesarferreira/stax/issues/648))
- Diagnose missing gh-stack OAuth login ([#652](https://github.com/cesarferreira/stax/issues/652))
- Resolve all clippy warnings ([#658](https://github.com/cesarferreira/stax/issues/658))
- *(worktree)* Handle external relative roots ([#664](https://github.com/cesarferreira/stax/issues/664))
- *(ci)* Use live PR head for status ([#665](https://github.com/cesarferreira/stax/issues/665))
- Display quoted split-hunk paths correctly ([#663](https://github.com/cesarferreira/stax/issues/663))
- Exclude docs screenshots from published crate

### 💼 Other

- Revamped st ready

### 🚜 Refactor

- *(forge)* Introduce Forge trait seam and neutral model module ([#642](https://github.com/cesarferreira/stax/issues/642))
- *(merge)* Consolidate duplicated helpers across the merge family ([#643](https://github.com/cesarferreira/stax/issues/643))
- *(ci)* Fix the CI layer inversion ([#644](https://github.com/cesarferreira/stax/issues/644))
- *(submit)* Unify branch-selection into one canonical function ([#645](https://github.com/cesarferreira/stax/issues/645))
- *(git)* Unify git invocation inside the git module ([#646](https://github.com/cesarferreira/stax/issues/646))

### 🧪 Testing

- Tighten merged branch cleanup assertion ([#653](https://github.com/cesarferreira/stax/issues/653))
- Cover worktree hook semantics ([#661](https://github.com/cesarferreira/stax/issues/661))
- Validate documented CLI aliases and subcommands ([#657](https://github.com/cesarferreira/stax/issues/657))

### ⚙️ Miscellaneous Tasks

- Release
## [0.96.7] - 2026-07-16

### 🐛 Bug Fixes

- Serialize CI test config environment

### ⚙️ Miscellaneous Tasks

- Release
## [0.96.6] - 2026-07-16

### 🐛 Bug Fixes

- Abort restack when trunk diverges ([#633](https://github.com/cesarferreira/stax/issues/633))
- Ignore empty config directory override ([#637](https://github.com/cesarferreira/stax/issues/637))

### 💼 Other

- Keep linked worktrees during sync cleanup ([#638](https://github.com/cesarferreira/stax/issues/638))

### 📚 Documentation

- Scope test runs to changed tests during iteration ([#632](https://github.com/cesarferreira/stax/issues/632))

### ⚙️ Miscellaneous Tasks

- Pay down legacy clippy lint debt ([#634](https://github.com/cesarferreira/stax/issues/634))
- Release
## [0.96.5] - 2026-07-15

### 🐛 Bug Fixes

- Require notarized macOS app releases
- Ad-hoc sign macOS app releases

### ⚙️ Miscellaneous Tasks

- Release
## [0.96.4] - 2026-07-15

### 🧪 Testing

- Make diff failure assertion cross-platform

### ⚙️ Miscellaneous Tasks

- Release
## [0.96.3] - 2026-07-15

### 🐛 Bug Fixes

- Honor HOME for config directory

### ⚙️ Miscellaneous Tasks

- Release
## [0.96.2] - 2026-07-15

### 🧪 Testing

- Align PID lease checks with platform behavior

### ⚙️ Miscellaneous Tasks

- Release
## [0.96.1] - 2026-07-15

### 🐛 Bug Fixes

- Make cache timestamp tests Windows-safe

### ⚡ Performance

- Streamline Clippy workflow ([#630](https://github.com/cesarferreira/stax/issues/630))

### ⚙️ Miscellaneous Tasks

- Release
## [0.96.0] - 2026-07-15

### 🚀 Features

- *(gui)* Restore and switch projects ([#626](https://github.com/cesarferreira/stax/issues/626))

### 🐛 Bug Fixes

- Preserve promoted worktree after partial retirement ([#621](https://github.com/cesarferreira/stax/issues/621))
- Fixed st pr panic
- Clarify diverged trunk sync recovery ([#620](https://github.com/cesarferreira/stax/issues/620))
- Preserve st pr lookup errors ([#625](https://github.com/cesarferreira/stax/issues/625))

### 💼 Other

- Fix GUI screenshot link in docs ([#623](https://github.com/cesarferreira/stax/issues/623))
- Guard CI tests with explicit config dir and vendored OpenSSL for GUI
- Removed unnecessary files
- Fix worktree promotion for nested worktrees ([#629](https://github.com/cesarferreira/stax/issues/629))

### 📚 Documentation

- *(gui)* Add missing GUI screenshot to interface page ([#619](https://github.com/cesarferreira/stax/issues/619))

### 🧪 Testing

- Cover worktree promotion safety guards ([#609](https://github.com/cesarferreira/stax/issues/609))

### ⚙️ Miscellaneous Tasks

- Release
## [0.95.0] - 2026-07-13

### 🚀 Features

- Preview submits and generate completions ([#598](https://github.com/cesarferreira/stax/issues/598))
- Add stack review inbox and next navigation ([#599](https://github.com/cesarferreira/stax/issues/599))
- Parallelize stack checks and freeze branches ([#600](https://github.com/cesarferreira/stax/issues/600))
- Make sync summaries actionable ([#604](https://github.com/cesarferreira/stax/issues/604))
- Add GPUI desktop read-only cockpit ([#611](https://github.com/cesarferreira/stax/issues/611))
- Add GPUI everyday stack operations ([#612](https://github.com/cesarferreira/stax/issues/612))

### 🐛 Bug Fixes

- Make CLI runtime behavior consistent and non-blocking ([#596](https://github.com/cesarferreira/stax/issues/596))
- Explain forced native stack setup gaps ([#589](https://github.com/cesarferreira/stax/issues/589))
- Always show sync diff stats

### 💼 Other

- Make test and CI inputs reproducible ([#595](https://github.com/cesarferreira/stax/issues/595))
- Promote linked worktrees to the main checkout ([#605](https://github.com/cesarferreira/stax/issues/605))
- Regenerated cargo.lock

### 📚 Documentation

- Clarify native stack unlink limits ([#593](https://github.com/cesarferreira/stax/issues/593))
- Design the GPUI desktop app ([#607](https://github.com/cesarferreira/stax/issues/607))
- *(gui)* Design phase 3 parity ([#615](https://github.com/cesarferreira/stax/issues/615))
- *(gui)* Design phase 4 distribution ([#616](https://github.com/cesarferreira/stax/issues/616))

### ⚡ Performance

- Bound stack fan-out and add tracing ([#597](https://github.com/cesarferreira/stax/issues/597))
- *(test)* Reduce native macOS test overhead ([#606](https://github.com/cesarferreira/stax/issues/606))
- *(gui)* Reuse cached branch diffs instantly ([#617](https://github.com/cesarferreira/stax/issues/617))

### 🎨 Styling

- *(gui)* Adopt a Codex-inspired workspace ([#618](https://github.com/cesarferreira/stax/issues/618))

### ⚙️ Miscellaneous Tasks

- Release
## [0.94.0] - 2026-07-07

### 🚀 Features

- Native GitHub Stacked PR integration ([#565](https://github.com/cesarferreira/stax/issues/565))

### 🐛 Bug Fixes

- Render forked stack siblings at equal depth in Stack Links ([#587](https://github.com/cesarferreira/stax/issues/587))
## [0.93.1] - 2026-07-07

### 🐛 Bug Fixes

- Persist TUI pane visibility ([#585](https://github.com/cesarferreira/stax/issues/585))

### 🚜 Refactor

- Remove tracked file count helper ([#581](https://github.com/cesarferreira/stax/issues/581))
## [0.93.0] - 2026-07-06

### 🚀 Features

- *(worktree)* Auto-seed dependencies into new worktrees ([#570](https://github.com/cesarferreira/stax/issues/570))

### 🐛 Bug Fixes

- Let GitHub mark downstack stack PRs merged ([#574](https://github.com/cesarferreira/stax/issues/574))
- Fail closed on release build failures ([#576](https://github.com/cesarferreira/stax/issues/576))
- Speed up native full-test path ([#578](https://github.com/cesarferreira/stax/issues/578))

### 💼 Other

- Add native GitHub Stacked PR integration ([#564](https://github.com/cesarferreira/stax/issues/564))
- Revert "Add native GitHub Stacked PR integration ([#564](https://github.com/cesarferreira/stax/issues/564))" ([#566](https://github.com/cesarferreira/stax/issues/566))
- Increase GitHub Pages deploy timeout to handle queued deployments ([#569](https://github.com/cesarferreira/stax/issues/569))
- Fix full stack temporary submit restacks ([#572](https://github.com/cesarferreira/stax/issues/572))

### 📚 Documentation

- Remove nonexistent task install path ([#575](https://github.com/cesarferreira/stax/issues/575))
- Document merge when-ready queue conflict ([#580](https://github.com/cesarferreira/stax/issues/580))
- Cover visible commands in reference ([#582](https://github.com/cesarferreira/stax/issues/582))

### 🧪 Testing

- Cover copy pr clipboard fallback ([#577](https://github.com/cesarferreira/stax/issues/577))
## [0.92.0] - 2026-07-02

### 🐛 Bug Fixes

- Keep skills.md version marker in sync and clarify update output ([#561](https://github.com/cesarferreira/stax/issues/561))
- Add TUI pane visibility toggles ([#555](https://github.com/cesarferreira/stax/issues/555))
- Don't flag empty never-pushed branches as merged ([#562](https://github.com/cesarferreira/stax/issues/562))
## [0.91.2] - 2026-07-02

### 🐛 Bug Fixes

- Reset local trunk to remote before post-merge sync to avoid diverged warning
- Guard trunk reset against wrong-branch and push-failure edge cases

### 💼 Other

- Improve merge prompts and blocked PR feedback ([#556](https://github.com/cesarferreira/stax/issues/556))
- Streamline merge command output ([#557](https://github.com/cesarferreira/stax/issues/557))
## [0.91.1] - 2026-07-01

### 💼 Other

- Switch changelog and release notes to git-cliff ([#551](https://github.com/cesarferreira/stax/issues/551))
## [0.91.0] - 2026-06-29

### 💼 Other

- Fix scoped submit PR default ranges ([#544](https://github.com/cesarferreira/stax/issues/544))
- Fix get sync for existing local branches ([#546](https://github.com/cesarferreira/stax/issues/546))

### 📚 Documentation

- Add issue list to skills ([#548](https://github.com/cesarferreira/stax/issues/548))
## [0.89.0] - 2026-06-27

### 💼 Other

- Allow scoped submit with temporary restack ([#541](https://github.com/cesarferreira/stax/issues/541))

### 🧪 Testing

- Cover copy fallback without clipboard ([#538](https://github.com/cesarferreira/stax/issues/538))
## [0.88.0] - 2026-06-24

### 🐛 Bug Fixes

- Mark absorbed stack PRs explicitly ([#513](https://github.com/cesarferreira/stax/issues/513))
- Show git push hook output on submit failure
- Show git push hook output on submit failure ([#518](https://github.com/cesarferreira/stax/issues/518))
- Reject zero merge polling interval ([#526](https://github.com/cesarferreira/stax/issues/526))
- Actionable non-interactive error for dirty wt rm ([#527](https://github.com/cesarferreira/stax/issues/527))
- Treat latest cancelled rollup check as CI failure ([#528](https://github.com/cesarferreira/stax/issues/528))
- Correct misleading branch fold --keep help text ([#525](https://github.com/cesarferreira/stax/issues/525))
- Require explicit --yes for quiet stack merges ([#529](https://github.com/cesarferreira/stax/issues/529))
- Print value when clipboard unavailable in copy command ([#532](https://github.com/cesarferreira/stax/issues/532))
- Detect squash-merged branches in sweep ([#524](https://github.com/cesarferreira/stax/issues/524))
- Protect upstream-gone branches with local-only commits in sync ([#533](https://github.com/cesarferreira/stax/issues/533))

### 💼 Other

- Revert "fix: show git push hook output on submit failure ([#518](https://github.com/cesarferreira/stax/issues/518))"
- Reapply "fix: show git push hook output on submit failure ([#518](https://github.com/cesarferreira/stax/issues/518))"

### 📚 Documentation

- Fix status alias reference ([#512](https://github.com/cesarferreira/stax/issues/512))
- Clarify sync --prune is a no-op ([#521](https://github.com/cesarferreira/stax/issues/521))
- Fix broken links in CONTRIBUTING and tmux page ([#522](https://github.com/cesarferreira/stax/issues/522))
- Document branch.stale_days and git.rerere config keys ([#523](https://github.com/cesarferreira/stax/issues/523))

### 🧪 Testing

- Use real trunk command in tests and assert success ([#530](https://github.com/cesarferreira/stax/issues/530))
## [0.87.2] - 2026-06-19

### 🐛 Bug Fixes

- Remove blocking git ls-files call and add progress spinner on worktree create
## [0.87.1] - 2026-06-17

### 🐛 Bug Fixes

- Align sweep cleanup with sync ([#506](https://github.com/cesarferreira/stax/issues/506))
- Respect pending PR rollup in ci watch ([#507](https://github.com/cesarferreira/stax/issues/507))
## [0.87.0] - 2026-06-16

### 🚀 Features

- Add stack fast-forward merge ([#502](https://github.com/cesarferreira/stax/issues/502))

### 🐛 Bug Fixes

- *(test)* Stabilize scripted TUI delays ([#499](https://github.com/cesarferreira/stax/issues/499))

### 💼 Other

- Treat st get branches as imported read-only bases ([#501](https://github.com/cesarferreira/stax/issues/501))
## [0.86.3] - 2026-06-13

### 💼 Other

- Apple container testing ([#495](https://github.com/cesarferreira/stax/issues/495))
- Revert "[codex] Disable Windows release builds ([#488](https://github.com/cesarferreira/stax/issues/488))" ([#497](https://github.com/cesarferreira/stax/issues/497))

### ⚡ Performance

- *(ci)* Use mold linker and test-container profile in Rust Tests ([#498](https://github.com/cesarferreira/stax/issues/498))
## [0.86.2] - 2026-06-10

### 💼 Other

- Update cargo lock ([#486](https://github.com/cesarferreira/stax/issues/486))
- Bump versions
- [codex] Disable Windows release builds ([#488](https://github.com/cesarferreira/stax/issues/488))

### ⚡ Performance

- *(build)* Cut test link time with line-tables-only debuginfo ([#489](https://github.com/cesarferreira/stax/issues/489))
- *(test)* Consolidate integration tests into a single binary ([#490](https://github.com/cesarferreira/stax/issues/490))

### ⚙️ Miscellaneous Tasks

- *(test)* Track latest stable Rust in the Docker test fast-path ([#491](https://github.com/cesarferreira/stax/issues/491))
## [0.86.1] - 2026-06-08

### 💼 Other

- Show remote indicator for pushed branches ([#477](https://github.com/cesarferreira/stax/issues/477))
## [0.86.0] - 2026-06-08

### 🐛 Bug Fixes

- Exclude current branch from sweep candidates ([#474](https://github.com/cesarferreira/stax/issues/474))

### 💼 Other

- [codex] fix sweep upstream-gone safety ([#476](https://github.com/cesarferreira/stax/issues/476))

### ⚙️ Miscellaneous Tasks

- Bump to Rust edition 2024 ([#470](https://github.com/cesarferreira/stax/issues/470))
## [0.85.1] - 2026-06-04

### 🐛 Bug Fixes

- *(github)* Resolved changes-requested reviews no longer block PRs (re-fix #376) ([#469](https://github.com/cesarferreira/stax/issues/469))
## [0.85.0] - 2026-06-04

### 🚀 Features

- Add stax sweep command for branch housekeeping ([#468](https://github.com/cesarferreira/stax/issues/468))

### 🐛 Bug Fixes

- Replace stale `stax shell-setup --install` hints with `stax setup` ([#465](https://github.com/cesarferreira/stax/issues/465))
- *(ready)* Treat no-review-required PRs as ready to merge ([#466](https://github.com/cesarferreira/stax/issues/466))
- *(tui)* Render Mergeable detail with human label ([#467](https://github.com/cesarferreira/stax/issues/467))

### 💼 Other

- Potential fix for code scanning alert no. 2: Workflow does not contain permissions ([#463](https://github.com/cesarferreira/stax/issues/463))
## [0.84.1] - 2026-06-03

### 💼 Other

- Configure Dependabot for Cargo and GitHub Actions
## [0.84.0] - 2026-06-02

### 💼 Other

- Add get command for remote branches ([#449](https://github.com/cesarferreira/stax/issues/449))
## [0.83.0] - 2026-06-02

### 🚀 Features

- Add PR readiness view ([#447](https://github.com/cesarferreira/stax/issues/447))

### 💼 Other

- Show PR approval status in watch oneline view ([#443](https://github.com/cesarferreira/stax/issues/443))
## [0.82.0] - 2026-05-28

### 🚀 Features

- Add doctor fix mode
- *(ci)* Add --oneline compact whole-stack view ([#440](https://github.com/cesarferreira/stax/issues/440))

### 🐛 Bug Fixes

- Search commits in changelog find ([#438](https://github.com/cesarferreira/stax/issues/438))

### 💼 Other

- Add codegraph
- Added cursor codegraph mdc

### 🚜 Refactor

- *(cli)* Split 2987-line cli.rs into focused submodules
## [0.81.2] - 2026-05-27

### 🐛 Bug Fixes

- Ensure update check cache is written before process exits
## [0.81.1] - 2026-05-27

### 🐛 Bug Fixes

- Skip full PR scan in read-only lookups, cloud icon means has PR
- Bound sync PR metadata refresh

### 💼 Other

- Recover existing PR on duplicate submit create ([#435](https://github.com/cesarferreira/stax/issues/435))
## [0.81.0] - 2026-05-27

### 💼 Other

- Reformat command code for consistency ([#427](https://github.com/cesarferreira/stax/issues/427))
- Make tmux branch display Unicode-safe and truncate trunk names ([#428](https://github.com/cesarferreira/stax/issues/428))
- Paginate open issues to avoid missing results on PR-heavy pages ([#429](https://github.com/cesarferreira/stax/issues/429))
- Always restack branches when moving to a new parent ([#434](https://github.com/cesarferreira/stax/issues/434))
## [0.80.0] - 2026-05-23

### 🚀 Features

- Support repo-local config ([#360](https://github.com/cesarferreira/stax/issues/360))

### 🐛 Bug Fixes

- Skip reparenting doomed merged branches ([#425](https://github.com/cesarferreira/stax/issues/425))
## [0.79.0] - 2026-05-21

### 🚀 Features

- *(config)* Add submit.single_stack option ([#421](https://github.com/cesarferreira/stax/issues/421))
## [0.78.2] - 2026-05-21

### 🐛 Bug Fixes

- Sync PR state and base from GitHub during sync ([#420](https://github.com/cesarferreira/stax/issues/420))
## [0.78.1] - 2026-05-20

### 💼 Other

- Fix stack link context per PR ([#422](https://github.com/cesarferreira/stax/issues/422))
## [0.78.0] - 2026-05-20

### 🐛 Bug Fixes

- Avoid duplicate fetch during update ([#419](https://github.com/cesarferreira/stax/issues/419))

### 📚 Documentation

- Remove stale just target references ([#418](https://github.com/cesarferreira/stax/issues/418))
## [0.77.0] - 2026-05-19

### 🐛 Bug Fixes

- Skip merged cleanup during update ([#415](https://github.com/cesarferreira/stax/issues/415))

### 💼 Other

- Guard create --below collisions and scoped stack links ([#413](https://github.com/cesarferreira/stax/issues/413))
- Removed unnessessary files
## [0.76.0] - 2026-05-19

### 🚀 Features

- Add release-aware changelog search ([#410](https://github.com/cesarferreira/stax/issues/410))
- Add create alias ([#414](https://github.com/cesarferreira/stax/issues/414))
## [0.75.0] - 2026-05-19

### 💼 Other

- Renamed refresh to update
## [0.74.2] - 2026-05-19

### 🐛 Bug Fixes

- Prevent PR body diff truncation from panicking on UTF-8 boundary ([#412](https://github.com/cesarferreira/stax/issues/412))
## [0.74.1] - 2026-05-17

### 🐛 Bug Fixes

- Fixed colors for tmux

### 💼 Other

- Update tmux
## [0.74.0] - 2026-05-16

### 🐛 Bug Fixes

- Verify remote draft state before undraft no-op ([#406](https://github.com/cesarferreira/stax/issues/406))

### 💼 Other

- Add PR body view and editing ([#407](https://github.com/cesarferreira/stax/issues/407))
## [0.73.0] - 2026-05-14

### 🐛 Bug Fixes

- Fail closed on review lookup errors ([#401](https://github.com/cesarferreira/stax/issues/401))
- Detect Windows cargo installs ([#397](https://github.com/cesarferreira/stax/issues/397))

### ⚡ Performance

- Reuse loaded stack for cascade navigation ([#398](https://github.com/cesarferreira/stax/issues/398))
- Parallelize status JSON line stats ([#399](https://github.com/cesarferreira/stax/issues/399))
- Attribute absorb files with one log walk ([#400](https://github.com/cesarferreira/stax/issues/400))
- Batch submit branch pushes ([#402](https://github.com/cesarferreira/stax/issues/402))
- Parallelize submit PR discovery ([#403](https://github.com/cesarferreira/stax/issues/403))

### 🧪 Testing

- Test fix
## [0.72.0] - 2026-05-14

### 💼 Other

- Add live stack watch view ([#391](https://github.com/cesarferreira/stax/issues/391))
- Add draft and undraft commands for tracked PRs ([#390](https://github.com/cesarferreira/stax/issues/390))
- Add tmux status bar and popup support ([#393](https://github.com/cesarferreira/stax/issues/393))
- Refresh PR draft state from GitHub during rs ([#394](https://github.com/cesarferreira/stax/issues/394))
- New screenshot

### ⚡ Performance

- *(ci)* Parallelize fetch_ci_statuses with join_all ([#395](https://github.com/cesarferreira/stax/issues/395))
## [0.71.1] - 2026-05-13

### 💼 Other

- Show pull request changes-requested status correctly ([#376](https://github.com/cesarferreira/stax/issues/376))
## [0.71.0] - 2026-05-12

### 💼 Other

- Add downstack-only merge scope ([#372](https://github.com/cesarferreira/stax/issues/372))
- Auto-stash dirty worktrees for create --below ([#374](https://github.com/cesarferreira/stax/issues/374))
## [0.69.2] - 2026-05-07

### 💼 Other

- Fix CI watch terminal-state handling ([#368](https://github.com/cesarferreira/stax/issues/368))
## [0.69.1] - 2026-05-07

### 💼 Other

- Fix worktree create for remote branches ([#362](https://github.com/cesarferreira/stax/issues/362))
## [0.69.0] - 2026-05-07

### 🐛 Bug Fixes

- *(ci)* Stop using end_offset_secs for ETA — it's polluted by main-branch builds

### 💼 Other

- Show checkout progress while switching branches ([#367](https://github.com/cesarferreira/stax/issues/367))
- Add regression coverage for restack provenance and trunk churn ([#363](https://github.com/cesarferreira/stax/issues/363))
- Warn before restack when provenance boundary drifts ([#364](https://github.com/cesarferreira/stax/issues/364))
- Warn before restack replays the wrong boundary ([#365](https://github.com/cesarferreira/stax/issues/365))
## [0.68.0] - 2026-05-05

### 🐛 Bug Fixes

- Use resolve_model guard in resolve command to prevent cross-agent model bleed

### 💼 Other

- Compact checkout divergence labels ([#357](https://github.com/cesarferreira/stax/issues/357))
- Optimize install
- Make checkout, restack, and sync faster ([#358](https://github.com/cesarferreira/stax/issues/358))
- Add AI generation hub and rename standup flag ([#359](https://github.com/cesarferreira/stax/issues/359))
## [0.67.1] - 2026-05-05

### 💼 Other

- Add GPT-5.5 model defaults ([#356](https://github.com/cesarferreira/stax/issues/356))
## [0.67.0] - 2026-05-05

### 🚀 Features

- *(ci)* Add watch completion alerts ([#354](https://github.com/cesarferreira/stax/issues/354))

### 💼 Other

- Cache TUI diffs across sessions ([#355](https://github.com/cesarferreira/stax/issues/355))
## [0.66.1] - 2026-05-01

### 🐛 Bug Fixes

- *(skills)* Compare against PKG_VERSION instead of stale upstream marker

### 📚 Documentation

- *(skills)* Drop per-agent install snippets from skill body
## [0.66.0] - 2026-05-01

### 💼 Other

- Track branches from the merge-base for safer restacks ([#352](https://github.com/cesarferreira/stax/issues/352))
## [0.65.1] - 2026-04-30

### 🐛 Bug Fixes

- Keep TUI responsive while loading branch data ([#351](https://github.com/cesarferreira/stax/issues/351))
## [0.65.0] - 2026-04-30

### 💼 Other

- Standup improvements ([#347](https://github.com/cesarferreira/stax/issues/347))
- Fix cli upgrade for cargo-binstall installs ([#346](https://github.com/cesarferreira/stax/issues/346))
- Stack health ([#349](https://github.com/cesarferreira/stax/issues/349))
- Add AI-assisted branch creation and PR drafting ([#350](https://github.com/cesarferreira/stax/issues/350))

### 🧪 Testing

- *(refresh)* Cover squash-merged parent restack ([#348](https://github.com/cesarferreira/stax/issues/348))
## [0.64.0] - 2026-04-29

### 💼 Other

- Align TUI stack tree with ls colors and BCO selection
## [0.63.0] - 2026-04-29

### 💼 Other

- Style checkout picker rows with active background ([#345](https://github.com/cesarferreira/stax/issues/345))
## [0.62.1] - 2026-04-28

### 💼 Other

- Handle squash-merged parents during restack
## [0.62.0] - 2026-04-28

### 🚀 Features

- *(fold)* Match `gt fold` semantics — preserve commits, reparent descendants, fix `--keep` ([#344](https://github.com/cesarferreira/stax/issues/344))
## [0.61.0] - 2026-04-28

### 💼 Other

- Unify stack lane colors across ls and checkout
- White
- Bco colors
## [0.60.0] - 2026-04-28

### 🐛 Bug Fixes

- *(status)* Avoid slow ls git scans ([#342](https://github.com/cesarferreira/stax/issues/342))
## [0.59.0] - 2026-04-27

### 🚀 Features

- *(submit)* Add --no-verify for push hooks ([#340](https://github.com/cesarferreira/stax/issues/340))

### ⚡ Performance

- *(restack)* Eliminate O(N) git work per branch ([#341](https://github.com/cesarferreira/stax/issues/341))
## [0.58.0] - 2026-04-26

### 🚀 Features

- *(create)* Add --no-verify flag ([#337](https://github.com/cesarferreira/stax/issues/337))

### 🐛 Bug Fixes

- *(create)* Make --from and --below commits interruption-safe ([#339](https://github.com/cesarferreira/stax/issues/339))
## [0.57.0] - 2026-04-25

### 🚀 Features

- *(refresh)* Support non-interactive submit ([#327](https://github.com/cesarferreira/stax/issues/327))
- *(create)* Add --below placement ([#333](https://github.com/cesarferreira/stax/issues/333))

### 🐛 Bug Fixes

- *(merge-when-ready)* Preserve remaining stack chain on rebase ([#311](https://github.com/cesarferreira/stax/issues/311)) ([#318](https://github.com/cesarferreira/stax/issues/318))

### 💼 Other

- Fix redundant merge PR base retargets ([#329](https://github.com/cesarferreira/stax/issues/329))

### 🧪 Testing

- *(refresh)* Cover auto-stash-pop linked worktree flow ([#326](https://github.com/cesarferreira/stax/issues/326))
- *(staging)* Automate interactive menu paths ([#328](https://github.com/cesarferreira/stax/issues/328))

### ⚙️ Miscellaneous Tasks

- Stop tracking Python bytecode from release prep ([#321](https://github.com/cesarferreira/stax/issues/321))
## [0.56.0] - 2026-04-21

### 🐛 Bug Fixes

- *(merge)* Push remaining branches before retargeting PR base ([#312](https://github.com/cesarferreira/stax/issues/312)) ([#317](https://github.com/cesarferreira/stax/issues/317))
- Fix release script

### 💼 Other

- Cesar/rewrite readme ([#313](https://github.com/cesarferreira/stax/issues/313))
- Add refresh command for sync/restack/submit flow ([#314](https://github.com/cesarferreira/stax/issues/314))
- [codex] Add verbose refresh/restack timing diagnostics ([#320](https://github.com/cesarferreira/stax/issues/320))

### 📚 Documentation

- Rewrite all user-facing docs with consistent, tighter structure ([#319](https://github.com/cesarferreira/stax/issues/319))
## [0.55.0] - 2026-04-20

### 🚀 Features

- *(modify,create)* Graphite-style menu when no files staged ([#310](https://github.com/cesarferreira/stax/issues/310))

### 🐛 Bug Fixes

- *(submit)* Surface git fetch errors instead of silent --force-with-lease against stale refs ([#307](https://github.com/cesarferreira/stax/issues/307))
## [0.54.0] - 2026-04-20

### 🐛 Bug Fixes

- *(tui)* Sort move picker candidates to match CLI picker ([#304](https://github.com/cesarferreira/stax/issues/304))
- *(merge)* Surface GitHub API details and wait for push to propagate ([#305](https://github.com/cesarferreira/stax/issues/305))

### 💼 Other

- Add install-aware st cli upgrade ([#301](https://github.com/cesarferreira/stax/issues/301))
- Added average to CI
- Improving CI
- Tiny cleanup
## [0.53.0] - 2026-04-17

### 🚀 Features

- *(tui)* Render move picker candidates with tree connectors ([#298](https://github.com/cesarferreira/stax/issues/298))
## [0.52.0] - 2026-04-16

### 💼 Other

- Improve st setup onboarding flow ([#296](https://github.com/cesarferreira/stax/issues/296))
## [0.51.0] - 2026-04-16

### 🚀 Features

- Auto-enable git rerere and rename shell-setup to setup
- Add atomic pushes to prevent partial push failures
- Enable checkout by PR number with --pr flag
- Auto-rebase children when parent is squash-merged
- Add standardized exit codes infrastructure
- Show live CI progress in TUI
- Add `st move`/`mv` alias and TUI move picker (gt move parity) ([#295](https://github.com/cesarferreira/stax/issues/295))

### 🐛 Bug Fixes

- Make st setup install by default
- Update shell_setup tests for new install-by-default behavior
- Run TUI CI loader inside tokio runtime ([#290](https://github.com/cesarferreira/stax/issues/290))
- *(create)* Run commit before creating branch so interrupts leave no orphan ([#292](https://github.com/cesarferreira/stax/issues/292))

### 💼 Other

- Initial plan
- Skills update command

### 🚜 Refactor

- Remove shell-setup alias, use 'st setup' only

### 📚 Documentation

- Add exit code documentation and usage guide
- Remove deprecated st submit --force from command reference
## [0.50.2] - 2026-04-14

### 🐛 Bug Fixes

- *(split)* Hard-fail `--file` on multi-commit branches ([#281](https://github.com/cesarferreira/stax/issues/281))

### 🚜 Refactor

- Model rebase safety as command policy

### ⚙️ Miscellaneous Tasks

- *(split)* Address self-review -- fail faster, reuse test helpers
## [0.50.0] - 2026-04-14

### 🐛 Bug Fixes

- Conflict handling exit code, rebase guard, resume loop, and auth error messages

### 💼 Other

- Updated changelog
## [0.49.0] - 2026-04-12

### 🚀 Features

- *(makefile)* Add parameterized release target for cargo-release
- *(release)* Add CHANGELOG.md with automated updates
- *(edit)* Add `st edit` command for interactive commit editing
- *(doctor)* Add checks for diverged trunk, git config, stale PR metadata
- *(restack)* Show conflict position indicator in stack
- *(ux)* Add post-operation next-step hints
- *(submit)* Add --squash flag and document roborev integration
- *(create)* Add --insert flag for mid-stack branch insertion
- *(absorb)* Add `st absorb` command for automatic change distribution
- *(upstack)* Add `st upstack onto` for mass reparent with descendants
- *(tui)* Add ConfirmForceDelete mode and RemovalUpdate enum
- *(tui)* Add removal operation state fields to WorktreeApp
- *(tui)* Implement removal operation methods
- *(tui)* Implement removal progress handling
- *(tui)* Update UI for two-stage confirmation and removal progress
- *(tui)* Add force delete key handling
- *(submit)* Add --publish/--draft toggle for existing PRs
- *(submit)* Auto-update PR title from commit message
- *(submit)* Gate PR title auto-update behind --update-title flag
- *(lane)* Add --yolo and --agent-arg flags to st lane and st wt create
- *(split)* Add --file flag for pathspec-based splitting

### 🐛 Bug Fixes

- *(changelog)* Update release dates with actual dates from git tags
- *(push)* Use --force-with-lease instead of -f for all force pushes
- *(sync)* Warn on metadata deletion failures instead of silently ignoring
- *(sync)* Only count metadata cleanup when it succeeds
- *(sync)* Add ancestor check before trunk hard-reset
- *(create)* Rollback branch when commit fails during `st create -m`
- *(create)* Rollback on metadata and git spawn failures
- *(doctor)* Count diverged trunk and stale metadata
- *(ux)* Surface config load failures in modify hints
- *(restack)* Hold auto-stashes until restack finishes
- *(merge-queue)* Rollback PR base on enqueue failure
- *(absorb)* Cover and clean up non-dry-run flow
- Persist reparent metadata only after successful restack
- *(submit)* Update PR titles even on no-op submits
- *(test)* Disambiguate PATCH requests in submit body-mode tests
- *(split)* Rollback file splits and cover the flow
- *(sync)* Reparent tracked children before delete-upstream-gone
- Fix release script
- Fix release script

### 💼 Other

- Updated docs and skills
- Add design spec for worktree removal UX improvements
- Add implementation plan for worktree removal UX improvements

### 🚜 Refactor

- *(push)* Clarify --force-with-lease semantics
- *(sync)* Clarify diverged trunk guidance
- *(edit)* Address review findings
- *(edit)* Clarify non-interactive limits and child restacks
- *(create)* Address review findings in rollback fix
- *(restack)* Use literal conflict markers
- *(restack)* Harden stash restoration and normalize paths consistently
- *(absorb)* Address review findings
- *(upstack-onto)* Fix rebase, guard edges, improve tests
- *(tui)* Remove PendingCommand::Remove variant
- *(submit)* Skip no-op draft toggles
- *(lane-yolo)* Address review -- opencode, tmux re-attach, cleanup
- *(split)* Deduplicate rollback with try_or_rollback macro
- *(sync)* Address review -- extract helper, skip doomed ancestors
- *(sync)* Finish dedup -- merged-branch path now uses shared helper

### 📚 Documentation

- Add st edit to command reference and compatibility matrix
- Add --insert flag to command reference and compatibility matrix
- Add st absorb to command reference and compatibility matrix
- *(agent-worktrees)* Add VS Code / Cursor integration recipe
- *(vscode)* Address review -- add post_go, drop post_create framing, caveats
- Add --publish/--draft flags to command reference
- Add st split --file to command reference and compatibility matrix

### 🧪 Testing

- *(create)* Cover trunk insert reparenting

### ⚙️ Miscellaneous Tasks

- Opt into Node.js 24 for GitHub Actions
- Format code and fix clippy warnings
## [0.46.0] - 2026-04-10

### 🚀 Features

- *(cli)* Add stack command group with sr and ss aliases ([#230](https://github.com/cesarferreira/stax/issues/230))
- *(merge)* Add --queue flag for GitHub merge queue and GitLab merge train support ([#236](https://github.com/cesarferreira/stax/issues/236))
- *(modify)* Add `--restack` flag to auto-restack after modify ([#237](https://github.com/cesarferreira/stax/issues/237))

### 🐛 Bug Fixes

- *(split)* Scrolling + patch application in hunk split TUI ([#234](https://github.com/cesarferreira/stax/issues/234))
- *(merge)* Retarget dependent PR after merge, not before ([#238](https://github.com/cesarferreira/stax/issues/238))
- *(pr,comments,copy)* Fall back to forge lookup when PR metadata is missing ([#239](https://github.com/cesarferreira/stax/issues/239))

### 📚 Documentation

- Collapse non-macOS install instructions in README
## [0.45.0] - 2026-04-07

### 🐛 Bug Fixes

- *(sync)* Ignore closed unmerged PRs during cleanup ([#207](https://github.com/cesarferreira/stax/issues/207))
- Use full markdown links for stack comments on GitLab and Gitea ([#226](https://github.com/cesarferreira/stax/issues/226))
- *(sync)* Force dirty linked worktree cleanup ([#227](https://github.com/cesarferreira/stax/issues/227))
- *(sync)* Honor dirty worktree confirmation ([#229](https://github.com/cesarferreira/stax/issues/229))
## [0.44.2] - 2026-04-07

### 🐛 Bug Fixes

- Handle tmux no-server state for lanes ([#223](https://github.com/cesarferreira/stax/issues/223))
- Don't exec switch-client inside tmux, preserving user's shell on detach ([#224](https://github.com/cesarferreira/stax/issues/224))
- Fix merge
## [0.44.1] - 2026-04-07

### 🚀 Features

- *(create)* Prompt to stage files when nothing is staged ([#211](https://github.com/cesarferreira/stax/issues/211))

### 🐛 Bug Fixes

- Generate --pr-body parity with submit for PR template selection ([#220](https://github.com/cesarferreira/stax/issues/220))
- Fix dirty check
- Fixed broken tests
## [0.44.0] - 2026-04-05

### 🚀 Features

- Per-feature AI agent+model config with first-use UX ([#215](https://github.com/cesarferreira/stax/issues/215))
## [0.43.0] - 2026-04-05

### 🐛 Bug Fixes

- *(ci)* Don't block releases on Windows test failures ([#217](https://github.com/cesarferreira/stax/issues/217))

### 💼 Other

- Add lane branch submit tests ([#218](https://github.com/cesarferreira/stax/issues/218))

### 📚 Documentation

- Add Linux arm64 prebuilt install instructions ([#216](https://github.com/cesarferreira/stax/issues/216))
- Expand st lane guide ([#214](https://github.com/cesarferreira/stax/issues/214))
## [0.42.2] - 2026-04-04

### 💼 Other

- Fix Windows release workflow by adding nextest installation fallback
## [0.42.1] - 2026-04-04

### 💼 Other

- Fix Windows build by increasing stack size to 8MB ([#209](https://github.com/cesarferreira/stax/issues/209))
- Document OpenSSL prerequisites for building from source
## [0.42.0] - 2026-04-04

### 🚀 Features

- Add st lane workflow for AI worktrees ([#203](https://github.com/cesarferreira/stax/issues/203))

### 🐛 Bug Fixes

- Enable vendored-openssl feature for CI cross-compilation ([#202](https://github.com/cesarferreira/stax/issues/202))

### 💼 Other

- Ignore configured model for worktree agent launches ([#204](https://github.com/cesarferreira/stax/issues/204))
- Sync can delete safe linked worktrees ([#205](https://github.com/cesarferreira/stax/issues/205))
- Fix st lane picker under shell integration ([#206](https://github.com/cesarferreira/stax/issues/206))
- Improve lane picker labels and colors
## [0.41.0] - 2026-04-03

### 💼 Other

- Add sync footer stats ([#196](https://github.com/cesarferreira/stax/issues/196))
- Improve worktree labels and dashboard contrast ([#197](https://github.com/cesarferreira/stax/issues/197))
- Colorized sync
- Locked bins debug
- Removed openssl
- Faster compilation ([#199](https://github.com/cesarferreira/stax/issues/199))
## [0.40.0] - 2026-04-02

### 🚀 Features

- Add --no-verify flag to stax modify ([#195](https://github.com/cesarferreira/stax/issues/195))

### 🐛 Bug Fixes

- Fix worktree routing ([#190](https://github.com/cesarferreira/stax/issues/190))
- Doctor command checks correct forge token instead of always GitHub ([#193](https://github.com/cesarferreira/stax/issues/193))

### 💼 Other

- Route checkout through shell integration for worktree cd ([#191](https://github.com/cesarferreira/stax/issues/191))
## [0.39.0] - 2026-04-01

### 💼 Other

- Fix binstall release packaging ([#185](https://github.com/cesarferreira/stax/issues/185))
- Reorganize worktree docs ([#186](https://github.com/cesarferreira/stax/issues/186))
- Fix zsh shell wrapper PATH lookup ([#187](https://github.com/cesarferreira/stax/issues/187))
- Limit shell integration to worktree flows ([#189](https://github.com/cesarferreira/stax/issues/189))
- Speed up worktree dashboard startup ([#188](https://github.com/cesarferreira/stax/issues/188))
## [0.38.1] - 2026-03-31

### 🐛 Bug Fixes

- Fix windows error
## [0.38.0] - 2026-03-31

### 🚀 Features

- *(split)* Add hunk-based branch splitting (`stax split --hunk`) ([#165](https://github.com/cesarferreira/stax/issues/165))
- *(remote)* Add explicit `forge` config to override auto-detection ([#176](https://github.com/cesarferreira/stax/issues/176))
- *(modify)* Respect staged files ([#171](https://github.com/cesarferreira/stax/issues/171))
- *(worktree)* Add cleanup command with dry-run ([#179](https://github.com/cesarferreira/stax/issues/179))
- *(forge)* Make `pr list` and `issue list` forge-aware ([#180](https://github.com/cesarferreira/stax/issues/180))
- *(forge)* Make `branch track --all-prs` forge-aware ([#181](https://github.com/cesarferreira/stax/issues/181))
- *(forge)* Make `standup` remote activity forge-aware ([#184](https://github.com/cesarferreira/stax/issues/184))

### 🐛 Bug Fixes

- *(pr-template)* Discover root-level PULL_REQUEST_TEMPLATE.md ([#158](https://github.com/cesarferreira/stax/issues/158))
- *(shell-setup)* Parse Fish shell output by newlines only ([#159](https://github.com/cesarferreira/stax/issues/159))
- Fix doctor auth: surface GitLab/Gitea alongside GitHub ([#162](https://github.com/cesarferreira/stax/issues/162))
- Fix open: warn when browser launcher fails ([#163](https://github.com/cesarferreira/stax/issues/163))
- *(github)* Over-fetch issues list to offset PR pollution ([#161](https://github.com/cesarferreira/stax/issues/161))
- *(remote)* Strip ssh:// port from host for HTTPS/API derivation ([#160](https://github.com/cesarferreira/stax/issues/160))
- *(split-hunk)* E2e tests, docs, and bug fixes for hunk splitting ([#174](https://github.com/cesarferreira/stax/issues/174))

### 💼 Other

- Fix worktree checkout routing in interactive selector
- Remove warnings
- Fix shell-setup drift from inline wrappers ([#178](https://github.com/cesarferreira/stax/issues/178))
- Fix saved token reuse for GitLab and Gitea ([#177](https://github.com/cesarferreira/stax/issues/177))
- Fix zsh shell wrapper lookup ([#182](https://github.com/cesarferreira/stax/issues/182))
- Refresh installed shell snippets after upgrades

### 📚 Documentation

- Surface standout README features ([#166](https://github.com/cesarferreira/stax/issues/166))

### ⚙️ Miscellaneous Tasks

- *(release)* Build aarch64-unknown-linux-gnu on ubuntu-24.04-arm ([#164](https://github.com/cesarferreira/stax/issues/164))
## [0.37.0] - 2026-03-26

### 🐛 Bug Fixes

- Fixed tui on large repos
## [0.36.0] - 2026-03-26

### 🚀 Features

- *(merge)* Add --remote for API-only stack merge on GitHub ([#153](https://github.com/cesarferreira/stax/issues/153))

### 🐛 Bug Fixes

- Guard stax modify on fresh branches ([#146](https://github.com/cesarferreira/stax/issues/146))
- Preflight dashboard input reader ([#148](https://github.com/cesarferreira/stax/issues/148))
- Make worktree cleanup hints runnable ([#156](https://github.com/cesarferreira/stax/issues/156))

### 💼 Other

- Faster rs ([#142](https://github.com/cesarferreira/stax/issues/142))
- Faster submit ([#143](https://github.com/cesarferreira/stax/issues/143))
- Route checkout to linked worktrees ([#155](https://github.com/cesarferreira/stax/issues/155))
- Refine the main TUI layout ([#154](https://github.com/cesarferreira/stax/issues/154))
- Fix worktree cleanup recovery flow ([#157](https://github.com/cesarferreira/stax/issues/157))

### 📚 Documentation

- Add benchmark speed comparisons ([#149](https://github.com/cesarferreira/stax/issues/149))

### ⚙️ Miscellaneous Tasks

- Simplify PR template ([#145](https://github.com/cesarferreira/stax/issues/145))
- Run Windows tests only on release ([#147](https://github.com/cesarferreira/stax/issues/147))
## [0.35.0] - 2026-03-25

### 🚀 Features

- Windows support ([#119](https://github.com/cesarferreira/stax/issues/119))
- Add GitLab forge implementation (2/3) ([#133](https://github.com/cesarferreira/stax/issues/133))
- Add Gitea forge implementation (3/3) ([#134](https://github.com/cesarferreira/stax/issues/134))

### 🐛 Bug Fixes

- Not being able to delete branch ([#126](https://github.com/cesarferreira/stax/issues/126))

### 💼 Other

- Faster sync ([#139](https://github.com/cesarferreira/stax/issues/139))

### 🚜 Refactor

- Introduce ForgeClient abstraction (1/3) ([#132](https://github.com/cesarferreira/stax/issues/132))
## [0.34.0] - 2026-03-23

### 🐛 Bug Fixes

- Fix reparent ([#136](https://github.com/cesarferreira/stax/issues/136))

### 💼 Other

- Bump node ci
- Set trunk
## [0.33.0] - 2026-03-22

### 🚀 Features

- Add restack --stop-here ([#124](https://github.com/cesarferreira/stax/issues/124))
- Add restack --stop-here

### 🐛 Bug Fixes

- Resume the rest of the stack from stax continue ([#123](https://github.com/cesarferreira/stax/issues/123))
- Restack causing slow cleanup of all repo merged branches ([#127](https://github.com/cesarferreira/stax/issues/127))
- Deduplicate check runs before evaluating CI status ([#128](https://github.com/cesarferreira/stax/issues/128))
- Harden log tree traversal against cycles ([#112](https://github.com/cesarferreira/stax/issues/112))
- Fix changelog alignment
- Sync --restack now restacks the entire stack, not just the first stale branch ([#118](https://github.com/cesarferreira/stax/issues/118))
- Prevent ghost commits when reparenting after squash-merge ([#120](https://github.com/cesarferreira/stax/issues/120))

### 💼 Other

- Show linked worktree branch removal hints
- Fix TUI input mode swallowing shortcut letters ([#43](https://github.com/cesarferreira/stax/issues/43))
- New ci settings ([#129](https://github.com/cesarferreira/stax/issues/129))
- Enhancements ([#130](https://github.com/cesarferreira/stax/issues/130))
- Bump libs ([#131](https://github.com/cesarferreira/stax/issues/131))
- Updated readme
- Updated readme
- Updated readme

### ⚡ Performance

- Cache remote branch refs during checkout/sync scans ([#121](https://github.com/cesarferreira/stax/issues/121))

### ⚙️ Miscellaneous Tasks

- Remove lint job from CI workflow
## [0.32.0] - 2026-03-18

### 🐛 Bug Fixes

- Fix

### 💼 Other

- Report sync checkout failures from linked worktrees
- Works?
## [0.31.0] - 2026-03-17

### 🐛 Bug Fixes

- Fix shell setup
- Fix shell setup ([#115](https://github.com/cesarferreira/stax/issues/115))

### 💼 Other

- Worktrees enhanced ([#114](https://github.com/cesarferreira/stax/issues/114))
- Fix shell integration instructions
- Pr list and issue list
## [0.30.0] - 2026-03-13

### 🚀 Features

- Auto-resolve changelog from latest tag with --tag-prefix support

### 💼 Other

- Improvements in --restack
- Updated readme
- Updated readme
- Add jit repo link to docs
## [0.29.8] - 2026-03-12

### 🚜 Refactor

- Remove dead refs_have_no_diff and harden test assertions
## [0.29.7] - 2026-03-12

### 🐛 Bug Fixes

- *(restack)* Detect squash-merged parents after trunk advances ([#110](https://github.com/cesarferreira/stax/issues/110))
## [0.29.6] - 2026-03-12

### 🐛 Bug Fixes

- Handle CI history ref updates safely ([#108](https://github.com/cesarferreira/stax/issues/108))
- Prevent checkout stack overflow (issue 106) ([#109](https://github.com/cesarferreira/stax/issues/109))
## [0.29.5] - 2026-03-12

### 💼 Other

- Fix TUI stack overflow on repos with many branches ([#105](https://github.com/cesarferreira/stax/issues/105))
## [0.29.4] - 2026-03-10

### 💼 Other

- Add --no-prompt to PR body generation
## [0.29.3] - 2026-03-10

### 💼 Other

- Improve restack conflict diagnostics ([#103](https://github.com/cesarferreira/stax/issues/103))
## [0.29.2] - 2026-03-10

### 🐛 Bug Fixes

- Prevent stax ls stack overflow ([#102](https://github.com/cesarferreira/stax/issues/102))
## [0.29.1] - 2026-03-09

### 🐛 Bug Fixes

- Fixed collision names
## [0.29.0] - 2026-03-09

### 🚀 Features

- *(init)* Add explicit trunk reconfiguration command ([#93](https://github.com/cesarferreira/stax/issues/93))
- *(submit)* Support configurable stack links placement ([#96](https://github.com/cesarferreira/stax/issues/96))

### 🐛 Bug Fixes

- *(metadata)* Tolerate missing parent fields in branch metadata ([#91](https://github.com/cesarferreira/stax/issues/91))
- *(create)* Do not auto-stage untracked files when using -m ([#89](https://github.com/cesarferreira/stax/issues/89))
- *(merge)* Preserve remaining stack chain after partial merge ([#90](https://github.com/cesarferreira/stax/issues/90))
- *(merge)* Retarget dependent PRs before parent merge ([#94](https://github.com/cesarferreira/stax/issues/94))
- *(merge)* Retarget dependent PRs before parent merge ([#95](https://github.com/cesarferreira/stax/issues/95))

### 💼 Other

- Reset --ai
- Add prebuilt binary install instructions to README ([#92](https://github.com/cesarferreira/stax/issues/92))

### 🧪 Testing

- *(docs)* Cover stack links config modes ([#97](https://github.com/cesarferreira/stax/issues/97))
## [0.27.0] - 2026-03-05

### 🚀 Features

- Stax worktree — developer worktree management + shell integration ([#88](https://github.com/cesarferreira/stax/issues/88))
## [0.26.0] - 2026-03-04

### 💼 Other

- New readme ([#83](https://github.com/cesarferreira/stax/issues/83))
- Run commands per stacked branch
## [0.25.1] - 2026-03-03

### 🐛 Bug Fixes

- Fix rebase
- Resolve pipe deadlock in patch-id provenance inference ([#82](https://github.com/cesarferreira/stax/issues/82))

### 💼 Other

- Jit summary
- Added resolve to solve git conflicts
- Simplification of code
- Delete upstream gone
## [0.25.0] - 2026-03-03

### 🚀 Features

- Use FuzzySelect for all branch selection prompts ([#78](https://github.com/cesarferreira/stax/issues/78))
- Add 8 new commands (abort, detach, reorder, demo, stack validate/fix/test, --rerequest-review) ([#79](https://github.com/cesarferreira/stax/issues/79))

### 💼 Other

- Agents ([#80](https://github.com/cesarferreira/stax/issues/80))
- Standup ai summary ([#81](https://github.com/cesarferreira/stax/issues/81))
- Bumped version
- Bumped version
## [0.22.2] - 2026-03-02

### 💼 Other

- Better example for multi stacks
- Timeouts on github clients
- Removed repetead prints
## [0.22.1] - 2026-03-02

### 💼 Other

- Restack prompts to submit stack ([#76](https://github.com/cesarferreira/stax/issues/76))
- Syncs post merge
## [0.22.0] - 2026-03-02

### 💼 Other

- Merge when ready is now mixed with merge
## [0.21.1] - 2026-02-27

### 💼 Other

- Draft is now default
## [0.21.0] - 2026-02-27

### 🐛 Bug Fixes

- Fix for merge when ready ([#74](https://github.com/cesarferreira/stax/issues/74))
- Reparent when orphan

### 💼 Other

- Updated readme
- Updated readme ([#68](https://github.com/cesarferreira/stax/issues/68))
- Updated readme ([#69](https://github.com/cesarferreira/stax/issues/69))
- Restack prediction ([#70](https://github.com/cesarferreira/stax/issues/70))
- Command ([#71](https://github.com/cesarferreira/stax/issues/71))
- Cesar/land/rename-command ([#72](https://github.com/cesarferreira/stax/issues/72))
- Faster tests ([#75](https://github.com/cesarferreira/stax/issues/75))
## [0.20.2] - 2026-02-26

### 🐛 Bug Fixes

- Fix bug

### 💼 Other

- Updated readme
- Proper fix for cache
## [0.20.1] - 2026-02-26

### 💼 Other

- Updated charts
- Progress displays in a background thread
- Tiny fix
## [0.20.0] - 2026-02-26

### 💼 Other

- Skip fetching ([#60](https://github.com/cesarferreira/stax/issues/60))
- Optimizations for fetch ([#61](https://github.com/cesarferreira/stax/issues/61))
- Updated readme
- New CI design
- Clearer way to see CI failed/succeeded
- Putting emoji back on
- Looks even better
- Updated readme
- New text
- Repo sync with progress ([#62](https://github.com/cesarferreira/stax/issues/62))
## [0.19.0] - 2026-02-24

### 💼 Other

- Add provenance-aware --onto restack for merged middle branches ([#56](https://github.com/cesarferreira/stax/issues/56))
- Document provenance-aware restack behavior ([#57](https://github.com/cesarferreira/stax/issues/57))
- Capture provenance boundary lesson for sync reparenting ([#58](https://github.com/cesarferreira/stax/issues/58))
- --open as an option
## [0.18.0] - 2026-02-23

### 💼 Other

- Fix restack cascading and auto-stash behavior. ([#50](https://github.com/cesarferreira/stax/issues/50))
## [0.17.0] - 2026-02-23

### 💼 Other

- Add OpenCode support for AI PR generation ([#55](https://github.com/cesarferreira/stax/issues/55))
## [0.16.0] - 2026-02-20

### 💼 Other

- Gh auth support ([#49](https://github.com/cesarferreira/stax/issues/49))
- Dedicated docs ([#52](https://github.com/cesarferreira/stax/issues/52))
- Dark mode
- Adding support for gemini cli ([#53](https://github.com/cesarferreira/stax/issues/53))
## [0.15.0] - 2026-02-18

### 💼 Other

- Add --no-prs flag to cascade command ([#48](https://github.com/cesarferreira/stax/issues/48))
- Make restack and sync worktree-safe ([#40](https://github.com/cesarferreira/stax/issues/40))
## [0.14.0] - 2026-02-13

### 🚀 Features

- Add AI-powered PR body generation ([#46](https://github.com/cesarferreira/stax/issues/46))

### 💼 Other

- Improving TUI ([#47](https://github.com/cesarferreira/stax/issues/47))
- Make sure merged state is correct
- Make sure merged state is correct
## [0.13.0] - 2026-02-12

### 🚀 Features

- Configurable branch name format template and st alias ([#44](https://github.com/cesarferreira/stax/issues/44))
## [0.12.2] - 2026-02-11

### 🐛 Bug Fixes

- *(sync)* Restack only current stack during sync
## [0.12.1] - 2026-02-11

### 💼 Other

- Freephite-parity ([#42](https://github.com/cesarferreira/stax/issues/42))
## [0.11.0] - 2026-02-09

### 🚀 Features

- Add cascade command to restack and submit stack"

### 🐛 Bug Fixes

- Fix delete branch

### 💼 Other

- Improving submit speed ([#35](https://github.com/cesarferreira/stax/issues/35))
- Added justfile and fixed tests
- Simplify checkout picker and prevent line wrap ([#37](https://github.com/cesarferreira/stax/issues/37))
- Checkout pulls up
- Add stax branch untrack command
## [0.10.6] - 2026-01-27

### 💼 Other

- Changelog ([#34](https://github.com/cesarferreira/stax/issues/34))
- New screenshot
## [0.10.4] - 2026-01-21

### ⚙️ Miscellaneous Tasks

- Ci watch
## [0.10.3] - 2026-01-21

### 💼 Other

- Revamped ls
## [0.10.2] - 2026-01-21

### 🐛 Bug Fixes

- Remove unreliable GitHub API head filter for finding PRs
## [0.10.1] - 2026-01-20

### 🐛 Bug Fixes

- Fix submit stack
## [0.10.0] - 2026-01-19

### 🐛 Bug Fixes

- Use correct head parameter format for finding PRs in same repository

### 💼 Other

- Improve CI command ([#33](https://github.com/cesarferreira/stax/issues/33))
## [0.9.2] - 2026-01-15

### 🐛 Bug Fixes

- Fix the order of fetching trunk
## [0.9.1] - 2026-01-15

### 💼 Other

- Shorter ls ([#31](https://github.com/cesarferreira/stax/issues/31))
## [0.9.0] - 2026-01-15

### 🚀 Features

- Add PR template discovery with multi-template support
- Add interactive template selection with fuzzy search
- Add --template, --no-template, --edit flags to submit
- Integrate template selector into submit flow per-branch

### 🐛 Bug Fixes

- Warn user when specified template name not found
- Add missing test and update template discovery test to match spec
- Fixed tests

### 💼 Other

- Inverted behind ahead
- Emoji for cloud
- New default for ls

### 🚜 Refactor

- Add error context to PR template discovery

### 📚 Documentation

- Document PR template selection feature

### 🧪 Testing

- Add integration tests for PR template selection

### ⚙️ Miscellaneous Tasks

- Format code with cargo fmt
## [0.8.1] - 2026-01-12

### 💼 Other

- Add stax skills.md for Claude Code integration
- Update skills installation path to ~/.claude/skills/
## [0.8.0] - 2026-01-12

### 💼 Other

- Add stax branch track --all-prs to import open PRs
## [0.7.0] - 2026-01-08

### 🚀 Features

- Feature/split-pr ([#24](https://github.com/cesarferreira/stax/issues/24))

### 🐛 Bug Fixes

- Fix

### 💼 Other

- Added a create wizard ([#25](https://github.com/cesarferreira/stax/issues/25))
- Still compiling dependencies. The code implementation is complete. Let me summarize what I've done:
- Add tests for stax ci command
- Great improvement
- Add stax copy command for clipboard support ([#29](https://github.com/cesarferreira/stax/issues/29))
- Add stax open command to open repo in browser
- Add stax standup command ([#27](https://github.com/cesarferreira/stax/issues/27))
## [0.6.0] - 2026-01-06

### 💼 Other

- Github client mock ([#23](https://github.com/cesarferreira/stax/issues/23))
- Added command to go to previous branch

### 🧪 Testing

- Test coverage ([#22](https://github.com/cesarferreira/stax/issues/22))
## [0.5.5] - 2026-01-04

### 💼 Other

- Added tests to the TUI
- Fix edge cases: circular deps, detached HEAD, fold recovery, add --yes flags
## [0.5.4] - 2026-01-04

### 💼 Other

- Check for certain types of install
## [0.5.3] - 2026-01-04

### 💼 Other

- Added update checker
## [0.5.2] - 2026-01-04

### 💼 Other

- Added tests to auth
## [0.5.1] - 2026-01-02

### 💼 Other

- Updated readme
- Updated readme
- Fetch doesnt fail to ss
## [0.5.0] - 2026-01-01

### 🐛 Bug Fixes

- Fix sync
- Fix warnings
- Fix squaring ([#21](https://github.com/cesarferreira/stax/issues/21))

### 💼 Other

- Ui tips
- Ui tips
- Updated screenshot
- Updated readme
- Update ls benchmark visualization in README
- Remove non github support
- Rewire
- Reparent orphan prs
- Block github client
- Merge stacks ([#19](https://github.com/cesarferreira/stax/issues/19))
- Leaner CI
- Improved tests ([#20](https://github.com/cesarferreira/stax/issues/20))

### ⚙️ Miscellaneous Tasks

- Chore/fix warnings
## [0.4.0] - 2025-12-29

### 🚀 Features

- Feature/colored branch names
- Feature/cloud alignment

### 🐛 Bug Fixes

- Fixed diff preview
- Fixed test
- Fix rs for ambiguous argument errors

### 💼 Other

- Updated readme with stats
- Added 'll'
- Without colors
- Improve branch checkout
- Submit output improv
- Submit all elements of the stack on submit
- Ls lists where we are
- Added more tests
- Update readme
- Update readme
- Proper color fix
- Handle empty repo
- Better branching error handling
- Undo
- Fold fix-upstack into feature/undo
- Bugfix/upstack-restack
- Submit stack comments on all PRs now
- Push harder
- Repo sync deletes merged PRs
- Ls cleanup
- Now when stax rs deletes a merged branch, it will:
## [0.3.0] - 2025-12-27

### 💼 Other

- Clearer message when deleting merged branches
- Updated comments on PRs
- Rename branch command
- New-readme
- Re-added screenshot
- Updated readme
- Added tests to rename
- Tui
- Reorder panes
- Edit works properly
- Details view
- Updated SS
- Remote comparisons
- Stack reorder
- Reordering preview
- Updated readme
- Updated readme
- Added screenshots
## [0.2.1] - 2025-12-27

### 🐛 Bug Fixes

- Fix release
- Fixed pipeline

### 💼 Other

- Improved test accuracy
- Workflow trigger
- Added locked openssl for cross compilation
- Bumped octocrab
## [0.2.0] - 2025-12-26

### 🐛 Bug Fixes

- Fix tracking
- Fixing bco
- Fix for icon in remote branches

### 💼 Other

- Initial commit: gt MVP
- Add GitHub integration and freephite-compatible CLI
- Rename to stax
- Fix remaining gt references and improve branch track UX
- Fix help output order, add tests and Makefile
- Add fuzzy finder to checkout showing all branches
- Add fp-style tree hierarchy to status and checkout
- Fix current branch indicator for trunk position
- Add merged branch cleanup to restack command
- Add Graphite-style config for branch naming
- Separate credentials from config for dotfiles safety
- Fix token priority and add config tests
- Speed up CLI tests 7x by using pre-built binary
- Add first-run initialization like Freephite
- Add detailed log view like fp l
- Show ALL stacks, not just current branch's stack
- Improve tree display and add PR stack comments
- Fix tree alignment using ASCII characters
- Fix tree alignment with proper pipe tracking
- Simplify tree display with consistent depth-based indentation
- Fix tree display with proper lines and alignment
- Sort children alphabetically for consistent tree ordering
- Add tree alignment tests and verify correct indentation
- Implement fp-style tree display for status/log/checkout
- Show │ for current stack only, matching fp behavior
- Fix │ line visibility and add ─┘ trunk connector
- Match fp tree format exactly
- Add colors to branch checkout menu
- Remove colors from checkout menu (incompatible with dialoguer)
- Add bu (branch up) and bdown (branch down) navigation
- Change bd shortcut from branch delete to branch down
- Update README with bu/bd navigation commands
- Improve error messages for missing/invalid git remote
- Add repo sync (rs) command and branch create -m flag
- Fix test for rs alias (now sync instead of restack)
- Fix config path to use ~/.config/stax on all platforms
- Add config command to show config path and contents
- Update README with styled header and badges
- Improve submit command with fp-style UX
- Fix PrInfo deserialization for legacy metadata
- Add fetch before submit and verify base branch exists
- Improve submit UX: collect PR details before pushing
- Update stack comment format to match freephite style
- Improve status display with colored tree like freephite
- Simplify status display with clean indentation
- Add remote icon, commit count, and improved badges to status
- Fix stack alignment with proper column-based layout
- Bump versions
- Finally working
- Looks gorgeous now
- Looks nice
- Nested layers
- Aligned branch text
- Updated readme and sync
- Moved up/down to the branch subfeature
- Override prefix
- Showing trunk when only trunk is available
- Proper indenting
- Git code change between branches in ls
- Updated readme
- Updated readme
- Better status display
- Bc now commits the changes after creating the branch
- Prints better
- Up and down arrows for commits
- Correct icon
- Added trunk command
- Show difference in trunk
- Stax modify
- Added integration tests
- Added more integration tests
- Added hook
- Updated integration tests
- Updated readme
- Create command
- Added tests for feature parity with fp
- Optimizations
- Better performance by using caches
- Interactive-checkout
- Improved bco
- Tags publish
- Bumped version

### 📚 Documentation

- Documented new features
