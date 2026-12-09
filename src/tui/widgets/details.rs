use crate::tui::app::{App, BranchDisplay, FocusedPane};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
};

/// Render the details panel (bottom left)
pub fn render_details(f: &mut Frame, app: &App, area: Rect) {
    let branch = app.selected_branch();
    let is_focused = app.focused_pane == FocusedPane::Summary;

    let inner = summary_block().inner(area);
    let content = if let Some(branch) = branch {
        build_details_content(app, branch, inner.width).0
    } else {
        vec![Line::from("No branch selected")]
    };

    let (border_color, title_style) = if is_focused {
        (
            Color::Cyan,
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )
    } else {
        (Color::DarkGray, Style::default().fg(Color::DarkGray))
    };

    let block = summary_block()
        .title(Span::styled(" [2] Summary ", title_style))
        .border_style(Style::default().fg(border_color));
    let paragraph = Paragraph::new(content)
        .wrap(Wrap { trim: false })
        .block(block);

    f.render_widget(paragraph, area);
}

/// The Summary frame, with a column of padding inside each border so the text breathes.
/// Rendering and mouse hit-testing both take the content area from here.
fn summary_block() -> ratatui::widgets::Block<'static> {
    crate::tui::ui::rounded_block().padding(ratatui::widgets::Padding::horizontal(1))
}

/// PR link text for a pane `inner_width` columns wide: the full URL when it fits on one
/// row (so terminals can detect it), otherwise a short label. Never wraps.
fn pr_link_label(app: &App, branch: &BranchDisplay, inner_width: u16) -> Option<String> {
    let url = app.pr_url(branch)?;
    if Span::raw(url.as_str()).width() <= inner_width as usize {
        Some(url)
    } else {
        Some(format!("Open PR #{} ↗", branch.pr_number?))
    }
}

/// Screen cells of the PR link line `render_details` draws in `area`, if it is visible.
pub(crate) fn pr_link(app: &App, branch: &BranchDisplay, area: Rect) -> Option<Rect> {
    let inner = summary_block().inner(area);
    if inner.width == 0 || inner.height == 0 {
        return None;
    }
    let (lines, index) = build_details_content(app, branch, inner.width);
    let index = index?;
    let rows_before = Paragraph::new(lines[..index].to_vec())
        .wrap(Wrap { trim: false })
        .line_count(inner.width);
    let row = inner.y.checked_add(u16::try_from(rows_before).ok()?)?;
    if row >= inner.bottom() {
        return None;
    }
    let width = (lines[index].width() as u16).min(inner.width);
    Some(Rect::new(inner.x, row, width, 1))
}

