use crate::common;

use common::{OutputAssertions, TestRepo};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

fn default_worktree_root(repo: &TestRepo, home: &str) -> PathBuf {
    let repo_name = repo
        .path()
        .file_name()
        .expect("repo dir name")
        .to_string_lossy()
        .into_owned();
    PathBuf::from(home)
        .join(".stax")
        .join("worktrees")
        .join(repo_name)
}

fn linked_worktree_dirs(root: &PathBuf) -> Vec<PathBuf> {
    if !root.exists() {
        return Vec::new();
    }

    fs::read_dir(root)
        .expect("read worktree root")
        .map(|entry| entry.expect("read dir entry").path())
        .filter(|path| path.is_dir())
        .collect()
}

fn write_worktree_config(home: &str, root_dir: &str) {
    let config_dir = PathBuf::from(home).join(".config").join("stax");
    fs::create_dir_all(&config_dir).expect("create config dir");
    fs::write(
        config_dir.join("config.toml"),
        format!("[worktree]\nroot_dir = \"{}\"\n", root_dir),
    )
    .expect("write config.toml");
}

fn write_worktree_hook_config(home: &str, hooks: &[(&str, String)]) {
    let config_dir = PathBuf::from(home).join(".config").join("stax");
    fs::create_dir_all(&config_dir).expect("create config dir");
    let mut config = String::from("[worktree.hooks]\n");
    for (name, command) in hooks {
        config.push_str(&format!("{name} = {command:?}\n"));
    }
    fs::write(config_dir.join("config.toml"), config).expect("write worktree hook config");
}

fn hook_command(log: &std::path::Path, marker: &str) -> String {
    format!("printf '%s:%s\\n' '{marker}' \"$PWD\" >> {}", log.display())
}

