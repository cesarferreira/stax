use crate::tui::app::{App, ConfirmAction, FocusedPane, InputAction, Mode, PaneVisibility};
use crate::tui::keymap::{self, BINDINGS, Section};
use crate::tui::widgets::{render_details, render_diff, render_reorder_preview, render_stack_tree};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Clear, Paragraph, Wrap},
};

/// Rounded border block shared by every dashboard pane and overlay.
pub(crate) fn rounded_block() -> Block<'static> {
    Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
}
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DashboardLayout {
    pub stack: Option<Rect>,
    pub summary: Option<Rect>,
    pub patch: Option<Rect>,
    pub status: Rect,
}

/// `stack_rows` sizes the stack band: when the patch is shown the stack spans the full width
/// on top (graph lanes grow sideways, rows rarely fill a tall column) and shrinks to its rows.
pub(crate) fn dashboard_layout(
    area: Rect,
    visibility: PaneVisibility,
    stack_rows: usize,
) -> DashboardLayout {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(3),    // Main content
            Constraint::Length(4), // Status bar
        ])
        .split(area);

    let main = chunks[0];
    let status = chunks[1];

    match (visibility.stack, visibility.summary, visibility.patch) {
        (true, true, true) => {
            let [stack, bottom] = stack_band_layout(main, stack_rows);
            let bottom_chunks = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Percentage(35), Constraint::Percentage(65)])
                .split(bottom);

            DashboardLayout {
                stack: Some(stack),
                summary: Some(bottom_chunks[0]),
                patch: Some(bottom_chunks[1]),
                status,
            }
        }
        (true, true, false) => {
            let chunks = stack_summary_layout(main);
            DashboardLayout {
                stack: Some(chunks[0]),
                summary: Some(chunks[1]),
                patch: None,
                status,
            }
        }
        (true, false, true) => {
            let [stack, patch] = stack_band_layout(main, stack_rows);
            DashboardLayout {
                stack: Some(stack),
                summary: None,
                patch: Some(patch),
                status,
            }
        }
        (false, true, true) => {
            let chunks = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Percentage(38), Constraint::Percentage(62)])
                .split(main);
            DashboardLayout {
                stack: None,
                summary: Some(chunks[0]),
                patch: Some(chunks[1]),
                status,
            }
        }
        (true, false, false) => DashboardLayout {
            stack: Some(main),
            summary: None,
            patch: None,
            status,
        },
        (false, true, false) => DashboardLayout {
            stack: None,
            summary: Some(main),
            patch: None,
            status,
        },
        (false, false, true) => DashboardLayout {
            stack: None,
            summary: None,
            patch: Some(main),
            status,
        },
        (false, false, false) => DashboardLayout {
            stack: Some(main),
            summary: None,
            patch: None,
            status,
        },
    }
}

/// Full-width stack band on top, sized to its rows (plus borders) but capped at 40% of the
/// height so the patch below keeps most of the screen; long stacks scroll inside the band.
fn stack_band_layout(area: Rect, stack_rows: usize) -> [Rect; 2] {
    let cap = (area.height * 2 / 5).max(5);
    let height = (stack_rows.max(1) as u16).saturating_add(2).clamp(5, cap);
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(height), Constraint::Min(3)])
        .split(area);
    [chunks[0], chunks[1]]
}

fn stack_summary_layout(area: Rect) -> [Rect; 2] {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(8),     // stack
            Constraint::Length(10), // branch summary
        ])
        .split(area);
    [chunks[0], chunks[1]]
}

/// Main UI render function
pub fn render(f: &mut Frame, app: &App) {
    let show_reorder_preview = matches!(app.mode, Mode::Reorder)
        || matches!(app.mode, Mode::Confirm(ConfirmAction::ApplyReorder));
    let layout = dashboard_layout(f.area(), app.pane_visibility, app.branches.len());

    if let Some(area) = layout.stack {
        render_stack_tree(f, app, area);
    }
    if let Some(area) = layout.summary {
        render_details(f, app, area);
    }

    if let Some(area) = layout.patch {
        if show_reorder_preview {
            render_reorder_preview(f, app, area);
        } else {
            render_diff(f, app, area);
        }
    }

    // Status bar
    render_status_bar(f, app, layout.status);

    // Modal overlays
    match &app.mode {
        Mode::Help => render_help_modal(f, app.help_scroll),
        Mode::Confirm(action) => render_confirm_modal(f, action),
        Mode::Input(action) => render_input_modal(f, action, &app.input_buffer, app.input_cursor),
        Mode::MovePicker => render_move_picker_modal(f, app),
        Mode::Palette => render_palette_modal(f, app),
        _ => {}
    }

    if let Some(message) = &app.status_message {
        render_toast(f, message);
    }
}