/// Summary lines plus the index of the PR link line, when there is one.
fn build_details_content(
    app: &App,
    branch: &BranchDisplay,
    inner_width: u16,
) -> (Vec<Line<'static>>, Option<usize>) {
    let mut lines = Vec::new();

    lines.push(Line::from(vec![
        Span::styled(
            truncate_middle(&branch.name, 32),
            Style::default()
                .fg(if branch.is_trunk {
                    Color::Blue
                } else {
                    Color::White
                })
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled("  ", Style::default()),
        badge_span("current", branch.is_current, Color::Green),
        badge_span("trunk", branch.is_trunk, Color::Blue),
        badge_span("needs restack", branch.needs_restack, Color::Red),
    ]));

    lines.push(Line::from(vec![
        Span::styled("Next: ", Style::default().fg(Color::DarkGray)),
        primary_action_span(branch),
    ]));
    lines.push(Line::default());

    if !branch.details_loaded && !branch.is_trunk {
        lines.push(Line::from(vec![Span::styled(
            "Loading branch details...",
            Style::default().fg(Color::Yellow),
        )]));
    } else if let Some(parent) = &branch.parent {
        lines.push(Line::from(vec![
            Span::styled("Base: ", Style::default().fg(Color::DarkGray)),
            Span::styled(
                truncate_middle(parent, 26),
                Style::default().fg(Color::Blue),
            ),
            Span::styled("  •  ", Style::default().fg(Color::DarkGray)),
            Span::styled(
                format!("{}c", branch.commits.len()),
                Style::default().fg(Color::White),
            ),
            Span::styled("  •  ", Style::default().fg(Color::DarkGray)),
            Span::styled(
                format!("{}↑", branch.ahead),
                Style::default().fg(Color::Green),
            ),
            Span::styled("  ", Style::default()),
            Span::styled(
                format!("{}↓", branch.behind),
                Style::default().fg(Color::Red),
            ),
        ]));
    }

    lines.push(Line::from(vec![
        Span::styled("Remote: ", Style::default().fg(Color::DarkGray)),
        Span::styled(remote_summary(branch), remote_summary_style(branch)),
        Span::styled("  •  ", Style::default().fg(Color::DarkGray)),
        Span::styled("PR: ", Style::default().fg(Color::DarkGray)),
        pr_summary_span(branch),
        Span::styled("  •  ", Style::default().fg(Color::DarkGray)),
        Span::styled("CI: ", Style::default().fg(Color::DarkGray)),
        ci_summary_span(branch),
    ]));

    let mut link_index = None;
    if let Some(label) = pr_link_label(app, branch, inner_width) {
        link_index = Some(lines.len());
        lines.push(Line::from(Span::styled(
            label,
            Style::default()
                .fg(Color::Blue)
                .add_modifier(Modifier::UNDERLINED),
        )));
    }

    let (live_ci, dimmed) = app.ci_summary_line(branch);
    lines.push(Line::from(vec![Span::styled(
        live_ci,
        if dimmed {
            Style::default().fg(Color::DarkGray)
        } else {
            Style::default().fg(Color::Yellow)
        },
    )]));

    lines.push(Line::default());
    lines.push(Line::from(vec![Span::styled(
        "Recent commits",
        Style::default().add_modifier(Modifier::BOLD),
    )]));

    if branch.commits.is_empty() {
        lines.push(Line::from(vec![Span::styled(
            "• No branch-specific commits yet",
            Style::default().fg(Color::DarkGray),
        )]));
    } else {
        // Full subjects: the pane wraps them, and the frame clips anything past its height.
        for commit in branch.commits.iter().take(RECENT_COMMITS) {
            lines.push(Line::from(vec![
                Span::styled("• ", Style::default().fg(Color::DarkGray)),
                Span::raw(commit.clone()),
            ]));
        }

        if branch.commits.len() > RECENT_COMMITS {
            lines.push(Line::from(vec![Span::styled(
                format!("+{} more commits", branch.commits.len() - RECENT_COMMITS),
                Style::default().fg(Color::DarkGray),
            )]));
        }
    }

    (lines, link_index)
}

fn primary_action_span(branch: &BranchDisplay) -> Span<'static> {
    let (label, color) = if !branch.is_current {
        (
            "Press Enter to checkout this branch".to_string(),
            Color::Green,
        )
    } else if branch.is_trunk {
        (
            "Create a branch with n to start a stack".to_string(),
            Color::Cyan,
        )
    } else if branch.needs_restack {
        (
            format!(
                "Press r to restack onto {}",
                truncate_middle(branch.parent.as_deref().unwrap_or("its parent"), 24)
            ),
            Color::Yellow,
        )
    } else if branch.pr_number.is_none() || !branch.has_remote || branch.unpushed > 0 {
        (
            "Press s to submit and sync the branch".to_string(),
            Color::Green,
        )
    } else if branch.ci_state.as_deref() == Some("failure")
        || branch.ci_state.as_deref() == Some("error")
    {
        (
            "Press o to inspect the PR and fix CI".to_string(),
            Color::Red,
        )
    } else if branch.pr_number.is_some() {
        (
            "Press o to open the PR in your browser".to_string(),
            Color::Cyan,
        )
    } else {
        ("No action needed right now".to_string(), Color::DarkGray)
    };

    Span::styled(label, Style::default().fg(color))
}