fn wait_for_hook_log(log: &std::path::Path, expected: &str) {
    for _ in 0..100 {
        if fs::read_to_string(log)
            .unwrap_or_default()
            .lines()
            .any(|line| line == expected)
        {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    panic!(
        "timed out waiting for hook log entry {expected:?}; log was:\n{}",
        fs::read_to_string(log).unwrap_or_default()
    );
}

fn write_executable(path: &PathBuf, content: &str) {
    fs::write(path, content).expect("write executable");
    let mut perms = fs::metadata(path).expect("metadata").permissions();
    perms.set_mode(0o755);
    fs::set_permissions(path, perms).expect("chmod executable");
}

fn linked_worktree_dirs_default(repo: &TestRepo, home: &str) -> Vec<PathBuf> {
    let root = default_worktree_root(repo, home);
    if !root.exists() {
        return Vec::new();
    }

    linked_worktree_dirs(&root)
}

fn listed_worktree_names(stdout: &str) -> Vec<String> {
    stdout
        .lines()
        .skip(2)
        .filter_map(|line| {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                return None;
            }

            let mut parts = trimmed.split_whitespace();
            let name = if trimmed.starts_with('*') {
                parts.nth(1)
            } else {
                parts.next()
            };

            name.map(|value| value.to_string())
        })
        .collect()
}

fn setup_fake_tmux_env(repo: &TestRepo) -> (PathBuf, String, String, String) {
    let bin_dir = repo.path().join("fake-bin");
    fs::create_dir_all(&bin_dir).expect("create fake bin");

    let tmux_log = repo.path().join("tmux.log");
    let agent_log = repo.path().join("agent.log");
    let tmux_state = repo.path().join("tmux-state");
    fs::create_dir_all(&tmux_state).expect("create tmux state");

    write_executable(
        &bin_dir.join("tmux"),
        r#"#!/bin/sh
set -eu
cmd="${1:-}"
if [ "$cmd" = "-V" ]; then
  echo "tmux 3.4"
  exit 0
fi
shift || true
log="${STAX_TMUX_LOG:?}"
state="${STAX_TMUX_STATE_DIR:?}"
printf 'cmd=%s args=%s\n' "$cmd" "$*" >> "$log"
case "$cmd" in
  list-sessions)
    for entry in "$state"/*; do
      if [ ! -f "$entry" ]; then
        continue
      fi
      session=$(basename "$entry")
      printf '%s\t0\n' "$session"
    done
    ;;
  has-session)
    if [ "${1:-}" = "-t" ]; then
      session="${2:-}"
    else
      session="${1:-}"
    fi
    if [ -f "$state/$session" ]; then
      exit 0
    fi
    exit 1
    ;;
  new-session)
    detached=0
    session=""
    cwd=""
    while [ "$#" -gt 0 ]; do
      case "$1" in
        -d)
          detached=1
          shift
          ;;
        -c)
          cwd="$2"
          shift 2
          ;;
        -s)
          session="$2"
          shift 2
          ;;
        *)
          break
          ;;
      esac
    done
    : "${session:?missing tmux session name}"
    : > "$state/$session"
    printf 'new=%s detached=%s cwd=%s\n' "$session" "$detached" "$cwd" >> "$log"
    if [ "$#" -gt 0 ]; then
      if [ -n "$cwd" ]; then
        (cd "$cwd" && "$@")
      else
        "$@"
      fi
    fi
    ;;
  new-window)
    session=""
    winname=""
    cwd=""
    while [ "$#" -gt 0 ]; do
      case "$1" in
        -t)
          session="$2"
          shift 2
          ;;
        -n)
          winname="$2"
          shift 2
          ;;
        -c)
          cwd="$2"
          shift 2
          ;;
        *)
          break
          ;;
      esac
    done
    label="${session:-${winname:-}}"
    : "${label:?missing tmux target session or window name}"
    printf 'window=%s cwd=%s\n' "$label" "$cwd" >> "$log"
    if [ "$#" -gt 0 ]; then
      if [ -n "$cwd" ]; then
        (cd "$cwd" && "$@")
      else
        "$@"
      fi
    fi
    ;;
  attach-session)
    if [ "${1:-}" = "-t" ]; then
      session="${2:-}"
    else
      session="${1:-}"
    fi
    printf 'attach=%s\n' "$session" >> "$log"
    ;;
  switch-client)
    if [ "${1:-}" = "-t" ]; then
      session="${2:-}"
    else
      session="${1:-}"
    fi
    printf 'switch=%s\n' "$session" >> "$log"
    ;;
  *)
    echo "unsupported tmux command: $cmd" >&2
    exit 1
    ;;
esac
"#,
    );

    write_executable(
        &bin_dir.join("codex"),
        r#"#!/bin/sh
set -eu
log="${STAX_AGENT_LOG:?}"
printf 'cwd=%s\n' "$PWD" >> "$log"
for arg in "$@"; do
  printf 'arg=%s\n' "$arg" >> "$log"
done
"#,
    );

    let path_env = format!(
        "{}:{}",
        bin_dir.display(),
        std::env::var("PATH").unwrap_or_default()
    );

    (
        bin_dir,
        path_env,
        tmux_log.to_string_lossy().into_owned(),
        agent_log.to_string_lossy().into_owned(),
    )
}

fn push_remote_only_branch(repo: &TestRepo, branch: &str, file: &str, content: &str) -> String {
    repo.git(&["checkout", "-B", branch, "main"])
        .assert_success();
    repo.create_file(file, content);
    repo.commit(&format!("Commit {}", branch));
    let sha = repo.head_sha();
    repo.git(&["push", "-u", "origin", branch]).assert_success();
    repo.git(&["checkout", "main"]).assert_success();
    repo.git(&["branch", "-D", branch]).assert_success();
    sha
}

#[test]
fn worktree_hooks_run_in_expected_directories() {
    let repo = TestRepo::new();
    let home = repo.clean_home();
    let log = repo.path().join("worktree-hooks.log");
    write_worktree_hook_config(
        &home,
        &[
            ("post_create", hook_command(&log, "post_create")),
            ("post_start", hook_command(&log, "post_start")),
            ("post_go", hook_command(&log, "post_go")),
            ("pre_remove", hook_command(&log, "pre_remove")),
            ("post_remove", hook_command(&log, "post_remove")),
        ],
    );

    repo.run_stax_with_env(&["wt", "c", "hook-lane"], &[("HOME", home.as_str())])
        .assert_success();
    let lane = default_worktree_root(&repo, &home).join("hook-lane");
    let lane_display = lane.to_string_lossy();
    let repo_display = repo.path().to_string_lossy().into_owned();
    let log_contents = fs::read_to_string(&log).expect("post-create hook log");
    assert!(
        log_contents
            .lines()
            .any(|line| line == format!("post_create:{lane_display}")),
        "post_create should finish before worktree create returns; log was:\n{log_contents}"
    );
    wait_for_hook_log(&log, &format!("post_start:{lane_display}"));

    repo.run_stax_with_env(
        &["wt", "go", "hook-lane", "--shell-output"],
        &[("HOME", home.as_str())],
    )
    .assert_success();
    wait_for_hook_log(&log, &format!("post_go:{lane_display}"));

    repo.run_stax_with_env(&["wt", "rm", "hook-lane"], &[("HOME", home.as_str())])
        .assert_success();
    wait_for_hook_log(&log, &format!("post_remove:{repo_display}"));
    let log_contents = fs::read_to_string(&log).expect("worktree hook log");
    assert!(
        log_contents
            .lines()
            .any(|line| line == format!("pre_remove:{repo_display}")),
        "pre_remove should run in the main worktree; log was:\n{log_contents}"
    );
}

#[test]
fn worktree_no_verify_skips_create_and_go_hooks() {
    let repo = TestRepo::new();
    let home = repo.clean_home();
    let log = repo.path().join("worktree-hooks.log");
    write_worktree_hook_config(
        &home,
        &[
            ("post_create", hook_command(&log, "post_create")),
            ("post_go", hook_command(&log, "post_go")),
        ],
    );

    repo.run_stax_with_env(
        &["wt", "c", "skip-hooks", "--no-verify"],
        &[("HOME", home.as_str())],
    )
    .assert_success();
    repo.run_stax_with_env(
        &["wt", "go", "skip-hooks", "--no-verify", "--shell-output"],
        &[("HOME", home.as_str())],
    )
    .assert_success();

    std::thread::sleep(std::time::Duration::from_millis(100));
    assert!(
        !log.exists(),
        "--no-verify should not launch worktree hooks; log was:\n{}",
        fs::read_to_string(&log).unwrap_or_default()
    );
}

#[test]
fn wt_without_subcommand_prints_help_noninteractive() {
    let repo = TestRepo::new();

    let out = repo.run_stax(&["wt"]);
    out.assert_success();

    let stdout = TestRepo::stdout(&out);
    assert!(
        stdout.contains("Usage: worktree [COMMAND]"),
        "expected worktree help output, got:\n{}",
        stdout
    );
    assert!(
        stdout.contains("Create or enter a worktree lane"),
        "expected worktree subcommand help, got:\n{}",
        stdout
    );
}

#[test]
fn wt_create_without_name_creates_random_lane() {
    let repo = TestRepo::new();
    let home = repo.clean_home();

    let out = repo.run_stax_with_env(&["wt", "c"], &[("HOME", home.as_str())]);
    out.assert_success();
    let stderr = TestRepo::stderr(&out);
    assert!(
        stderr.contains("You're in a new copy of"),
        "expected conductor-style creation message, got:\n{}",
        stderr
    );
    assert!(
        stderr.contains("Branched") && stderr.contains("from main"),
        "expected branch creation summary, got:\n{}",
        stderr
    );

    let worktrees = linked_worktree_dirs_default(&repo, &home);
    assert_eq!(worktrees.len(), 1, "expected one linked worktree");

    let slug = worktrees[0]
        .file_name()
        .expect("worktree dir name")
        .to_string_lossy()
        .into_owned();

    assert!(
        slug.contains('-')
            && slug
                .chars()
                .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-'),
        "expected kebab-case random slug, got {}",
        slug
    );
    assert!(
        repo.list_branches()
            .iter()
            .any(|branch| branch.ends_with(&slug)),
        "expected a branch ending with '{}', got {:?}",
        slug,
        repo.list_branches()
    );
    let stdout = TestRepo::stdout(&out);
    let expected_path = default_worktree_root(&repo, &home).join(&slug);
    assert!(
        stdout.contains(expected_path.to_string_lossy().as_ref()),
        "expected cd hint for generated worktree, got:\n{}",
        stdout
    );

    let gitignore = fs::read_to_string(repo.path().join(".gitignore")).unwrap_or_default();
    assert!(
        !gitignore.contains(".worktrees"),
        "default external worktree root should not touch .gitignore, got:\n{}",
        gitignore
    );
}

#[test]
fn wt_create_checks_out_remote_only_branch() {
    let repo = TestRepo::new_with_remote();
    let home = repo.clean_home();
    let remote_sha = push_remote_only_branch(
        &repo,
        "remote-only",
        "remote.txt",
        "remote branch content\n",
    );

    let out = repo.run_stax_with_env(
        &["wt", "c", "remote-only", "--no-verify"],
        &[("HOME", home.as_str())],
    );
    out.assert_success()
        .assert_stderr_contains("Checked out existing branch")
        .assert_stderr_contains("remote-only");

    let worktree_path = default_worktree_root(&repo, &home).join("remote-only");
    assert!(
        worktree_path.join("remote.txt").exists(),
        "expected remote branch file to exist in worktree"
    );
    assert_eq!(repo.get_commit_sha("remote-only"), remote_sha);
    assert_eq!(repo.get_commit_sha("origin/remote-only"), remote_sha);

    let upstream_remote = repo.git(&["config", "branch.remote-only.remote"]);
    upstream_remote
        .assert_success()
        .assert_stdout_contains("origin");
    let upstream_merge = repo.git(&["config", "branch.remote-only.merge"]);
    upstream_merge
        .assert_success()
        .assert_stdout_contains("refs/heads/remote-only");
}

#[test]
fn wt_create_accepts_remote_qualified_branch_name() {
    let repo = TestRepo::new_with_remote();
    let home = repo.clean_home();
    let remote_sha = push_remote_only_branch(
        &repo,
        "remote-qualified",
        "qualified.txt",
        "remote branch content\n",
    );

    let out = repo.run_stax_with_env(
        &["wt", "c", "origin/remote-qualified", "--no-verify"],
        &[("HOME", home.as_str())],
    );
    out.assert_success()
        .assert_stderr_contains("Checked out existing branch")
        .assert_stderr_contains("remote-qualified");

    let worktree_path = default_worktree_root(&repo, &home).join("remote-qualified");
    assert!(
        worktree_path.join("qualified.txt").exists(),
        "expected remote branch file to exist in worktree"
    );
    assert_eq!(repo.get_commit_sha("remote-qualified"), remote_sha);

    let accidental_ref = repo.git(&[
        "show-ref",
        "--verify",
        "--quiet",
        "refs/heads/origin/remote-qualified",
    ]);
    assert!(
        !accidental_ref.status.success(),
        "remote-qualified input should not create refs/heads/origin/remote-qualified"
    );
}

#[test]
fn wt_create_rejects_ambiguous_remote_branch_suffix() {
    let repo = TestRepo::new_with_remote();
    let home = repo.clean_home();
    push_remote_only_branch(&repo, "team-a/shared", "team-a.txt", "a\n");
    push_remote_only_branch(&repo, "team-b/shared", "team-b.txt", "b\n");

    let out = repo.run_stax_with_env(
        &["wt", "c", "shared", "--no-verify"],
        &[("HOME", home.as_str())],
    );
    out.assert_failure()
        .assert_stderr_contains("Multiple remote branches match 'shared'")
        .assert_stderr_contains("origin/team-a/shared")
        .assert_stderr_contains("origin/team-b/shared");

    let worktrees = linked_worktree_dirs_default(&repo, &home);
    assert!(
        worktrees.is_empty(),
        "ambiguous remote suffix should not create a worktree"
    );
}

#[test]
fn wt_create_reuses_existing_worktree_target() {
    let repo = TestRepo::new();
    let home = repo.clean_home();

    repo.run_stax_with_env(&["create", "feature-lane"], &[("HOME", home.as_str())])
        .assert_success();
    repo.run_stax_with_env(&["checkout", "main"], &[("HOME", home.as_str())])
        .assert_success();

    repo.run_stax_with_env(&["wt", "c", "feature-lane"], &[("HOME", home.as_str())])
        .assert_success();
    let before = linked_worktree_dirs_default(&repo, &home);
    assert_eq!(before.len(), 1);
    assert!(before[0].ends_with("feature-lane"));

    let out = repo.run_stax_with_env(&["wt", "c", "feature-lane"], &[("HOME", home.as_str())]);
    out.assert_success();

    let after = linked_worktree_dirs_default(&repo, &home);
    assert_eq!(after.len(), 1, "should not create a duplicate worktree");
    assert!(
        TestRepo::stderr(&out).contains("Opening"),
        "expected existing worktree handoff, got stderr:\n{}",
        TestRepo::stderr(&out)
    );
}

#[test]
fn wt_create_with_agent_launches_in_new_worktree() {
    let repo = TestRepo::new();
    let home = repo.clean_home();
    let bin_dir = repo.path().join("fake-bin");
    fs::create_dir_all(&bin_dir).expect("create fake bin");
    let log_path = repo.path().join("codex.log");
    let codex_path = bin_dir.join("codex");
    fs::write(
        &codex_path,
        r#"#!/bin/sh
printf 'cwd=%s\n' "$PWD" > "$STAX_TEST_LOG"
for arg in "$@"; do
  printf 'arg=%s\n' "$arg" >> "$STAX_TEST_LOG"
done
"#,
    )
    .expect("write fake codex");
    let mut perms = fs::metadata(&codex_path).expect("metadata").permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&codex_path, perms).expect("chmod fake codex");

    let path_env = format!(
        "{}:{}",
        bin_dir.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let log_str = log_path.to_string_lossy().into_owned();

    let out = repo.run_stax_with_env(
        &[
            "wt",
            "c",
            "launch-me",
            "--agent",
            "codex",
            "--",
            "fix flaky test",
        ],
        &[
            ("HOME", home.as_str()),
            ("PATH", path_env.as_str()),
            ("STAX_TEST_LOG", log_str.as_str()),
        ],
    );
    out.assert_success();
    assert!(
        TestRepo::stderr(&out).contains("Branched"),
        "expected branch source summary, got:\n{}",
        TestRepo::stderr(&out)
    );

    let log = fs::read_to_string(&log_path).expect("read codex log");
    let expected_worktree_root = default_worktree_root(&repo, &home);
    assert!(
        log.contains(
            expected_worktree_root
                .join("launch-me")
                .to_string_lossy()
                .as_ref()
        ),
        "expected launch cwd inside new worktree, got:\n{}",
        log
    );
    assert!(
        log.contains("arg=fix flaky test"),
        "expected trailing args to reach the agent, got:\n{}",
        log
    );
}

#[test]
fn wt_tmux_creates_then_attaches_existing_session() {
    let repo = TestRepo::new();
    let home = repo.clean_home();
    let (_bin_dir, path_env, tmux_log, agent_log) = setup_fake_tmux_env(&repo);
    let tmux_state = repo.path().join("tmux-state");
    let tmux_state_str = tmux_state.to_string_lossy().into_owned();

    let out = repo.run_stax_with_env(
        &[
            "wt",
            "c",
            "tmux-lane",
            "--agent",
            "codex",
            "--tmux",
            "--",
            "fix flaky test",
        ],
        &[
            ("HOME", home.as_str()),
            ("PATH", path_env.as_str()),
            ("STAX_TMUX_LOG", tmux_log.as_str()),
            ("STAX_TMUX_STATE_DIR", tmux_state_str.as_str()),
            ("STAX_AGENT_LOG", agent_log.as_str()),
        ],
    );
    out.assert_success();

    let out = repo.run_stax_with_env(
        &["wt", "go", "tmux-lane", "--agent", "codex", "--tmux"],
        &[
            ("HOME", home.as_str()),
            ("PATH", path_env.as_str()),
            ("STAX_TMUX_LOG", tmux_log.as_str()),
            ("STAX_TMUX_STATE_DIR", tmux_state_str.as_str()),
            ("STAX_AGENT_LOG", agent_log.as_str()),
        ],
    );
    out.assert_success();

    let tmux_log_contents = fs::read_to_string(&tmux_log).expect("read tmux log");
    assert!(
        tmux_log_contents.contains("new=tmux-lane"),
        "expected tmux session to be created with worktree name, got:\n{}",
        tmux_log_contents
    );
    assert!(
        tmux_log_contents.contains("attach=tmux-lane"),
        "expected existing session to attach on revisit, got:\n{}",
        tmux_log_contents
    );

    let agent_log_contents = fs::read_to_string(&agent_log).expect("read agent log");
    assert_eq!(
        agent_log_contents.matches("cwd=").count(),
        1,
        "expected agent to launch only once when tmux session is first created, got:\n{}",
        agent_log_contents
    );
    assert!(
        agent_log_contents.contains("arg=fix flaky test"),
        "expected initial agent args to be preserved inside tmux session, got:\n{}",
        agent_log_contents
    );
}

#[test]
fn wt_tmux_switches_client_when_already_inside_tmux() {
    let repo = TestRepo::new();
    let home = repo.clean_home();
    let (_bin_dir, path_env, tmux_log, agent_log) = setup_fake_tmux_env(&repo);
    let tmux_state = repo.path().join("tmux-state");
    let tmux_state_str = tmux_state.to_string_lossy().into_owned();

    let out = repo.run_stax_with_env(
        &["wt", "c", "inside-tmux", "--tmux"],
        &[
            ("HOME", home.as_str()),
            ("PATH", path_env.as_str()),
            ("STAX_TMUX_LOG", tmux_log.as_str()),
            ("STAX_TMUX_STATE_DIR", tmux_state_str.as_str()),
            ("STAX_AGENT_LOG", agent_log.as_str()),
            ("TMUX", "1"),
        ],
    );
    out.assert_success();

    let tmux_log_contents = fs::read_to_string(&tmux_log).expect("read tmux log");
    assert!(
        tmux_log_contents.contains("window=inside-tmux"),
        "expected new-window in current session inside tmux, got:\n{}",
        tmux_log_contents
    );
    assert!(
        !tmux_log_contents.contains("switch="),
        "should not use switch-client when inside tmux, got:\n{}",
        tmux_log_contents
    );
}

#[test]
fn lane_existing_tmux_session_with_prompt_opens_new_window() {
    let repo = TestRepo::new();
    let home = repo.clean_home();
    let (_bin_dir, path_env, tmux_log, agent_log) = setup_fake_tmux_env(&repo);
    let tmux_state = repo.path().join("tmux-state");
    let tmux_state_str = tmux_state.to_string_lossy().into_owned();

    let out = repo.run_stax_with_env(
        &["lane", "review-pass", "--agent", "codex", "first task"],
        &[
            ("HOME", home.as_str()),
            ("PATH", path_env.as_str()),
            ("STAX_TMUX_LOG", tmux_log.as_str()),
            ("STAX_TMUX_STATE_DIR", tmux_state_str.as_str()),
            ("STAX_AGENT_LOG", agent_log.as_str()),
        ],
    );
    out.assert_success();

    let out = repo.run_stax_with_env(
        &["lane", "review-pass", "--agent", "codex", "follow up"],
        &[
            ("HOME", home.as_str()),
            ("PATH", path_env.as_str()),
            ("STAX_TMUX_LOG", tmux_log.as_str()),
            ("STAX_TMUX_STATE_DIR", tmux_state_str.as_str()),
            ("STAX_AGENT_LOG", agent_log.as_str()),
        ],
    );
    out.assert_success();

    let tmux_log_contents = fs::read_to_string(&tmux_log).expect("read tmux log");
    assert!(
        tmux_log_contents.contains("new=review-pass"),
        "expected initial tmux session creation, got:\n{}",
        tmux_log_contents
    );
    assert!(
        tmux_log_contents.contains("window=review-pass"),
        "expected a new tmux window for the second prompted launch, got:\n{}",
        tmux_log_contents
    );

    let agent_log_contents = fs::read_to_string(&agent_log).expect("read agent log");
    assert_eq!(
        agent_log_contents.matches("cwd=").count(),
        2,
        "expected prompted lane relaunch to start the agent twice, got:\n{}",
        agent_log_contents
    );
    assert!(
        agent_log_contents.contains("arg=first task"),
        "expected first lane prompt to reach the agent, got:\n{}",
        agent_log_contents
    );
    assert!(
        agent_log_contents.contains("arg=follow up"),
        "expected second lane prompt to reach the agent, got:\n{}",
        agent_log_contents
    );
}

#[test]
fn wt_create_prints_cd_hint_when_shell_env_is_set_without_shell_wrapper() {
    let repo = TestRepo::new();
    let home = repo.clean_home();

    let out = repo.run_stax_with_env(
        &["wt", "c", "shell-env-lane"],
        &[("HOME", home.as_str()), ("STAX_SHELL_INTEGRATION", "1")],
    );
    out.assert_success();

    let stdout = TestRepo::stdout(&out);
    let expected_path = default_worktree_root(&repo, &home).join("shell-env-lane");
    assert!(
        stdout.contains(expected_path.to_string_lossy().as_ref()),
        "expected direct cd hint when shell wrapper is not active, got:\n{}",
        stdout
    );
    assert!(
        stdout.contains("cd "),
        "expected cd hint when shell wrapper is not active, got:\n{}",
        stdout
    );
    assert!(
        stdout.contains("Current shell did not move automatically."),
        "expected explicit non-navigation warning, got:\n{}",
        stdout
    );
}

#[test]
fn wt_go_prints_cd_hint_when_shell_env_is_set_without_shell_wrapper() {
    let repo = TestRepo::new();
    let home = repo.clean_home();

    repo.run_stax_with_env(&["wt", "c", "go-shell-env"], &[("HOME", home.as_str())])
        .assert_success();

    let out = repo.run_stax_with_env(
        &["wt", "go", "go-shell-env"],
        &[("HOME", home.as_str()), ("STAX_SHELL_INTEGRATION", "1")],
    );
    out.assert_success();

    let stdout = TestRepo::stdout(&out);
    let expected_path = default_worktree_root(&repo, &home).join("go-shell-env");
    assert!(
        stdout.contains(expected_path.to_string_lossy().as_ref()),
        "expected direct cd hint when shell wrapper is not active, got:\n{}",
        stdout
    );
    assert!(
        stdout.contains("cd "),
        "expected cd hint when shell wrapper is not active, got:\n{}",
        stdout
    );
    assert!(
        stdout.contains("Current shell did not move automatically."),
        "expected explicit non-navigation warning, got:\n{}",
        stdout
    );
}

#[test]
fn wt_create_without_shell_integration_suggests_install() {
    let repo = TestRepo::new();
    let home = repo.clean_home();

    let out = repo.run_stax_with_env(&["wt", "c", "install-shell"], &[("HOME", home.as_str())]);
    out.assert_success();

    let stdout = TestRepo::stdout(&out);
    assert!(
        stdout.contains("Current shell did not move automatically."),
        "expected explicit non-navigation warning, got:\n{}",
        stdout
    );
    assert!(
        stdout.contains("stax setup"),
        "expected shell integration install hint, got:\n{}",
        stdout
    );
}

#[test]
fn wt_go_without_shell_integration_suggests_install() {
    let repo = TestRepo::new();
    let home = repo.clean_home();

    repo.run_stax_with_env(&["wt", "c", "go-install-shell"], &[("HOME", home.as_str())])
        .assert_success();

    let out = repo.run_stax_with_env(
        &["wt", "go", "go-install-shell"],
        &[("HOME", home.as_str())],
    );
    out.assert_success();

    let stdout = TestRepo::stdout(&out);
    assert!(
        stdout.contains("Current shell did not move automatically."),
        "expected explicit non-navigation warning, got:\n{}",
        stdout
    );
    assert!(
        stdout.contains("stax setup"),
        "expected shell integration install hint, got:\n{}",
        stdout
    );
}

#[test]
fn wt_ls_stays_compact_and_wt_ll_shows_status() {
    let repo = TestRepo::new();
    let home = repo.clean_home();

    repo.run_stax_with_env(&["wt", "c", "status-lane"], &[("HOME", home.as_str())])
        .assert_success();

    let ls = repo.run_stax_with_env(&["wt", "ls"], &[("HOME", home.as_str())]);
    ls.assert_success();
    let ls_stdout = TestRepo::stdout(&ls);
    assert!(ls_stdout.contains("NAME"));
    assert!(ls_stdout.contains("BRANCH"));
    assert!(ls_stdout.contains("PATH"));
    assert!(
        !ls_stdout.contains("STATUS"),
        "default ls should stay compact:\n{}",
        ls_stdout
    );

    let ll = repo.run_stax_with_env(&["wt", "ll"], &[("HOME", home.as_str())]);
    ll.assert_success();
    let ll_stdout = TestRepo::stdout(&ll);
    assert!(ll_stdout.contains("STATUS"));
    assert!(ll_stdout.contains("managed"));
}

#[test]
fn wt_ls_disambiguates_duplicate_leaf_names_with_branch_labels() {
    let repo = TestRepo::new();

    repo.run_stax(&["create", "a"]).assert_success();
    let branch_a = repo.current_branch();
    repo.run_stax(&["checkout", "main"]).assert_success();

    let duplicate_a_parent = repo.path().join("codex-a");
    let duplicate_b_parent = repo.path().join("codex-b");
    fs::create_dir_all(&duplicate_a_parent).expect("create codex-a dir");
    fs::create_dir_all(&duplicate_b_parent).expect("create codex-b dir");

    let wt_a = duplicate_a_parent.join("stax");
    repo.git(&["worktree", "add", wt_a.to_str().unwrap(), &branch_a])
        .assert_success();

    repo.git(&["branch", "side"]).assert_success();
    let wt_side = duplicate_b_parent.join("stax");
    repo.git(&["worktree", "add", wt_side.to_str().unwrap(), "side"])
        .assert_success();

    let ls = repo.run_stax(&["wt", "ls"]);
    ls.assert_success();

    let names = listed_worktree_names(&TestRepo::stdout(&ls));
    assert!(
        names.iter().any(|name| name == "a"),
        "expected branch leaf label for duplicate worktree, got {:?}",
        names
    );
    assert!(
        names.iter().any(|name| name == "side"),
        "expected second branch leaf label for duplicate worktree, got {:?}",
        names
    );
    assert_eq!(
        names.iter().filter(|name| name.as_str() == "stax").count(),
        0,
        "duplicate linked worktrees should not collapse to the repo basename: {:?}",
        names
    );
}

#[test]
fn wt_remove_accepts_disambiguated_path_suffix_for_detached_duplicates() {
    let repo = TestRepo::new();

    let duplicate_a_parent = repo.path().join("codex-a");
    let duplicate_b_parent = repo.path().join("codex-b");
    fs::create_dir_all(&duplicate_a_parent).expect("create codex-a dir");
    fs::create_dir_all(&duplicate_b_parent).expect("create codex-b dir");

    let wt_a = duplicate_a_parent.join("stax");
    repo.git(&[
        "worktree",
        "add",
        "--detach",
        wt_a.to_str().unwrap(),
        "main",
    ])
    .assert_success();

    let wt_b = duplicate_b_parent.join("stax");
    repo.git(&[
        "worktree",
        "add",
        "--detach",
        wt_b.to_str().unwrap(),
        "main",
    ])
    .assert_success();

    let ls = repo.run_stax(&["wt", "ls"]);
    ls.assert_success();
    let names = listed_worktree_names(&TestRepo::stdout(&ls));
    assert!(
        names.iter().any(|name| name == "codex-a/stax"),
        "expected detached duplicate worktree to expose a path suffix label, got {:?}",
        names
    );
    assert!(
        names.iter().any(|name| name == "codex-b/stax"),
        "expected detached duplicate worktree to expose a second path suffix label, got {:?}",
        names
    );

    let out = repo.run_stax(&["wt", "rm", "codex-a/stax"]);
    out.assert_success()
        .assert_stdout_contains("Removed  worktree 'codex-a/stax'");

    assert!(
        !wt_a.exists(),
        "expected selected detached worktree to be removed"
    );
    assert!(wt_b.exists(), "expected other detached worktree to remain");
}

#[test]
fn wt_lock_and_unlock_round_trip_blocks_and_restores_removal() {
    let repo = TestRepo::new();
    let wt = repo.path().join("lockable");
    repo.git(&["worktree", "add", "--detach", wt.to_str().unwrap(), "main"])
        .assert_success();

    repo.run_stax(&["wt", "lock", "lockable", "--reason", "keep me"])
        .assert_success()
        .assert_stdout_contains("Locked");

    let locked = repo.git(&["worktree", "list", "--porcelain"]);
    let listing = TestRepo::stdout(&locked);
    assert!(
        listing.contains("locked keep me"),
        "expected lock reason in porcelain output, got: {listing}"
    );

    let blocked = repo.run_stax(&["wt", "rm", "lockable"]);
    assert!(
        !blocked.status.success(),
        "removal of locked worktree must fail"
    );
    assert!(wt.exists());

    repo.run_stax(&["wt", "unlock", "lockable"])
        .assert_success()
        .assert_stdout_contains("Unlocked");

    repo.run_stax(&["wt", "rm", "lockable"]).assert_success();
    assert!(!wt.exists());
}

#[test]
fn wt_lock_and_unlock_reject_invalid_states() {
    let repo = TestRepo::new();
    let wt = repo.path().join("plain");
    repo.git(&["worktree", "add", "--detach", wt.to_str().unwrap(), "main"])
        .assert_success();

    let unlock_unlocked = repo.run_stax(&["wt", "unlock", "plain"]);
    assert!(!unlock_unlocked.status.success());
    assert!(TestRepo::stderr(&unlock_unlocked).contains("is not locked"));

    repo.run_stax(&["wt", "lock", "plain"]).assert_success();
    let lock_again = repo.run_stax(&["wt", "lock", "plain"]);
    assert!(!lock_again.status.success());
    assert!(TestRepo::stderr(&lock_again).contains("already locked"));

    let missing = repo.run_stax(&["wt", "unlock", "does-not-exist"]);
    assert!(!missing.status.success());
    assert!(TestRepo::stderr(&missing).contains("No worktree named"));
}

#[test]
fn wt_create_respects_explicit_repo_local_root_dir() {
    let repo = TestRepo::new();
    let home = repo.clean_home();
    write_worktree_config(&home, ".worktrees");

    let out = repo.run_stax_with_env(&["wt", "c", "local-root"], &[("HOME", home.as_str())]);
    out.assert_success();

    let worktrees = linked_worktree_dirs(&repo.path().join(".worktrees"));
    assert_eq!(worktrees.len(), 1, "expected repo-local worktree root");
    assert!(worktrees[0].ends_with("local-root"));

    let gitignore = fs::read_to_string(repo.path().join(".gitignore")).unwrap_or_default();
    assert!(
        gitignore.contains(".worktrees"),
        "expected explicit repo-local root to update .gitignore, got:\n{}",
        gitignore
    );
}

#[test]
fn wt_create_respects_absolute_repo_local_root_dir() {
    let repo = TestRepo::new();
    let home = repo.clean_home();
    let worktree_root = repo.path().join(".absolute-worktrees");
    write_worktree_config(&home, &worktree_root.to_string_lossy());

    let out = repo.run_stax_with_env(
        &["wt", "c", "absolute-local-root"],
        &[("HOME", home.as_str())],
    );
    out.assert_success();

    assert!(worktree_root.join("absolute-local-root").is_dir());
    assert_eq!(
        fs::read_to_string(repo.path().join(".gitignore")).expect("read .gitignore"),
        ".absolute-worktrees/\n"
    );
}

#[test]
fn wt_create_with_external_relative_root_keeps_gitignore_clean() {
    let repo = TestRepo::new();
    let home = repo.clean_home();
    let external_root = tempfile::tempdir_in(
        repo.path()
            .parent()
            .expect("test repository should have a parent"),
    )
    .expect("create sibling worktree root");
    let relative_root = format!(
        "../{}",
        external_root
            .path()
            .file_name()
            .expect("sibling worktree root name")
            .to_string_lossy()
    );
    write_worktree_config(&home, &relative_root);
    repo.create_file(".gitignore", "existing-entry\n");
    repo.commit("Track gitignore");

    let out = repo.run_stax_with_env(&["wt", "c", "sibling-root"], &[("HOME", home.as_str())]);
    out.assert_success();

    assert!(
        external_root.path().join("sibling-root").is_dir(),
        "expected lane next to the main checkout"
    );
    assert_eq!(
        fs::read_to_string(repo.path().join(".gitignore")).expect("read tracked .gitignore"),
        "existing-entry\n",
        "an external worktree root must not modify .gitignore"
    );
    assert!(
        TestRepo::stdout(&repo.git(&["status", "--porcelain"])).is_empty(),
        "worktree creation should leave the main checkout clean"
    );
}

#[test]
fn wt_create_rejects_main_checkout_as_worktree_root() {
    let repo = TestRepo::new();
    let home = repo.clean_home();
    write_worktree_config(&home, ".");

    let out = repo.run_stax_with_env(&["wt", "c", "unsafe-root"], &[("HOME", home.as_str())]);

    out.assert_failure()
        .assert_stderr_contains("Worktree root cannot be the main repository directory");
    assert!(
        !repo.path().join("unsafe-root").exists(),
        "invalid worktree root must not create a lane"
    );
}

#[test]
fn wt_prune_cleans_stale_git_worktree_entries() {
    let repo = TestRepo::new();
    let home = repo.clean_home();

    repo.run_stax_with_env(&["wt", "c", "prune-me"], &[("HOME", home.as_str())])
        .assert_success();
    let worktree_path = default_worktree_root(&repo, &home).join("prune-me");
    fs::remove_dir_all(&worktree_path).expect("manually delete worktree path");

    let ll = repo.run_stax_with_env(&["wt", "ll"], &[("HOME", home.as_str())]);
    ll.assert_success();
    assert!(
        TestRepo::stdout(&ll).contains("prunable"),
        "expected prunable status before prune, got:\n{}",
        TestRepo::stdout(&ll)
    );

    let prune = repo.run_stax_with_env(&["wt", "prune"], &[("HOME", home.as_str())]);
    prune.assert_success();
    assert!(
        TestRepo::stdout(&prune).contains("Pruned"),
        "expected prune summary, got:\n{}",
        TestRepo::stdout(&prune)
    );

    let ls = repo.run_stax_with_env(&["wt", "ls"], &[("HOME", home.as_str())]);
    ls.assert_success();
    assert!(
        !TestRepo::stdout(&ls).contains("prune-me"),
        "expected stale worktree to be removed from git bookkeeping"
    );
}

#[test]
fn wt_cleanup_prunes_and_removes_safe_candidates() {
    let repo = TestRepo::new();
    let home = repo.clean_home();

    repo.run_stax_with_env(&["wt", "c", "merged-lane"], &[("HOME", home.as_str())])
        .assert_success();
    repo.run_stax_with_env(&["wt", "c", "prune-me"], &[("HOME", home.as_str())])
        .assert_success();

    let worktree_root = default_worktree_root(&repo, &home);
    let merged_path = worktree_root.join("merged-lane");
    let prune_path = worktree_root.join("prune-me");
    fs::remove_dir_all(&prune_path).expect("manually delete prune-me worktree");

    let detached_path = repo.path().join("detached-raw");
    repo.git(&[
        "worktree",
        "add",
        "--detach",
        detached_path.to_str().unwrap(),
        "main",
    ])
    .assert_success();

    repo.run_stax(&["checkout", "main"]).assert_success();
    repo.git(&["merge", "--no-ff", "merged-lane", "-m", "Merge merged-lane"])
        .assert_success();

    let out = repo.run_stax_with_env(&["wt", "cleanup", "--yes"], &[("HOME", home.as_str())]);
    out.assert_success()
        .assert_stdout_contains("Pruned")
        .assert_stdout_contains("Found 2 cleanup candidates:")
        .assert_stdout_contains("Removed  worktree 'merged-lane'")
        .assert_stdout_contains("Removed  worktree 'detached-raw'");

    assert!(
        !merged_path.exists(),
        "expected merged managed worktree to be removed"
    );
    assert!(
        !detached_path.exists(),
        "expected detached worktree to be removed"
    );

    let show_ref = repo.git(&["show-ref", "--verify", "--quiet", "refs/heads/merged-lane"]);
    assert!(
        show_ref.status.success(),
        "cleanup should not delete merged branch refs by default"
    );

    let ls = repo.run_stax_with_env(&["wt", "ls"], &[("HOME", home.as_str())]);
    ls.assert_success();
    let stdout = TestRepo::stdout(&ls);
    assert!(
        !stdout.contains("merged-lane"),
        "expected merged-lane worktree to disappear from ls"
    );
    assert!(
        !stdout.contains("detached-raw"),
        "expected detached worktree to disappear from ls"
    );
    assert!(
        !stdout.contains("prune-me"),
        "expected stale worktree bookkeeping to be pruned"
    );
}

#[test]
fn wt_cleanup_dry_run_previews_without_applying() {
    let repo = TestRepo::new();
    let home = repo.clean_home();

    repo.run_stax_with_env(&["wt", "c", "merged-lane"], &[("HOME", home.as_str())])
        .assert_success();
    repo.run_stax_with_env(&["wt", "c", "prune-me"], &[("HOME", home.as_str())])
        .assert_success();

    let worktree_root = default_worktree_root(&repo, &home);
    let merged_path = worktree_root.join("merged-lane");
    let prune_path = worktree_root.join("prune-me");
    fs::remove_dir_all(&prune_path).expect("manually delete prune-me worktree");

    let detached_path = repo.path().join("detached-raw");
    repo.git(&[
        "worktree",
        "add",
        "--detach",
        detached_path.to_str().unwrap(),
        "main",
    ])
    .assert_success();

    repo.run_stax(&["checkout", "main"]).assert_success();
    repo.git(&["merge", "--no-ff", "merged-lane", "-m", "Merge merged-lane"])
        .assert_success();

    let out = repo.run_stax_with_env(&["wt", "cleanup", "--dry-run"], &[("HOME", home.as_str())]);
    out.assert_success()
        .assert_stdout_contains("Would prune 1 stale entry:")
        .assert_stdout_contains("Found 2 cleanup candidates:")
        .assert_stdout_contains("Dry run only. No changes made.");

    assert!(
        merged_path.exists(),
        "dry-run should not remove merged managed worktree"
    );
    assert!(
        !prune_path.exists(),
        "fixture should keep the stale path absent on disk"
    );
    assert!(
        detached_path.exists(),
        "dry-run should not remove detached worktree"
    );

    let ll = repo.run_stax_with_env(&["wt", "ll"], &[("HOME", home.as_str())]);
    ll.assert_success();
    let stdout = TestRepo::stdout(&ll);
    assert!(
        stdout.contains("merged-lane"),
        "dry-run should leave merged-lane worktree registered"
    );
    assert!(
        stdout.contains("detached-raw"),
        "dry-run should leave detached worktree registered"
    );
    assert!(
        stdout.contains("prune-me"),
        "dry-run should leave stale bookkeeping registered"
    );
}

#[test]
fn wt_cleanup_skips_dirty_and_current_candidates_without_force() {
    let repo = TestRepo::new();

    let dirty_path = repo.path().join("dirty-detached");
    repo.git(&[
        "worktree",
        "add",
        "--detach",
        dirty_path.to_str().unwrap(),
        "main",
    ])
    .assert_success();
    fs::write(dirty_path.join("scratch.txt"), "dirty\n").expect("write dirty scratch file");

    let current_path = repo.path().join("current-detached");
    repo.git(&[
        "worktree",
        "add",
        "--detach",
        current_path.to_str().unwrap(),
        "main",
    ])
    .assert_success();

    let out = repo.run_stax_in(&current_path, &["wt", "cleanup", "--yes"]);
    out.assert_success()
        .assert_stdout_contains("Skipping 2 unsafe candidates:")
        .assert_stdout_contains("dirty")
        .assert_stdout_contains("current");

    assert!(
        dirty_path.exists(),
        "dirty detached worktree should be preserved without --force"
    );
    assert!(
        current_path.exists(),
        "current detached worktree should never be removed"
    );
}

#[test]
fn wt_cleanup_force_removes_dirty_detached_candidates() {
    let repo = TestRepo::new();

    let dirty_path = repo.path().join("force-detached");
    repo.git(&[
        "worktree",
        "add",
        "--detach",
        dirty_path.to_str().unwrap(),
        "main",
    ])
    .assert_success();
    fs::write(dirty_path.join("scratch.txt"), "dirty\n").expect("write dirty scratch file");

    let out = repo.run_stax(&["wt", "cleanup", "--force", "--yes"]);
    out.assert_success()
        .assert_stdout_contains("Removed  worktree 'force-detached'");

    assert!(
        !dirty_path.exists(),
        "expected --force cleanup to remove dirty detached worktree"
    );
}

#[test]
fn wt_remove_confirmed_dirty_worktree_uses_forced_git_remove() {
    let repo = TestRepo::new();

    repo.run_stax(&["create", "dirty-remove"]).assert_success();
    let branch = repo.current_branch();
    repo.run_stax(&["checkout", "main"]).assert_success();

    let dirty_path = repo.path().join("wt-dirty-remove");
    repo.git(&["worktree", "add", dirty_path.to_str().unwrap(), &branch])
        .assert_success();
    fs::write(dirty_path.join("scratch.txt"), "dirty\n").expect("write dirty scratch file");

    let out = common::run_stax_in_script(&repo.path(), &["wt", "rm", &branch], "printf 'y\\n'");
    out.assert_success();

    assert!(
        !dirty_path.exists(),
        "expected confirmed dirty removal to force git worktree remove"
    );
}

#[test]
fn wt_remove_dirty_worktree_non_interactive_fails_with_force_guidance() {
    let repo = TestRepo::new();

    repo.run_stax(&["create", "dirty-non-interactive"])
        .assert_success();
    let branch = repo.current_branch();
    repo.run_stax(&["checkout", "main"]).assert_success();

    let dirty_path = repo.path().join("wt-dirty-non-interactive");
    repo.git(&["worktree", "add", dirty_path.to_str().unwrap(), &branch])
        .assert_success();
    fs::write(dirty_path.join("scratch.txt"), "dirty\n").expect("write dirty scratch file");

    // `run_stax` uses a piped (non-terminal) stdin, exercising the
    // non-interactive code path.
    let out = repo.run_stax(&["wt", "rm", &branch]);
    out.assert_failure().assert_stderr_contains("--force");

    assert!(
        dirty_path.exists(),
        "dirty worktree should be preserved when confirmation cannot be obtained non-interactively"
    );
}

#[test]
fn wt_remove_dirty_worktree_force_removes_non_interactively() {
    let repo = TestRepo::new();

    repo.run_stax(&["create", "dirty-force"]).assert_success();
    let branch = repo.current_branch();
    repo.run_stax(&["checkout", "main"]).assert_success();

    let dirty_path = repo.path().join("wt-dirty-force");
    repo.git(&["worktree", "add", dirty_path.to_str().unwrap(), &branch])
        .assert_success();
    fs::write(dirty_path.join("scratch.txt"), "dirty\n").expect("write dirty scratch file");

    repo.run_stax(&["wt", "rm", "--force", &branch])
        .assert_success();

    assert!(
        !dirty_path.exists(),
        "expected --force to remove dirty worktree non-interactively"
    );
}

#[test]
fn wt_remove_without_name_removes_current_worktree() {
    let repo = TestRepo::new();
    let home = repo.clean_home();

    repo.run_stax_with_env(&["wt", "c", "remove-me"], &[("HOME", home.as_str())])
        .assert_success();
    let worktree_path = default_worktree_root(&repo, &home).join("remove-me");

    let out = repo.run_stax_in_with_env(&worktree_path, &["wt", "rm"], &[("HOME", home.as_str())]);
    out.assert_success();
    assert!(
        !worktree_path.exists(),
        "expected current worktree directory to be removed"
    );
}

#[test]
fn wt_remove_accepts_a_relative_path() {
    let repo = TestRepo::new();
    let home = repo.clean_home();
    repo.run_stax_with_env(&["status"], &[("HOME", home.as_str())])
        .assert_success();
    // Directory name differs from the branch, so only the path can match.
    repo.git(&["worktree", "add", "-b", "rel-branch", "rel-dir"])
        .assert_success();
    let worktree_path = repo.path().join("rel-dir");

    repo.run_stax_with_env(&["wt", "rm", "./rel-dir/."], &[("HOME", home.as_str())])
        .assert_success();
    assert!(
        !worktree_path.exists(),
        "expected the worktree at the relative path to be removed"
    );
}

#[test]
fn wt_remove_delete_branch_from_current_worktree_removes_branch_too() {
    let repo = TestRepo::new();
    let home = repo.clean_home();

    repo.run_stax_with_env(&["wt", "c", "remove-branch"], &[("HOME", home.as_str())])
        .assert_success();
    let worktree_path = default_worktree_root(&repo, &home).join("remove-branch");

    let out = repo.run_stax_in_with_env(
        &worktree_path,
        &["wt", "rm", "--delete-branch"],
        &[("HOME", home.as_str())],
    );
    out.assert_success()
        .assert_stdout_contains("Deleted branch 'remove-branch'")
        .assert_stdout_contains("Removed  worktree 'remove-branch'");

    assert!(
        !worktree_path.exists(),
        "expected current worktree directory to be removed"
    );

    let branch_ref = "refs/heads/remove-branch";
    let show_ref = repo.git(&["show-ref", "--verify", "--quiet", branch_ref]);
    assert!(
        !show_ref.status.success(),
        "expected branch '{}' to be deleted",
        branch_ref
    );
}

#[test]
fn wt_restack_only_touches_stax_managed_worktrees() {
    let repo = TestRepo::new();
    let home = repo.clean_home();

    repo.run_stax_with_env(&["wt", "c", "managed-lane"], &[("HOME", home.as_str())])
        .assert_success();
    repo.git(&["branch", "raw-side"]).assert_success();
    let raw_path = repo.path().join("raw-side");
    repo.git(&["worktree", "add", raw_path.to_str().unwrap(), "raw-side"])
        .assert_success();

    let out = repo.run_stax_with_env(&["wt", "rs"], &[("HOME", home.as_str())]);
    out.assert_success();
    let stdout = TestRepo::stdout(&out);
    assert!(
        stdout.contains("managed-lane"),
        "expected managed lane to be restacked, got:\n{}",
        stdout
    );
    assert!(
        !stdout.contains("raw-side"),
        "expected unmanaged raw worktree to be skipped, got:\n{}",
        stdout
    );
}

#[test]
fn wt_restack_rebases_stale_lane_and_skips_when_up_to_date() {
    let repo = TestRepo::new();
    let home = repo.clean_home();

    repo.run_stax_with_env(&["wt", "c", "stale-lane"], &[("HOME", home.as_str())])
        .assert_success();

    // Add a commit inside the lane worktree so it has work to rebase.
    let lane_path_out =
        repo.run_stax_with_env(&["wt", "path", "stale-lane"], &[("HOME", home.as_str())]);
    lane_path_out.assert_success();
    let lane_path = std::path::PathBuf::from(TestRepo::stdout(&lane_path_out).trim());
    std::fs::write(lane_path.join("lane.txt"), "lane change\n").unwrap();
    let status = std::process::Command::new("git")
        .args(["add", "lane.txt"])
        .current_dir(&lane_path)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .status()
        .unwrap();
    assert!(status.success());
    let status = std::process::Command::new("git")
        .args(["commit", "-m", "lane commit"])
        .current_dir(&lane_path)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .status()
        .unwrap();
    assert!(status.success());

    // Advance trunk in the main worktree so `stale-lane` now needs a restack.
    repo.create_file("trunk.txt", "trunk advance\n");
    repo.commit("advance main");

    // First `wt rs` must detect `needs_restack` and rebase `stale-lane` onto `main`.
    let first = repo.run_stax_with_env(&["wt", "rs"], &[("HOME", home.as_str())]);
    first.assert_success();
    let first_stdout = TestRepo::stdout(&first);
    assert!(
        first_stdout.contains("stale-lane") && !first_stdout.contains("up to date"),
        "expected stale lane to be restacked (not skipped), got:\n{}",
        first_stdout
    );
    repo.git(&["merge-base", "--is-ancestor", "main", "stale-lane"])
        .assert_success();

    // Second `wt rs` should hit the fast-path skip (`up to date`).
    let second = repo.run_stax_with_env(&["wt", "rs"], &[("HOME", home.as_str())]);
    second.assert_success();
    let second_stdout = TestRepo::stdout(&second);
    assert!(
        second_stdout.contains("stale-lane") && second_stdout.contains("up to date"),
        "expected up-to-date lane to be skipped on second run, got:\n{}",
        second_stdout
    );
}