/// Floating top-right notification; colour follows the ✓/✗ prefix results carry.
fn render_toast(f: &mut Frame, message: &str) {
    let area = f.area();
    let color = match message.chars().next() {
        Some('✓') => Color::Green,
        Some('✗') => Color::Red,
        _ => Color::Yellow,
    };
    let max_width = area.width.saturating_sub(4).clamp(10, 64);
    let text_width = message.chars().count() as u16;
    let width = (text_width + 4).min(max_width);
    let inner = width.saturating_sub(4).max(1);
    let height = (text_width.div_ceil(inner)).clamp(1, 4) + 2;
    let rect = Rect::new(area.width.saturating_sub(width + 2), 1, width, height).intersection(area);
    if rect.is_empty() {
        return;
    }
    let paragraph = Paragraph::new(Line::from(Span::styled(
        message.to_string(),
        Style::default().fg(color).add_modifier(Modifier::BOLD),
    )))
    .block(
        rounded_block()
            .border_style(Style::default().fg(color))
            .padding(ratatui::widgets::Padding::horizontal(1)),
    )
    .wrap(Wrap { trim: true });
    f.render_widget(Clear, rect);
    f.render_widget(paragraph, rect);
}

/// Render the bottom status bar with keybindings
fn render_status_bar(f: &mut Frame, app: &App, area: Rect) {
    let status_line = match app.mode {
        Mode::Normal => {
            let (focus_label, focus_color, focus_hint) = match app.focused_pane {
                FocusedPane::Stack => (" STACK ", Color::Cyan, "browse branches"),
                FocusedPane::Summary => (" SUMMARY ", Color::Blue, "inspect branch"),
                FocusedPane::Diff => (" PATCH ", Color::Green, "{ } jump files  g/G ends"),
            };
            Line::from(vec![
                Span::styled(
                    focus_label,
                    Style::default()
                        .fg(Color::Black)
                        .bg(focus_color)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::raw(" "),
                Span::styled(
                    format!("{} branches", app.branches.len()),
                    Style::default().fg(Color::White),
                ),
                Span::styled(" • ", Style::default().fg(Color::DarkGray)),
                Span::styled(
                    app.current_branch.clone(),
                    Style::default().fg(Color::Green),
                ),
                Span::styled(" • ", Style::default().fg(Color::DarkGray)),
                Span::styled(focus_hint, Style::default().fg(Color::DarkGray)),
            ])
        }
        Mode::Search => Line::from(vec![
            Span::styled("/", Style::default().fg(Color::Cyan)),
            Span::raw(" filtering branches"),
        ]),
        Mode::Help => Line::from("Help"),
        Mode::Confirm(_) => Line::from("Confirm"),
        Mode::Input(_) => Line::from("Input"),
        Mode::Palette => Line::from(vec![
            mode_badge(" COMMANDS ", Color::Yellow),
            Span::raw("  run any action by name"),
        ]),
        Mode::Reorder => Line::from(vec![
            mode_badge(" ◀ REORDER ▶ ", Color::Magenta),
            Span::raw("  move the selected branch within its stack"),
        ]),
        Mode::MovePicker => Line::from(vec![
            mode_badge(" MOVE ", Color::Magenta),
            Span::raw("  pick new parent for "),
            Span::styled(
                format!("'{}'", app.move_picker_source),
                Style::default().fg(Color::Cyan),
            ),
        ]),
    };

    let inner_width = area.width.saturating_sub(2) as usize;
    let hints: Vec<(&str, &str, Color)> = match app.mode {
        Mode::Normal => normal_hints(app),
        Mode::Search => vec![
            ("↑↓", "navigate", Color::Cyan),
            ("Enter", "checkout", Color::Green),
            ("Esc", "cancel", Color::Red),
        ],
        Mode::Help => vec![
            ("↑↓", "scroll", Color::Cyan),
            ("any key", "close", Color::Cyan),
        ],
        Mode::Confirm(_) => vec![
            ("y", "confirm", Color::Green),
            ("n/Esc", "cancel", Color::Red),
        ],
        Mode::Input(_) => vec![
            ("Enter", "accept", Color::Green),
            ("Esc", "cancel", Color::Red),
        ],
        Mode::Reorder => vec![
            ("Shift+↑↓", "move", Color::Magenta),
            ("Enter", "apply", Color::Green),
            ("Esc", "cancel", Color::Red),
        ],
        Mode::MovePicker | Mode::Palette => vec![
            ("Type", "filter", Color::Cyan),
            ("↑↓", "select", Color::Cyan),
            ("Enter", "run", Color::Green),
            ("Esc", "cancel", Color::Red),
        ],
    };
    let shortcuts_line = fit_hints(&hints, inner_width);

    let paragraph = Paragraph::new(vec![status_line, shortcuts_line])
        .block(rounded_block().border_style(Style::default().fg(Color::DarkGray)));

    f.render_widget(paragraph, area);
}

fn mode_badge(label: &'static str, color: Color) -> Span<'static> {
    Span::styled(
        label,
        Style::default()
            .fg(Color::Black)
            .bg(color)
            .add_modifier(Modifier::BOLD),
    )
}

/// Normal-mode hints, most important first. The last three are always kept.
fn normal_hints(app: &App) -> Vec<(&'static str, &'static str, Color)> {
    let mut hints = Vec::new();
    if let Some(branch) = app.selected_branch() {
        hints.push(if !branch.is_current {
            ("Enter", "checkout", Color::Green)
        } else if branch.is_trunk {
            ("n", "new", Color::Green)
        } else if branch.needs_restack {
            ("r", "restack", Color::Yellow)
        } else {
            ("s", "submit", Color::Green)
        });
        if !branch.is_trunk && branch.pr_number.is_some() {
            hints.push(("o", "PR", Color::Cyan));
        }
    }
    hints.extend([
        ("c", "commit", Color::Green),
        ("f", "sync", Color::Cyan),
        ("[ ]", "down/up", Color::Cyan),
        ("/", "search", Color::Cyan),
        ("u", "undo", Color::Yellow),
        ("Tab", "pane", Color::Cyan),
        ("p", "PRs", Color::Blue),
        ("1/2/3", "panes", Color::Blue),
        (":", "commands", Color::Yellow),
        ("?", "help", Color::Yellow),
        ("q", "quit", Color::Cyan),
    ]);
    hints
}

/// Keeps as many hints as fit in `width`, always preserving the last three
/// (palette/help/quit in normal mode) so discovery never falls off-screen.
fn fit_hints(hints: &[(&str, &str, Color)], width: usize) -> Line<'static> {
    // Matches the rendered " key " badge plus " text  ".
    let cost =
        |(key, text, _): &(&str, &str, Color)| key.chars().count() + text.chars().count() + 5;
    let pinned = hints.len().saturating_sub(3);
    let mut budget = width.saturating_sub(hints[pinned..].iter().map(cost).sum());
    let mut chosen: Vec<&(&str, &str, Color)> = Vec::new();
    for hint in &hints[..pinned] {
        if cost(hint) > budget {
            break;
        }
        budget -= cost(hint);
        chosen.push(hint);
    }
    chosen.extend(&hints[pinned..]);
    let mut spans = Vec::new();
    for (key, text, color) in chosen {
        spans.push(key_hint(key, *color));
        spans.push(Span::raw(format!(" {text}  ")));
    }
    Line::from(spans)
}

fn key_hint(label: &str, color: Color) -> Span<'static> {
    Span::styled(
        format!(" {} ", label),
        Style::default()
            .fg(Color::Black)
            .bg(color)
            .add_modifier(Modifier::BOLD),
    )
}

