use crate::tui::app::{App, BranchDisplay, FocusedPane};
use crate::tui::patch::{PatchRow, RowKind};
use crate::tui::widgets::details::truncate_middle;
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

/// Render the diff panel (right side)
pub fn render_diff(f: &mut Frame, app: &App, area: Rect) {
    let branch = app.selected_branch();
    let is_focused = app.focused_pane == FocusedPane::Diff;

    let title = if let Some(b) = branch {
        if let Some(parent) = &b.parent {
            format!(" [3] Patch: {} ← {} ", b.name, parent)
        } else {
            format!(" [3] {} ", b.name)
        }
    } else {
        " [3] Patch ".to_string()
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

    let block = crate::tui::ui::rounded_block()
        .title(Span::styled(title, title_style))
        .border_style(Style::default().fg(border_color));
    let inner = block.inner(area);
    f.render_widget(block, area);

    let header_lines = build_diff_header(app);
    let header_height = header_lines.len().max(1) as u16;
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(header_height), Constraint::Min(1)])
        .split(inner);

    f.render_widget(Paragraph::new(header_lines), chunks[0]);
    let height = chunks[1].height as usize;
    app.patch_viewport_height.set(height);
    f.render_widget(
        Paragraph::new(build_patch_lines(app, branch, height)),
        chunks[1],
    );
}

/// One summary line: totals plus which file the scroll position is in.
fn build_diff_header(app: &App) -> Vec<Line<'static>> {
    if app.diff_stat.is_empty() {
        let (text, color) = if app.is_selected_diff_loading() {
            ("Loading file summary...", Color::Yellow)
        } else {
            ("No file summary available", Color::DarkGray)
        };
        return vec![Line::from(Span::styled(text, Style::default().fg(color)))];
    }

    let total_add: usize = app.diff_stat.iter().map(|s| s.additions).sum();
    let total_del: usize = app.diff_stat.iter().map(|s| s.deletions).sum();
    let mut spans = vec![
        Span::styled(
            format!("{} files", app.diff_stat.len()),
            Style::default().fg(Color::White),
        ),
        Span::raw("  "),
        Span::styled(format!("+{}", total_add), Style::default().fg(Color::Green)),
        Span::raw(" "),
        Span::styled(format!("-{}", total_del), Style::default().fg(Color::Red)),
    ];
    if let Some(file) = app.patch.file_at(app.diff_scroll) {
        let path = &app.patch.rows[app.patch.files[file]].text;
        spans.push(Span::styled("  │  ", Style::default().fg(Color::DarkGray)));
        spans.push(Span::styled(
            format!("{}/{} ", file + 1, app.patch.files.len()),
            Style::default().fg(Color::DarkGray),
        ));
        spans.push(Span::styled(
            truncate_middle(path, 48),
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        ));
    }
    vec![Line::from(spans)]
}

fn build_patch_lines(
    app: &App,
    branch: Option<&BranchDisplay>,
    visible_height: usize,
) -> Vec<Line<'static>> {
    if app.patch.rows.is_empty() {
        let (text, color) = if app.is_selected_diff_loading() {
            ("Loading patch in the background...", Color::Yellow)
        } else if branch.map(|b| b.is_trunk).unwrap_or(true) {
            ("No patch for trunk", Color::DarkGray)
        } else {
            ("No changes in this branch", Color::DarkGray)
        };
        return vec![Line::from(Span::styled(text, Style::default().fg(color)))];
    }

    let digits = app.patch.max_line_number.to_string().len().max(3);
    visible_rows(&app.patch.rows, app.diff_scroll, visible_height)
        .map(|row| render_row(row, digits))
        .collect()
}

const ADD_EMPHASIS: Color = Color::Indexed(22);
const DEL_EMPHASIS: Color = Color::Indexed(52);

fn render_row(row: &PatchRow, digits: usize) -> Line<'static> {
    let number = |n: Option<usize>| match n {
        Some(n) => format!("{n:>digits$}"),
        None => " ".repeat(digits),
    };
    let gutter_style = Style::default().fg(Color::DarkGray);

    match row.kind {
        RowKind::File => Line::from(vec![
            Span::styled("▌ ", Style::default().fg(Color::Yellow)),
            Span::styled(
                row.text.clone(),
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ),
        ]),
        RowKind::Meta => Line::from(Span::styled(
            format!("  {}", row.text),
            Style::default()
                .fg(Color::DarkGray)
                .add_modifier(Modifier::ITALIC),
        )),
        RowKind::Hunk => Line::from(vec![
            Span::styled(
                format!("{} ", "┄".repeat(digits * 2 + 2)),
                Style::default().fg(Color::DarkGray),
            ),
            Span::styled(row.text.clone(), Style::default().fg(Color::Cyan)),
        ]),
        RowKind::Add | RowKind::Del | RowKind::Context => {
            let (sign, color, emphasis_bg) = match row.kind {
                RowKind::Add => ("+", Color::Green, ADD_EMPHASIS),
                RowKind::Del => ("-", Color::Red, DEL_EMPHASIS),
                _ => (" ", Color::Reset, Color::Reset),
            };
            let base = Style::default().fg(color);
            let mut spans = vec![
                Span::styled(
                    format!("{} {} │", number(row.old), number(row.new)),
                    gutter_style,
                ),
                Span::styled(sign, base),
            ];
            match row.emphasis {
                Some((start, end)) => {
                    let chars: Vec<char> = row.text.chars().collect();
                    let part = |a: usize, b: usize| chars[a..b].iter().collect::<String>();
                    spans.push(Span::styled(part(0, start), base));
                    spans.push(Span::styled(
                        part(start, end),
                        base.bg(emphasis_bg).add_modifier(Modifier::BOLD),
                    ));
                    spans.push(Span::styled(part(end, chars.len()), base));
                }
                None => spans.push(Span::styled(row.text.clone(), base)),
            }
            Line::from(spans)
        }
    }
}

fn visible_rows(
    rows: &[PatchRow],
    scroll: usize,
    visible_height: usize,
) -> impl Iterator<Item = &PatchRow> {
    rows.iter().skip(scroll).take(visible_height.max(1))
}

#[cfg(test)]
mod tests {
    use super::{render_row, visible_rows};
    use crate::tui::patch::{PatchRow, RowKind};

    fn row(text: &str) -> PatchRow {
        PatchRow {
            kind: RowKind::Context,
            old: Some(1),
            new: Some(1),
            text: text.to_string(),
            emphasis: None,
        }
    }

    #[test]
    fn visible_rows_limits_rendering_to_viewport_height() {
        let rows = ["a", "b", "c", "d"].map(row);
        let visible: Vec<_> = visible_rows(&rows, 1, 2).map(|r| r.text.as_str()).collect();
        assert_eq!(visible, vec!["b", "c"]);
    }

    #[test]
    fn visible_rows_keeps_one_line_for_zero_height_area() {
        let rows = ["a", "b"].map(row);
        let visible: Vec<_> = visible_rows(&rows, 0, 0).map(|r| r.text.as_str()).collect();
        assert_eq!(visible, vec!["a"]);
    }

    #[test]
    fn changed_words_render_as_a_separate_span() {
        let mut added = row("let x = 22;");
        added.kind = RowKind::Add;
        added.old = None;
        added.emphasis = Some((8, 10));
        let line = render_row(&added, 2);
        let texts: Vec<_> = line.spans.iter().map(|s| s.content.as_ref()).collect();
        assert_eq!(texts, vec!["    1 │", "+", "let x = ", "22", ";"]);
    }
}