fn remote_summary(branch: &BranchDisplay) -> String {
    if branch.is_trunk {
        "local".to_string()
    } else if !branch.details_loaded {
        "loading".to_string()
    } else if !branch.has_remote {
        "not pushed".to_string()
    } else if branch.unpushed == 0 && branch.unpulled == 0 {
        "synced".to_string()
    } else if branch.unpushed > 0 && branch.unpulled > 0 {
        format!("{}↑ {}↓", branch.unpushed, branch.unpulled)
    } else if branch.unpushed > 0 {
        format!("{}↑", branch.unpushed)
    } else {
        format!("{}↓", branch.unpulled)
    }
}

fn remote_summary_style(branch: &BranchDisplay) -> Style {
    if branch.is_trunk {
        Style::default().fg(Color::DarkGray)
    } else if !branch.details_loaded || !branch.has_remote {
        Style::default().fg(Color::Yellow)
    } else if branch.unpulled > 0 {
        Style::default().fg(Color::Magenta)
    } else if branch.unpushed > 0 {
        Style::default().fg(Color::Yellow)
    } else {
        Style::default().fg(Color::Green)
    }
}

fn pr_summary_span(branch: &BranchDisplay) -> Span<'static> {
    if let Some(pr_num) = branch.pr_number {
        let state = branch
            .pr_state
            .clone()
            .unwrap_or_else(|| "unknown".to_string());
        let color = match state.to_lowercase().as_str() {
            "open" => Color::Green,
            "closed" => Color::Red,
            "merged" => Color::Magenta,
            _ => Color::Yellow,
        };
        Span::styled(format!("#{} {}", pr_num, state), Style::default().fg(color))
    } else if branch.is_trunk {
        Span::styled("n/a", Style::default().fg(Color::DarkGray))
    } else {
        Span::styled("not created", Style::default().fg(Color::Yellow))
    }
}

fn ci_summary_span(branch: &BranchDisplay) -> Span<'static> {
    let (label, color) = match branch.ci_state.as_deref() {
        Some("success") => ("pass", Color::Green),
        Some("failure") | Some("error") => ("fail", Color::Red),
        Some("pending") => ("pending", Color::Yellow),
        Some(other) => (other, Color::DarkGray),
        None => ("?", Color::DarkGray),
    };
    Span::styled(label.to_string(), Style::default().fg(color))
}

fn badge_span(label: &str, show: bool, color: Color) -> Span<'static> {
    if show {
        Span::styled(
            format!("[{}] ", label),
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        )
    } else {
        Span::raw("")
    }
}

const RECENT_COMMITS: usize = 10;

pub(crate) fn truncate_middle(text: &str, max_len: usize) -> String {
    let chars = text.chars().collect::<Vec<_>>();
    if chars.len() <= max_len {
        return text.to_string();
    }

    if max_len <= 1 {
        return "…".to_string();
    }

    let left_len = (max_len - 1) / 2;
    let right_len = max_len - 1 - left_len;
    let left = chars.iter().take(left_len).collect::<String>();
    let right = chars
        .iter()
        .skip(chars.len().saturating_sub(right_len))
        .collect::<String>();
    format!("{}…{}", left, right)
}

#[cfg(test)]
mod tests {
    use super::{
        RECENT_COMMITS, build_details_content, primary_action_span, remote_summary, truncate_middle,
    };
    use crate::tui::app::BranchDisplay;

    fn branch() -> BranchDisplay {
        BranchDisplay {
            name: "feature/demo".to_string(),
            parent: Some("main".to_string()),
            column: 0,
            is_current: true,
            is_trunk: false,
            ahead: 2,
            behind: 0,
            needs_restack: false,
            has_remote: false,
            unpushed: 0,
            unpulled: 0,
            pr_number: None,
            pr_state: None,
            ci_state: None,
            commits: vec!["add thing".to_string()],
            details_loaded: true,
            details_error: None,
        }
    }

    #[test]
    fn suggests_checkout_for_non_current_branch() {
        let mut branch = branch();
        branch.is_current = false;
        assert_eq!(
            primary_action_span(&branch).content,
            "Press Enter to checkout this branch"
        );
    }

    #[test]
    fn suggests_submit_for_unpublished_branch() {
        let branch = branch();
        assert_eq!(
            primary_action_span(&branch).content,
            "Press s to submit and sync the branch"
        );
    }