/// Lines of the help overlay, generated from the key table.
fn help_sections() -> Vec<Vec<Line<'static>>> {
    let heading = |text: &str| {
        Line::from(Span::styled(
            text.to_string(),
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ))
    };
    let entry = |key: &str, label: &str| {
        Line::from(vec![
            Span::styled(format!("  {key:<9}"), Style::default().fg(Color::Yellow)),
            Span::raw(label.to_string()),
        ])
    };
    let mut sections: Vec<Vec<Line<'static>>> = Section::ALL
        .iter()
        .map(|section| {
            let mut lines = vec![heading(section.title())];
            for binding in BINDINGS.iter().filter(|b| b.section == *section) {
                lines.push(entry(binding.key, binding.label));
            }
            lines.push(Line::from(""));
            lines
        })
        .collect();
    sections.push(vec![
        heading("Reorder (O) / Move (m)"),
        entry("Shift+↑↓", "Move branch within stack"),
        entry("Type", "Filter move targets"),
        entry("Enter", "Apply / move"),
        entry("Esc", "Cancel"),
        Line::from(""),
        heading("Mouse"),
        entry("Click", "Select branch / focus pane"),
        entry("Click link", "Open the summary's PR link"),
        entry("Wheel", "Scroll patch or branches"),
    ]);
    sections
}

/// Rows the help overlay needs in single-column layout (upper bound for scrolling).
pub(crate) fn help_line_count() -> usize {
    help_sections().iter().map(Vec::len).sum()
}

/// Render help modal: two columns when wide enough, scrollable either way.
fn render_help_modal(f: &mut Frame, scroll: usize) {
    let area = centered_rect(90, 90, f.area());
    let block = rounded_block()
        .title(Span::styled(
            " stax • keys (also in the : palette) ",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ))
        .border_style(Style::default().fg(Color::Cyan));
    let inner = block.inner(area);
    f.render_widget(Clear, area);
    f.render_widget(block, area);

    let sections = help_sections();
    let columns: Vec<Vec<Line<'static>>> = if inner.width >= 84 {
        let total: usize = sections.iter().map(Vec::len).sum();
        let mut left = Vec::new();
        let mut right = Vec::new();
        for section in sections {
            if left.len() + section.len() / 2 < total / 2 {
                left.extend(section);
            } else {
                right.extend(section);
            }
        }
        vec![left, right]
    } else {
        vec![sections.into_iter().flatten().collect()]
    };

    let rects = Layout::default()
        .direction(Direction::Horizontal)
        .constraints(vec![
            Constraint::Ratio(1, columns.len() as u32);
            columns.len()
        ])
        .split(inner);
    for (lines, rect) in columns.into_iter().zip(rects.iter()) {
        let max_scroll = lines.len().saturating_sub(rect.height as usize);
        let scroll = scroll.min(max_scroll) as u16;
        f.render_widget(Paragraph::new(lines).scroll((scroll, 0)), *rect);
    }
}

/// Render the command palette.
fn render_palette_modal(f: &mut Frame, app: &App) {
    let area = centered_fixed(64, 20, f.area());
    let matches = keymap::palette_matches(&app.palette_query);
    let mut lines = vec![
        Line::from(vec![
            Span::styled("> ", Style::default().fg(Color::Yellow)),
            Span::styled(app.palette_query.clone(), Style::default().fg(Color::White)),
            Span::styled("│", Style::default().fg(Color::Yellow)),
        ]),
        Line::from(""),
    ];
    let visible = area.height.saturating_sub(4) as usize;
    let start = app
        .palette_selected
        .saturating_sub(visible.saturating_sub(1));
    if matches.is_empty() {
        lines.push(Line::from(Span::styled(
            "  (no matching actions)",
            Style::default().fg(Color::DarkGray),
        )));
    }
    for (i, binding) in matches.iter().enumerate().skip(start).take(visible) {
        let selected = i == app.palette_selected;
        let row_style = if selected {
            Style::default()
                .bg(Color::Indexed(236))
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default()
        };
        lines.push(
            Line::from(vec![
                Span::styled(
                    if selected { "› " } else { "  " },
                    Style::default().fg(Color::Yellow),
                ),
                Span::styled(
                    format!("{:<6}", binding.key),
                    Style::default().fg(Color::Yellow),
                ),
                Span::raw(binding.label),
                Span::styled(
                    format!("  {}", binding.section.title().to_lowercase()),
                    Style::default().fg(Color::DarkGray),
                ),
            ])
            .style(row_style),
        );
    }
    let paragraph = Paragraph::new(lines).block(
        rounded_block()
            .title(" Commands ")
            .border_style(Style::default().fg(Color::Yellow)),
    );
    f.render_widget(Clear, area);
    f.render_widget(paragraph, area);
}