    #[test]
    fn remote_summary_reports_bidirectional_drift() {
        let mut branch = branch();
        branch.has_remote = true;
        branch.unpushed = 2;
        branch.unpulled = 1;
        assert_eq!(remote_summary(&branch), "2↑ 1↓");
    }

    #[test]
    fn recent_commits_show_full_subjects_up_to_the_limit() {
        use crate::tui::app::tests::{minimal_app, test_repo};
        let (_dir, repo) = test_repo();
        let long = "fix(tui): settle stopped rebases from any handed-off command and tighten input handling";
        let mut branch = branch();
        branch.commits = std::iter::once(long.to_string())
            .chain((0..RECENT_COMMITS + 1).map(|i| format!("commit {i}")))
            .collect();
        let app = minimal_app(repo, vec![branch.clone()]);

        let text: Vec<String> = build_details_content(&app, &branch, 80)
            .0
            .iter()
            .map(|line| line.spans.iter().map(|s| s.content.as_ref()).collect())
            .collect();
        assert!(text.iter().any(|l| l == &format!("• {long}")));
        assert_eq!(
            text.iter().filter(|l| l.starts_with("• ")).count(),
            RECENT_COMMITS
        );
        assert_eq!(text.last().map(String::as_str), Some("+2 more commits"));
    }

    #[test]
    fn summary_shows_pr_link_on_bottom_border_only_when_pr_exists() {
        use crate::tui::app::tests::{minimal_app, test_repo};
        use ratatui::{Terminal, backend::TestBackend, layout::Rect};

        let (_dir, repo) = test_repo();
        let mut with_pr = branch();
        with_pr.pr_number = Some(42);
        let mut app = minimal_app(repo, vec![with_pr, branch()]);
        app.set_pr_remote(crate::remote::RemoteInfo {
            name: "origin".into(),
            forge: crate::remote::ForgeType::GitHub,
            host: "github.com".into(),
            namespace: "acme".into(),
            repo: "widgets".into(),
            base_url: "https://github.com".into(),
            api_base_url: None,
        });

        let render = |app: &crate::tui::app::App, width: u16| {
            let area = Rect::new(0, 0, width, 14);
            let mut terminal = Terminal::new(TestBackend::new(width, 14)).unwrap();
            terminal
                .draw(|f| super::render_details(f, app, area))
                .unwrap();
            let buffer = terminal.backend().buffer().clone();
            let rows = (0..14)
                .map(|y| {
                    (0..width)
                        .map(|x| buffer[(x, y)].symbol().to_string())
                        .collect::<String>()
                })
                .collect::<Vec<_>>();
            let link = super::pr_link(app, app.selected_branch().unwrap(), area);
            (rows, link)
        };
        let text_at = |rows: &[String], rect: Rect| -> String {
            rows[rect.y as usize]
                .chars()
                .skip(rect.x as usize)
                .take(rect.width as usize)
                .collect()
        };

        // Wide pane: the full URL sits inside the pane, right under the PR status line,
        // and the click target covers exactly the drawn text.
        let url = "https://github.com/acme/widgets/pull/42";
        let (rows, link) = render(&app, 80);
        let link = link.expect("link visible");
        assert_eq!(text_at(&rows, link), url);
        assert!(rows[link.y as usize - 1].contains("PR: #42"), "{rows:#?}");
        assert!(
            rows[13].starts_with("╰──"),
            "border stays plain: {}",
            rows[13]
        );

        // Narrow pane: the status line wraps, the short label follows it, still exact.
        let (rows, link) = render(&app, 35);
        let link = link.expect("link visible");
        assert_eq!(text_at(&rows, link), "Open PR #42 ↗");
        assert!(rows.iter().all(|row| !row.contains("https://")));

        app.selected_index = 1;
        let (rows, link) = render(&app, 80);
        assert!(link.is_none());
        assert!(rows.iter().all(|row| !row.contains("https://")));
    }

    #[test]
    fn truncate_middle_preserves_prefix_and_suffix() {
        assert_eq!(
            truncate_middle("feature/super-long-branch-name/demo", 12),
            "featu…e/demo"
        );
    }
}