/// Render confirmation modal
fn render_confirm_modal(f: &mut Frame, action: &ConfirmAction) {
    let area = centered_fixed(56, 8, f.area());

    let (message, yes, no) = match action {
        ConfirmAction::Delete(branch) => {
            (format!("Delete branch '{}'?", branch), "delete", "cancel")
        }
        ConfirmAction::Restack(branch) => (format!("Restack '{}'?", branch), "restack", "cancel"),
        ConfirmAction::RestackAll => ("Restack all branches?".to_string(), "restack", "cancel"),
        ConfirmAction::ApplyReorder => (
            "Apply reorder and restack affected branches?".to_string(),
            "apply",
            "keep editing",
        ),
    };

    let content = vec![
        Line::from(""),
        Line::from(vec![Span::styled(
            message,
            Style::default().add_modifier(Modifier::BOLD),
        )]),
        Line::from(""),
        Line::from(vec![
            Span::styled(" y ", Style::default().fg(Color::Black).bg(Color::Green)),
            Span::raw(format!(" {yes}    ")),
            Span::styled(" n ", Style::default().fg(Color::Black).bg(Color::Red)),
            Span::raw(format!(" {no}")),
        ]),
    ];

    let paragraph = Paragraph::new(content)
        .block(
            rounded_block()
                .title(" Confirm ")
                .border_style(Style::default().fg(Color::Yellow)),
        )
        .wrap(Wrap { trim: false });

    f.render_widget(Clear, area);
    f.render_widget(paragraph, area);
}

/// Render input modal
fn render_input_modal(f: &mut Frame, action: &InputAction, input: &str, cursor: usize) {
    let area = centered_fixed(56, 9, f.area());

    let title = match action {
        InputAction::Rename => " Rename Branch ",
        InputAction::NewBranch => " New Branch ",
    };

    let prompt = match action {
        InputAction::Rename => "Enter new branch name:",
        InputAction::NewBranch => "Enter branch name:",
    };

    // Split input at cursor position
    let (before, after) = input.split_at(cursor.min(input.len()));

    let content = vec![
        Line::from(""),
        Line::from(vec![Span::styled(
            prompt,
            Style::default().add_modifier(Modifier::BOLD),
        )]),
        Line::from(""),
        Line::from(vec![
            Span::styled("> ", Style::default().fg(Color::Cyan)),
            Span::styled(before, Style::default().fg(Color::White)),
            Span::styled(
                "│",
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::SLOW_BLINK),
            ),
            Span::styled(after, Style::default().fg(Color::White)),
        ]),
        Line::from(""),
        Line::from(vec![
            Span::styled("←→ move  ", Style::default().fg(Color::DarkGray)),
            Span::styled("Home/End  ", Style::default().fg(Color::DarkGray)),
            Span::styled("⏎ confirm  ", Style::default().fg(Color::DarkGray)),
            Span::styled("Esc cancel", Style::default().fg(Color::DarkGray)),
        ]),
    ];

    let paragraph = Paragraph::new(content)
        .block(
            rounded_block()
                .title(title)
                .border_style(Style::default().fg(Color::Cyan)),
        )
        .wrap(Wrap { trim: false });

    f.render_widget(Clear, area);
    f.render_widget(paragraph, area);
}

/// Render the move-picker modal (parent selector for `gt move`).
///
/// Layout: a centered 60×60 box. First line is a bold prompt naming the
/// source branch; second is the live query; remaining lines list filtered
/// candidates with the selected one highlighted. Trailing line is the
/// shortcut hint. The list truncates to fit — users scroll with ↑/↓.
fn render_move_picker_modal(f: &mut Frame, app: &App) {
    let area = centered_rect(60, 60, f.area());

    let filtered = app.move_picker_filtered_indices();
    let selected = app.move_picker_selected;

    let mut lines: Vec<Line<'static>> = Vec::new();
    lines.push(Line::from(vec![
        Span::styled("Move ", Style::default().add_modifier(Modifier::BOLD)),
        Span::styled(
            format!("'{}'", app.move_picker_source),
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            " (and its descendants) onto:",
            Style::default().add_modifier(Modifier::BOLD),
        ),
    ]));
    lines.push(Line::from(""));
    lines.push(Line::from(vec![
        Span::styled("> ", Style::default().fg(Color::Cyan)),
        Span::styled(
            app.move_picker_query.clone(),
            Style::default().fg(Color::White),
        ),
        Span::styled(
            "│",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::SLOW_BLINK),
        ),
    ]));
    lines.push(Line::from(""));

    if filtered.is_empty() {
        lines.push(Line::from(Span::styled(
            "  (no matches)",
            Style::default().fg(Color::DarkGray),
        )));
    } else {
        // name→column lookup (HashMap avoids repeated linear scans).
        let column_map: HashMap<&str, usize> = app
            .branches
            .iter()
            .map(|b| (b.name.as_str(), b.column))
            .collect();
        let col_of = |name: &str| column_map.get(name).copied().unwrap_or(0);

        let max_col = filtered
            .iter()
            .map(|i| col_of(&app.move_picker_candidates[*i]))
            .max()
            .unwrap_or(0);

        // Scroll window: keep the selected row roughly centered.
        const MAX_VISIBLE: usize = 20;
        let start = selected.saturating_sub(MAX_VISIBLE / 2);
        let end = (start + MAX_VISIBLE).min(filtered.len());
        let start = end.saturating_sub(MAX_VISIBLE);

        for (row, filter_idx) in filtered[start..end].iter().enumerate() {
            let absolute_row = start + row;
            let name = &app.move_picker_candidates[*filter_idx];
            let is_selected = absolute_row == selected;

            let tree = build_tree_prefix(col_of(name), max_col, is_selected);

            let style = if is_selected {
                Style::default()
                    .fg(Color::Black)
                    .bg(Color::Cyan)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::White)
            };
            lines.push(Line::from(vec![
                Span::styled(tree, style),
                Span::styled(name.clone(), style),
            ]));
        }
    }

    lines.push(Line::from(""));
    lines.push(Line::from(vec![
        Span::styled("Type", Style::default().fg(Color::DarkGray)),
        Span::styled(" filter  ", Style::default().fg(Color::DarkGray)),
        Span::styled("↑↓", Style::default().fg(Color::DarkGray)),
        Span::styled(" select  ", Style::default().fg(Color::DarkGray)),
        Span::styled("⏎", Style::default().fg(Color::DarkGray)),
        Span::styled(" move  ", Style::default().fg(Color::DarkGray)),
        Span::styled("Esc", Style::default().fg(Color::DarkGray)),
        Span::styled(" cancel", Style::default().fg(Color::DarkGray)),
    ]));

    let paragraph = Paragraph::new(lines)
        .block(
            rounded_block()
                .title(" Move onto ")
                .border_style(Style::default().fg(Color::Magenta)),
        )
        .wrap(Wrap { trim: false });

    f.render_widget(Clear, area);
    f.render_widget(paragraph, area);
}

/// Build the tree-connector prefix for a branch at the given `column` depth.
///
/// Output shape: `▸│ │ ○   ` — a selection marker, one `│ ` per ancestor
/// column, `○` at the branch's own column, then spaces to pad to
/// `max_column` width so all rows align.
///
/// Used by the move-picker modal; the main stack view
/// (`render_stack_tree`) has the same logic inlined with an additional
/// `is_current` flag. Extracted here so the pattern is testable.
pub(crate) fn build_tree_prefix(column: usize, max_column: usize, is_selected: bool) -> String {
    let mut s = String::new();
    s.push(if is_selected { '▸' } else { ' ' });
    for c in 0..=column {
        if c == column {
            s.push('○');
        } else {
            s.push_str("│ ");
        }
    }
    let tree_width = column * 2 + 2;
    let target_width = (max_column + 1) * 2 + 2;
    for _ in tree_width..target_width {
        s.push(' ');
    }
    s
}

/// Centered rectangle of a fixed size, shrunk to fit small terminals.
fn centered_fixed(width: u16, height: u16, r: Rect) -> Rect {
    let width = width.min(r.width);
    let height = height.min(r.height);
    Rect::new(
        r.x + (r.width - width) / 2,
        r.y + (r.height - height) / 2,
        width,
        height,
    )
}

/// Create a centered rectangle
fn centered_rect(percent_x: u16, percent_y: u16, r: Rect) -> Rect {
    let popup_layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(r);

    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(popup_layout[1])[1]
}

#[cfg(test)]
mod tests {
    use super::{build_tree_prefix, dashboard_layout, fit_hints};
    use ratatui::style::Color;

    #[test]
    fn footer_hints_drop_low_priority_entries_but_keep_help() {
        let hints = [
            ("Enter", "checkout", Color::Green),
            ("f", "sync", Color::Cyan),
            (":", "commands", Color::Yellow),
            ("?", "help", Color::Yellow),
            ("q", "quit", Color::Cyan),
        ];
        let text = |width| {
            fit_hints(&hints, width)
                .spans
                .iter()
                .map(|s| s.content.to_string())
                .collect::<String>()
        };
        let narrow = text(40);
        assert!(narrow.chars().count() <= 40, "{narrow:?}");
        assert!(narrow.contains("help") && narrow.contains("quit"));
        assert!(!narrow.contains("sync"));
        assert!(text(120).contains("sync"));
    }
    use crate::tui::app::PaneVisibility;
    use ratatui::layout::Rect;

    #[test]
    fn dashboard_layout_puts_full_width_stack_band_above_summary_and_patch() {
        let layout = dashboard_layout(Rect::new(0, 0, 100, 40), PaneVisibility::default(), 9);
        let stack = layout.stack.expect("stack pane");
        let summary = layout.summary.expect("summary pane");
        let patch = layout.patch.expect("patch pane");

        // 9 rows + 2 borders, full width.
        assert_eq!(stack, Rect::new(0, 0, 100, 11));
        assert_eq!((summary.x, summary.y), (0, 11));
        assert_eq!(patch.y, 11);
        assert_eq!(patch.x, summary.x + summary.width);
        assert_eq!(patch.x + patch.width, 100);
        assert_eq!(patch.height, 36 - 11);
    }

    #[test]
    fn dashboard_stack_band_is_capped_and_has_a_floor() {
        let tall = dashboard_layout(Rect::new(0, 0, 100, 40), PaneVisibility::default(), 80);
        // 40% of the 36-row main area.
        assert_eq!(tall.stack.expect("stack").height, 14);

        let tiny = dashboard_layout(Rect::new(0, 0, 80, 24), PaneVisibility::default(), 0);
        assert_eq!(tiny.stack.expect("stack").height, 5);
        assert!(tiny.patch.expect("patch").height >= 10);
    }

    #[test]
    fn dashboard_layout_gives_patch_full_width_without_summary() {
        let layout = dashboard_layout(
            Rect::new(0, 0, 100, 40),
            PaneVisibility {
                stack: true,
                summary: false,
                patch: true,
            },
            3,
        );
        assert_eq!(layout.stack, Some(Rect::new(0, 0, 100, 5)));
        assert_eq!(layout.patch, Some(Rect::new(0, 5, 100, 31)));
    }

    #[test]
    fn dashboard_layout_expands_stack_when_summary_and_patch_are_hidden() {
        let layout = dashboard_layout(
            Rect::new(0, 0, 100, 40),
            PaneVisibility {
                stack: true,
                summary: false,
                patch: false,
            },
            9,
        );

        assert_eq!(layout.stack, Some(Rect::new(0, 0, 100, 36)));
        assert_eq!(layout.summary, None);
        assert_eq!(layout.patch, None);
        assert_eq!(layout.status, Rect::new(0, 36, 100, 4));
    }

    #[test]
    fn dashboard_layout_expands_stack_and_summary_when_patch_is_hidden() {
        let layout = dashboard_layout(
            Rect::new(0, 0, 100, 40),
            PaneVisibility {
                stack: true,
                summary: true,
                patch: false,
            },
            9,
        );
        let stack = layout.stack.expect("stack pane");
        let summary = layout.summary.expect("summary pane");

        assert_eq!(stack.width, 100);
        assert_eq!(summary.width, 100);
        assert_eq!(summary.y, 26);
        assert_eq!(summary.height, 10);
        assert_eq!(layout.patch, None);
    }

    #[test]
    fn tree_prefix_root_column() {
        // Column 0, max 0: marker + circle + 2 padding chars.
        assert_eq!(build_tree_prefix(0, 0, false), " ○  ");
        assert_eq!(build_tree_prefix(0, 0, true), "▸○  ");
    }

    #[test]
    fn tree_prefix_nested_column() {
        // Column 2, max 2: marker + ancestor pipes + circle + padding.
        assert_eq!(build_tree_prefix(2, 2, false), " │ │ ○  ");
        // Column 1, max 2: shallower branch gets more trailing padding.
        assert_eq!(build_tree_prefix(1, 2, true), "▸│ ○    ");
    }

    #[test]
    fn tree_prefix_padding_aligns_to_max_column() {
        // All rows at different depths should produce the same visual
        // width so branch names start in the same column.
        let w0 = build_tree_prefix(0, 2, false).chars().count();
        let w1 = build_tree_prefix(1, 2, false).chars().count();
        let w2 = build_tree_prefix(2, 2, false).chars().count();
        assert_eq!(w0, w1);
        assert_eq!(w1, w2);
    }
}
