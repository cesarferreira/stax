mod app;
pub mod board;
mod event;
mod keymap;
mod patch;
pub mod pr_browse;
pub mod ready;
pub mod split;
pub mod split_hunk;
pub(crate) mod ui;
mod widgets;
pub mod worktree;

use app::{
    App, ConfirmAction, FocusedPane, InputAction, Mode, PendingAction, PendingCommand, TuiPane,
};
use event::{KeyAction, KeyContext, poll_event};
use keymap::StaxCommand;

use crate::application::{
    OperationErrorKind, OperationEvent, OperationOutcome, OperationReporter, OperationRequest,
    OperationStage, PullRequestMode, RestackScope, execute_repository_operation,
};
use crate::commands::open::{browser_open_failed_message, try_open_url_in_browser};
use crate::git::GitRepo;
use anyhow::Result;
use crossterm::{
    event::{
        DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEvent, KeyModifiers,
        MouseButton, MouseEvent, MouseEventKind,
    },
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use ratatui::{Terminal, backend::CrosstermBackend, layout::Rect};
use std::io;
use std::io::Write;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TuiOperationStatus {
    pub request: Option<OperationRequest>,
    pub stage: Option<OperationStage>,
    pub completed: usize,
    pub total: Option<usize>,
    pub branch: Option<String>,
    pub message: String,
}

pub struct TuiOperationReporter<'a> {
    status: &'a mut TuiOperationStatus,
}

impl OperationReporter for TuiOperationReporter<'_> {
    fn report(&mut self, event: OperationEvent) {
        match event {
            OperationEvent::Started(request) => {
                self.status.request = Some(request);
                self.status.stage = Some(OperationStage::Validating);
                self.status.completed = 0;
                self.status.total = None;
                self.status.branch = None;
                self.status.message = "Validating repository".into();
            }
            OperationEvent::Progress(progress) => {
                self.status.stage = Some(progress.stage);
                self.status.completed = progress.completed;
                self.status.total = progress.total;
                self.status.branch = progress.branch;
                self.status.message = progress.message;
            }
            OperationEvent::Completed(_) | OperationEvent::Failed(_) => {}
        }
    }
}

/// Prints operation progress on stderr while the dashboard is suspended, so
/// long restacks and submits show what they are doing instead of a frozen screen.
struct ProgressPrinter<'a> {
    inner: TuiOperationReporter<'a>,
    started: std::time::Instant,
}

impl OperationReporter for ProgressPrinter<'_> {
    fn report(&mut self, event: OperationEvent) {
        if let OperationEvent::Progress(progress) = &event {
            let count = progress
                .total
                .map(|total| format!(" ({}/{})", progress.completed, total))
                .unwrap_or_default();
            eprintln!(
                "  › {}{}  {:.1}s",
                progress.message,
                count,
                self.started.elapsed().as_secs_f32()
            );
        }
        self.inner.report(event);
    }
}

/// What the dashboard shows when it comes back after running a command.
#[derive(Debug, Default)]
struct CommandResult {
    message: Option<String>,
    offer_undo: bool,
}

/// Run the TUI
pub fn run() -> Result<()> {
    let mut result = CommandResult::default();
    let mut preferred_selection = None;

    loop {
        let outcome = run_once(std::mem::take(&mut result), preferred_selection.take())?;
        match outcome {
            TuiOutcome::Quit => return Ok(()),
            TuiOutcome::Command(command) => {
                preferred_selection = command.preferred_selection.clone();
                result = execute_pending_command(&command)?;
                // Any operation or handed-off command can stop mid-rebase. The dashboard
                // cannot load on that detached HEAD, so settle it here before returning.
                while needs_rebase_prompt(&result, current_rebase_in_progress()) {
                    match resolve_stopped_rebase(&result)? {
                        Some(next) => result = next,
                        None => return Ok(()),
                    }
                }
            }
        }
    }
}

fn needs_rebase_prompt(result: &CommandResult, rebase_in_progress: bool) -> bool {
    result.offer_undo || rebase_in_progress
}

fn current_rebase_in_progress() -> bool {
    GitRepo::open()
        .ok()
        .and_then(|repo| repo.rebase_in_progress().ok())
        .unwrap_or(false)
}

/// Offers undo/abort for a stopped rebase. Returns the result to show next, or
/// `None` when the user leaves the dashboard to resolve conflicts by hand.
fn resolve_stopped_rebase(result: &CommandResult) -> Result<Option<CommandResult>> {
    if let Some(message) = &result.message {
        eprintln!("{message}");
    }
    eprintln!("A rebase stopped on conflicts.");
    let choice = dialoguer::Select::with_theme(&dialoguer::theme::ColorfulTheme::default())
        .with_prompt("What now?")
        .items([
            "Undo the whole operation (stax undo)",
            "Abort just the rebase (stax abort)",
            "Exit and resolve the conflicts by hand",
        ])
        .default(2)
        .interact_opt()
        .ok()
        .flatten();
    match choice {
        Some(0) => run_stax_command(StaxCommand::Undo).map(Some),
        Some(1) => run_stax_command(StaxCommand::Abort).map(Some),
        _ => {
            eprintln!(
                "Resolve the conflicts, `git add` them, then run `stax continue` (or `stax abort`)."
            );
            Ok(None)
        }
    }
}

enum TuiOutcome {
    Quit,
    Command(PendingCommand),
}

fn run_once(previous: CommandResult, preferred_selection: Option<String>) -> Result<TuiOutcome> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    // Create app state
    let result = App::new(previous.message, preferred_selection)
        .and_then(|mut app| run_app(&mut terminal, &mut app));

    // Restore terminal
    disable_raw_mode()?;
    execute!(
        terminal.backend_mut(),
        DisableMouseCapture,
        LeaveAlternateScreen
    )?;
    terminal.show_cursor()?;

    result
}

/// Main event loop
fn run_app(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut App,
) -> Result<TuiOutcome> {
    loop {
        // Refresh if needed
        if app.needs_refresh {
            app.refresh_branches()?;
        }

        // Clear stale status messages
        app.clear_stale_status();

        // Draw
        terminal.draw(|f| ui::render(f, app))?;

        // Handle events
        let event = poll_event(Duration::from_millis(100))?;
        if let Some(Event::Mouse(mouse)) = event {
            let size = terminal.size()?;
            handle_mouse(app, mouse, Rect::new(0, 0, size.width, size.height));
        }
        if let Some(Event::Key(key)) = event {
            log_key_event(app, &key);
            match &app.mode {
                Mode::Input(input_action) => {
                    let input_action = input_action.clone();
                    handle_input_key(app, key, &input_action)?;
                }
                Mode::Search => {
                    handle_search_key(app, key)?;
                }
                Mode::MovePicker => {
                    handle_move_picker_key(app, key)?;
                }
                Mode::Palette => {
                    handle_palette_key(app, key)?;
                }
                _ => {
                    let context = match app.mode {
                        Mode::Normal => KeyContext::Normal,
                        Mode::Search => KeyContext::Search,
                        Mode::Help => KeyContext::Help,
                        Mode::Confirm(_) => KeyContext::Confirm,
                        Mode::Input(_) => KeyContext::Input,
                        Mode::Reorder => KeyContext::Reorder,
                        Mode::MovePicker | Mode::Palette => KeyContext::MovePicker,
                    };
                    let action = KeyAction::from_key(key, context);
                    handle_action(app, action)?;
                }
            }
        }

        if app.should_quit {
            if let Some(command) = app.pending_command.take() {
                return Ok(TuiOutcome::Command(command));
            }
            return Ok(TuiOutcome::Quit);
        }

        app.refresh_background();
    }
}

/// Handle a key action
fn handle_action(app: &mut App, action: KeyAction) -> Result<()> {
    match &app.mode {
        Mode::Normal => handle_normal_action(app, action)?,
        Mode::Search => handle_search_action(app, action)?,
        Mode::Help => handle_help_action(app, action),
        Mode::Confirm(confirm_action) => {
            let confirm_action = confirm_action.clone();
            handle_confirm_action(app, action, &confirm_action)?;
        }
        Mode::Input(input_action) => {
            let input_action = input_action.clone();
            handle_input_action(app, action, &input_action)?;
        }
        Mode::Reorder => handle_reorder_action(app, action)?,
        // MovePicker and Palette own their keys in dedicated handlers.
        Mode::MovePicker | Mode::Palette => {}
    }
    Ok(())
}

/// Handle actions in normal mode
fn handle_normal_action(app: &mut App, action: KeyAction) -> Result<()> {
    match action {
        KeyAction::Char(c) => {
            if let Some(binding) = keymap::binding_for_char(c) {
                return handle_normal_action(app, binding.action);
            }
        }
        KeyAction::Tab => app.focus_next_visible_pane(),
        KeyAction::PageUp | KeyAction::PageDown => {
            let page = app.patch_viewport_height.get().max(1) as isize;
            let delta = if action == KeyAction::PageUp {
                -page
            } else {
                page
            };
            if app.focused_pane == FocusedPane::Diff {
                app.scroll_diff_by(delta);
            } else {
                let target = app.selected_index as isize + delta.signum() * 10;
                app.select_index(target.max(0) as usize);
            }
        }
        KeyAction::Top | KeyAction::Bottom => {
            let top = action == KeyAction::Top;
            if app.focused_pane == FocusedPane::Diff {
                app.diff_scroll = if top {
                    0
                } else {
                    app.total_diff_lines().saturating_sub(1)
                };
            } else {
                app.select_index(if top { 0 } else { usize::MAX });
            }
        }
        KeyAction::NextFile => app.jump_file(true),
        KeyAction::PrevFile => app.jump_file(false),
        KeyAction::CheckoutParent => match app.parent_of_current() {
            Some(parent) => queue_operation(app, OperationRequest::Checkout { branch: parent }),
            None => app.set_status("Already at the bottom of the stack"),
        },
        KeyAction::CheckoutChild => {
            let children = app.children_of_current();
            match children.as_slice() {
                [] => app.set_status("Already at the top of the stack"),
                [child] => {
                    let branch = child.clone();
                    queue_operation(app, OperationRequest::Checkout { branch });
                }
                [first, ..] => {
                    let first = first.clone();
                    app.select_branch(&first);
                    app.set_status(format!(
                        "{} child branches — pick one and press Enter",
                        children.len()
                    ));
                }
            }
        }
        KeyAction::Palette => {
            app.palette_query.clear();
            app.palette_selected = 0;
            app.mode = Mode::Palette;
        }
        KeyAction::Run(command) => app.queue_stax_command(command),
        KeyAction::ToggleStackPane => app.toggle_pane_visibility(TuiPane::Stack),
        KeyAction::ToggleSummaryPane => app.toggle_pane_visibility(TuiPane::Summary),
        KeyAction::TogglePatchPane => app.toggle_pane_visibility(TuiPane::Patch),
        KeyAction::Up => match app.focused_pane {
            FocusedPane::Stack | FocusedPane::Summary => app.select_previous(),
            FocusedPane::Diff => app.scroll_diff_by(-1),
        },
        KeyAction::Down => match app.focused_pane {
            FocusedPane::Stack | FocusedPane::Summary => app.select_next(),
            FocusedPane::Diff => app.scroll_diff_by(1),
        },
        KeyAction::Enter => {
            if let Some(branch) = app.selected_branch()
                && !branch.is_current
            {
                let name = branch.name.clone();
                queue_operation(
                    app,
                    OperationRequest::Checkout {
                        branch: name.clone(),
                    },
                );
            }
        }
        KeyAction::Quit | KeyAction::Escape => app.should_quit = true,
        KeyAction::Search => {
            app.mode = Mode::Search;
            app.search_query.clear();
            app.update_search();
        }
        KeyAction::Help => {
            app.help_scroll = 0;
            app.mode = Mode::Help;
        }
        KeyAction::Restack => {
            if let Some(branch) = app.selected_branch() {
                if branch.needs_restack && !branch.is_trunk {
                    let name = branch.name.clone();
                    app.mode = Mode::Confirm(ConfirmAction::Restack(name));
                } else if branch.is_trunk {
                    app.set_status("Cannot restack trunk branch");
                } else {
                    app.set_status("Branch doesn't need restacking");
                }
            }
        }
        KeyAction::RestackAll => {
            app.mode = Mode::Confirm(ConfirmAction::RestackAll);
        }
        KeyAction::Submit => {
            queue_operation(
                app,
                OperationRequest::SubmitStack {
                    new_pull_requests: PullRequestMode::Draft,
                },
            );
        }
        KeyAction::OpenPr => {
            if let Some(branch) = app.selected_branch() {
                if !branch.is_trunk {
                    let name = branch.name.clone();
                    queue_operation(
                        app,
                        OperationRequest::ResolvePullRequestUrl { branch: name },
                    );
                } else {
                    app.set_status("No PR for trunk branch");
                }
            }
        }
        KeyAction::NewBranch => {
            app.input_buffer.clear();
            app.input_cursor = 0;
            app.mode = Mode::Input(InputAction::NewBranch);
        }
        KeyAction::Rename => {
            if let Some(branch) = app.selected_branch() {
                if branch.is_trunk {
                    app.set_status("Cannot rename trunk branch");
                } else if !branch.is_current {
                    app.set_status("Switch to branch first to rename it");
                } else {
                    app.input_buffer = branch.name.clone();
                    app.input_cursor = app.input_buffer.len();
                    app.mode = Mode::Input(InputAction::Rename);
                }
            }
        }
        KeyAction::Delete => {
            if let Some(branch) = app.selected_branch() {
                if branch.is_trunk {
                    app.set_status("Cannot delete trunk branch");
                } else if branch.is_current {
                    app.set_status("Cannot delete current branch");
                } else {
                    let name = branch.name.clone();
                    app.mode = Mode::Confirm(ConfirmAction::Delete(name));
                }
            }
        }
        KeyAction::ReorderMode => {
            if app.init_reorder_state() {
                app.mode = Mode::Reorder;
            }
        }
        KeyAction::MovePicker => {
            if let Err(msg) = app.init_move_picker() {
                app.set_status(msg);
            }
        }
        _ => {}
    }
    Ok(())
}

/// Handle actions in search mode
fn handle_search_action(app: &mut App, action: KeyAction) -> Result<()> {
    match action {
        KeyAction::Escape => {
            app.mode = Mode::Normal;
            app.search_query.clear();
            app.filtered_indices.clear();
            app.select_current_branch();
        }
        KeyAction::Enter => {
            if let Some(branch) = app.selected_branch() {
                if !branch.is_current {
                    let name = branch.name.clone();
                    app.mode = Mode::Normal;
                    queue_operation(app, OperationRequest::Checkout { branch: name });
                } else {
                    app.mode = Mode::Normal;
                }
            }
        }
        KeyAction::Up => app.select_previous(),
        KeyAction::Down => app.select_next(),
        KeyAction::Char(c) => {
            app.search_query.push(c);
            app.update_search();
        }
        KeyAction::Backspace => {
            app.search_query.pop();
            app.update_search();
        }
        _ => {}
    }
    Ok(())
}

/// Key handler for `Mode::MovePicker`. Mirrors `handle_search_key` (chars
/// feed the query, Up/Down navigate, Enter confirms, Esc cancels) but on
/// Enter it queues `upstack onto <target>` instead of checkout.
fn handle_move_picker_key(app: &mut App, key: KeyEvent) -> Result<()> {
    if is_ctrl_c(&key) {
        app.should_quit = true;
        return Ok(());
    }

    match key.code {
        KeyCode::Esc => {
            app.clear_move_picker();
            app.mode = Mode::Normal;
        }
        KeyCode::Enter => {
            let Some(target) = app.move_picker_current().map(str::to_string) else {
                app.set_status("No candidate selected");
                return Ok(());
            };
            let source = app.move_picker_source.clone();
            app.clear_move_picker();
            app.mode = Mode::Normal;
            queue_operation(
                app,
                OperationRequest::MoveSubtree {
                    source,
                    new_parent: target,
                    auto_stash: false,
                },
            );
        }
        KeyCode::Up => app.move_picker_select_previous(),
        KeyCode::Down => app.move_picker_select_next(),
        KeyCode::Char(c) => {
            app.move_picker_query.push(c);
            app.move_picker_on_query_change();
        }
        KeyCode::Backspace => {
            app.move_picker_query.pop();
            app.move_picker_on_query_change();
        }
        _ => {}
    }
    Ok(())
}

fn handle_search_key(app: &mut App, key: KeyEvent) -> Result<()> {
    if is_ctrl_c(&key) {
        app.should_quit = true;
        return Ok(());
    }

    match key.code {
        KeyCode::Esc => {
            app.mode = Mode::Normal;
            app.search_query.clear();
            app.filtered_indices.clear();
            app.select_current_branch();
        }
        KeyCode::Enter => {
            if let Some(branch) = app.selected_branch() {
                if !branch.is_current {
                    let name = branch.name.clone();
                    app.mode = Mode::Normal;
                    queue_operation(app, OperationRequest::Checkout { branch: name });
                } else {
                    app.mode = Mode::Normal;
                }
            }
        }
        KeyCode::Up => app.select_previous(),
        KeyCode::Down => app.select_next(),
        KeyCode::Char(c) => {
            app.search_query.push(c);
            app.update_search();
        }
        KeyCode::Backspace => {
            app.search_query.pop();
            app.update_search();
        }
        _ => {}
    }
    Ok(())
}

/// Handle actions in help mode: motion keys scroll, anything else closes.
fn handle_help_action(app: &mut App, action: KeyAction) {
    match action {
        KeyAction::Up | KeyAction::Char('k') => app.help_scroll = app.help_scroll.saturating_sub(1),
        KeyAction::Down | KeyAction::Char('j') => {
            app.help_scroll = (app.help_scroll + 1).min(ui::help_line_count().saturating_sub(1))
        }
        KeyAction::PageUp => app.help_scroll = app.help_scroll.saturating_sub(10),
        KeyAction::PageDown => {
            app.help_scroll = (app.help_scroll + 10).min(ui::help_line_count().saturating_sub(1))
        }
        _ => app.mode = Mode::Normal,
    }
}

/// Palette: chars filter, arrows select, Enter runs the action as if its key was pressed.
fn handle_palette_key(app: &mut App, key: KeyEvent) -> Result<()> {
    if is_ctrl_c(&key) {
        app.should_quit = true;
        return Ok(());
    }
    let matches = keymap::palette_matches(&app.palette_query);
    match key.code {
        KeyCode::Esc => app.mode = Mode::Normal,
        KeyCode::Enter => {
            app.mode = Mode::Normal;
            if let Some(binding) = matches.get(app.palette_selected) {
                return handle_normal_action(app, binding.action);
            }
        }
        KeyCode::Up => app.palette_selected = app.palette_selected.saturating_sub(1),
        KeyCode::Down => {
            app.palette_selected = (app.palette_selected + 1).min(matches.len().saturating_sub(1))
        }
        KeyCode::Char(c) => {
            app.palette_query.push(c);
            app.palette_selected = 0;
        }
        KeyCode::Backspace => {
            app.palette_query.pop();
            app.palette_selected = 0;
        }
        _ => {}
    }
    Ok(())
}

/// Wheel scrolls the pane under the pointer; a click focuses it and selects a stack row.
fn handle_mouse(app: &mut App, mouse: MouseEvent, area: Rect) {
    if app.mode != Mode::Normal {
        return;
    }
    let layout = ui::dashboard_layout(area, app.pane_visibility, app.branches.len());
    let hit = |rect: Option<Rect>| {
        rect.filter(|r| {
            mouse.column >= r.x
                && mouse.column < r.x + r.width
                && mouse.row >= r.y
                && mouse.row < r.y + r.height
        })
    };
    let stack = hit(layout.stack);
    let patch = hit(layout.patch);
    let summary = hit(layout.summary);

    match mouse.kind {
        MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
            let delta = if mouse.kind == MouseEventKind::ScrollUp {
                -3
            } else {
                3
            };
            if patch.is_some() {
                app.scroll_diff_by(delta);
            } else if stack.is_some() || summary.is_some() {
                if delta < 0 {
                    app.select_previous();
                } else {
                    app.select_next();
                }
            }
        }
        MouseEventKind::Down(MouseButton::Left) => {
            if let Some(rect) = stack {
                app.focused_pane = FocusedPane::Stack;
                // Row 0 is the border; the list starts at the frame's scroll offset.
                if mouse.row > rect.y && mouse.row < rect.y + rect.height - 1 {
                    let index = app.stack_list_offset.get() + (mouse.row - rect.y - 1) as usize;
                    if index < app.branches.len() {
                        app.select_index(index);
                    }
                }
            } else if patch.is_some() {
                app.focused_pane = FocusedPane::Diff;
            } else if let Some(rect) = summary {
                app.focused_pane = FocusedPane::Summary;
                let link = app.selected_branch().and_then(|branch| {
                    let link = crate::tui::widgets::details::pr_link(app, branch, rect)?;
                    link.contains(ratatui::layout::Position::new(mouse.column, mouse.row))
                        .then(|| branch.name.clone())
                });
                if let Some(branch) = link {
                    queue_operation(app, OperationRequest::ResolvePullRequestUrl { branch });
                }
            }
        }
        _ => {}
    }
}

/// Handle actions in reorder mode
fn handle_reorder_action(app: &mut App, action: KeyAction) -> Result<()> {
    match action {
        KeyAction::Escape => {
            // Cancel reorder, discard changes
            app.clear_reorder_state();
            app.mode = Mode::Normal;
            app.set_status("Reorder cancelled");
        }
        KeyAction::Enter => {
            // Confirm changes
            if app.reorder_has_changes() {
                app.mode = Mode::Confirm(ConfirmAction::ApplyReorder);
            } else {
                app.clear_reorder_state();
                app.mode = Mode::Normal;
                app.set_status("No changes to apply");
            }
        }
        KeyAction::MoveUp => {
            app.reorder_move_up();
        }
        KeyAction::MoveDown => {
            app.reorder_move_down();
        }
        KeyAction::Up => {
            // Navigate selection up (without moving branch)
            app.select_previous();
        }
        KeyAction::Down => {
            // Navigate selection down (without moving branch)
            app.select_next();
        }
        _ => {}
    }
    Ok(())
}

/// Handle actions in confirm mode
fn handle_confirm_action(
    app: &mut App,
    action: KeyAction,
    confirm_action: &ConfirmAction,
) -> Result<()> {
    match action {
        KeyAction::Char('y') | KeyAction::Char('Y') => {
            match confirm_action {
                ConfirmAction::Delete(branch) => {
                    queue_operation(
                        app,
                        OperationRequest::DeleteBranch {
                            branch: branch.clone(),
                            force: true,
                        },
                    );
                }
                ConfirmAction::Restack(branch) => {
                    queue_operation(
                        app,
                        OperationRequest::Restack {
                            scope: RestackScope::StackContaining(branch.clone()),
                            auto_stash: false,
                        },
                    );
                }
                ConfirmAction::RestackAll => {
                    queue_operation(
                        app,
                        OperationRequest::Restack {
                            scope: RestackScope::All,
                            auto_stash: false,
                        },
                    );
                }
                ConfirmAction::ApplyReorder => {
                    apply_reorder_changes(app)?;
                }
            }
            app.mode = Mode::Normal;
            app.needs_refresh = true;
        }
        KeyAction::Char('n') | KeyAction::Char('N') | KeyAction::Escape => {
            // For ApplyReorder, go back to Reorder mode instead of Normal
            if matches!(confirm_action, ConfirmAction::ApplyReorder) {
                app.mode = Mode::Reorder;
            } else {
                app.mode = Mode::Normal;
            }
        }
        _ => {}
    }
    Ok(())
}

/// Handle actions in input mode
fn handle_input_action(app: &mut App, action: KeyAction, input_action: &InputAction) -> Result<()> {
    match action {
        KeyAction::Escape => {
            app.mode = Mode::Normal;
            app.input_buffer.clear();
            app.input_cursor = 0;
        }
        KeyAction::Enter => {
            let input = app.input_buffer.trim().to_string();
            if input.is_empty() {
                app.set_status("Name cannot be empty");
            } else {
                match input_action {
                    InputAction::Rename => {
                        queue_operation(
                            app,
                            OperationRequest::RenameBranch {
                                branch: app.current_branch.clone(),
                                new_name: input.clone(),
                            },
                        );
                    }
                    InputAction::NewBranch => {
                        queue_operation(
                            app,
                            OperationRequest::CreateBranch {
                                name: input.clone(),
                                parent: app.current_branch.clone(),
                            },
                        );
                    }
                }
                app.mode = Mode::Normal;
                app.input_buffer.clear();
                app.input_cursor = 0;
            }
        }
        KeyAction::Left => {
            if app.input_cursor > 0 {
                app.input_cursor -= 1;
            }
        }
        KeyAction::Right => {
            if app.input_cursor < app.input_buffer.len() {
                app.input_cursor += 1;
            }
        }
        KeyAction::Home => {
            app.input_cursor = 0;
        }
        KeyAction::End => {
            app.input_cursor = app.input_buffer.len();
        }
        KeyAction::Char(c) => {
            app.input_buffer.insert(app.input_cursor, c);
            app.input_cursor += 1;
        }
        KeyAction::Backspace if app.input_cursor > 0 => {
            app.input_cursor -= 1;
            app.input_buffer.remove(app.input_cursor);
        }
        _ => {}
    }
    Ok(())
}

fn handle_input_key(app: &mut App, key: KeyEvent, input_action: &InputAction) -> Result<()> {
    if is_ctrl_c(&key) {
        app.should_quit = true;
        return Ok(());
    }

    match key.code {
        KeyCode::Esc => {
            app.mode = Mode::Normal;
            app.input_buffer.clear();
            app.input_cursor = 0;
        }
        KeyCode::Enter => {
            let input = app.input_buffer.trim().to_string();
            if input.is_empty() {
                app.set_status("Name cannot be empty");
            } else {
                match input_action {
                    InputAction::Rename => {
                        queue_operation(
                            app,
                            OperationRequest::RenameBranch {
                                branch: app.current_branch.clone(),
                                new_name: input.clone(),
                            },
                        );
                    }
                    InputAction::NewBranch => {
                        queue_operation(
                            app,
                            OperationRequest::CreateBranch {
                                name: input.clone(),
                                parent: app.current_branch.clone(),
                            },
                        );
                    }
                }
                app.mode = Mode::Normal;
                app.input_buffer.clear();
                app.input_cursor = 0;
            }
        }
        KeyCode::Left => {
            if app.input_cursor > 0 {
                app.input_cursor -= 1;
            }
        }
        KeyCode::Right => {
            if app.input_cursor < app.input_buffer.len() {
                app.input_cursor += 1;
            }
        }
        KeyCode::Home => {
            app.input_cursor = 0;
        }
        KeyCode::End => {
            app.input_cursor = app.input_buffer.len();
        }
        KeyCode::Char(c) => {
            app.input_buffer.insert(app.input_cursor, c);
            app.input_cursor += 1;
        }
        KeyCode::Backspace if app.input_cursor > 0 => {
            app.input_cursor -= 1;
            app.input_buffer.remove(app.input_cursor);
        }
        _ => {}
    }
    Ok(())
}

fn is_ctrl_c(key: &KeyEvent) -> bool {
    key.modifiers.contains(KeyModifiers::CONTROL) && matches!(key.code, KeyCode::Char('c'))
}

fn log_key_event(app: &App, key: &KeyEvent) {
    let Ok(path) = std::env::var("STAX_TUI_KEYLOG") else {
        return;
    };

    let mode = match &app.mode {
        Mode::Normal => "normal",
        Mode::Search => "search",
        Mode::Help => "help",
        Mode::Confirm(_) => "confirm",
        Mode::Input(_) => "input",
        Mode::Reorder => "reorder",
        Mode::MovePicker => "move_picker",
        Mode::Palette => "palette",
    };

    let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    else {
        return;
    };

    let _ = writeln!(
        file,
        "mode={} code={:?} mods={:?} kind={:?} state={:?}",
        mode, key.code, key.modifiers, key.kind, key.state
    );
}

fn queue_operation(app: &mut App, request: OperationRequest) {
    app.queue_operation(request);
}

fn execute_pending_command(command: &PendingCommand) -> Result<CommandResult> {
    match &command.action {
        PendingAction::Operation(request) => {
            let repo = GitRepo::open()?;
            let workdir = repo.workdir()?.to_path_buf();
            drop(repo);
            execute_pending_operation(&workdir, request.clone())
        }
        PendingAction::Run(stax_command) => run_stax_command(*stax_command),
    }
}

/// Hands the terminal to a `stax` subcommand (the dashboard is already torn down).
fn run_stax_command(command: StaxCommand) -> Result<CommandResult> {
    let label = command.display();
    eprintln!("› {label}");
    let status = std::process::Command::new(std::env::current_exe()?)
        .args(command.args())
        .status();
    let message = match status {
        Ok(status) if status.success() => format!("✓ {label} finished"),
        Ok(status) => match status.code() {
            Some(code) => format!("✗ {label} exited with status {code}"),
            None => format!("✗ {label} was killed by a signal"),
        },
        Err(error) => format!("✗ could not run {label}: {error}"),
    };
    if command.waits_for_enter() {
        eprint!("\nPress Enter to return to stax… ");
        let _ = io::stderr().flush();
        let mut line = String::new();
        let _ = io::stdin().read_line(&mut line);
    }
    Ok(CommandResult {
        message: Some(message),
        offer_undo: false,
    })
}

fn execute_pending_operation(
    workdir: &std::path::Path,
    request: OperationRequest,
) -> Result<CommandResult> {
    let mut status = TuiOperationStatus::default();
    let mut reporter = ProgressPrinter {
        inner: TuiOperationReporter {
            status: &mut status,
        },
        started: std::time::Instant::now(),
    };
    let request_for_error = request.clone();
    let result = execute_repository_operation(workdir, request, &mut reporter);
    let message = |text: String| CommandResult {
        message: Some(text),
        offer_undo: false,
    };
    match result {
        Ok(receipt) => {
            if let OperationOutcome::PullRequestResolved { url, .. } = &receipt.outcome
                && try_open_url_in_browser(url).is_err()
            {
                return Ok(message(format!("✗ {}", browser_open_failed_message(url))));
            }
            Ok(message(format!("✓ {}", receipt.summary)))
        }
        Err(error) => {
            if matches!(
                request_for_error,
                OperationRequest::ResolvePullRequestUrl { .. }
            ) {
                return Ok(message(
                    "✗ No PR for this branch; press s to submit and create one".into(),
                ));
            }
            Ok(CommandResult {
                message: Some(format!("✗ {}; {}", error.primary, error.action)),
                offer_undo: error.kind == OperationErrorKind::RebaseConflict,
            })
        }
    }
}

/// Apply reorder changes - reparent branches and trigger restack (as single transaction)
fn apply_reorder_changes(app: &mut App) -> Result<()> {
    let state = match app.reorder_state.take() {
        Some(s) => s,
        None => {
            app.set_status("No reorder state to apply");
            return Ok(());
        }
    };

    // Check if there are actual changes
    if state.original_chain == state.pending_chain {
        app.set_status("No changes to apply");
        return Ok(());
    }

    let original_order = state
        .original_chain
        .iter()
        .map(|entry| entry.name.clone())
        .collect();
    let proposed_order = state
        .pending_chain
        .iter()
        .map(|entry| entry.name.clone())
        .collect();
    queue_operation(
        app,
        OperationRequest::ReorderStack {
            original_order,
            proposed_order,
            auto_stash: false,
        },
    );
    Ok(())
}

#[cfg(any())]
fn legacy_apply_reorder_changes(app: &mut App) -> Result<()> {
    let reparent_ops = app.get_reparent_operations();
    let branch_word = if reparent_ops.len() == 1 {
        "branch"
    } else {
        "branches"
    };
    app.set_status(format!(
        "Applying reorder ({} {})...",
        reparent_ops.len(),
        branch_word
    ));

    // Collect all affected branches (those being reparented)
    let affected_branches: Vec<String> = reparent_ops.iter().map(|(b, _)| b.clone()).collect();

    // Begin single transaction for entire reorder operation
    let mut tx = Transaction::begin(OpKind::Reorder, &app.repo, true)?;
    tx.plan_branches(&app.repo, &affected_branches)?;
    let summary = PlanSummary {
        branches_to_rebase: affected_branches.len(),
        branches_to_push: 0,
        description: vec![format!(
            "Reorder {} {}",
            affected_branches.len(),
            branch_word
        )],
    };
    tx::print_plan(tx.kind(), &summary, true); // TUI is quiet
    tx.set_plan_summary(summary);
    tx.snapshot()?;

    // Apply each reparent operation directly (update metadata)
    for (branch, new_parent) in &reparent_ops {
        let parent_rev = match app.repo.branch_commit(new_parent) {
            Ok(rev) => rev,
            Err(e) => {
                tx.finish_err(
                    &format!("Failed to get commit for parent {}: {}", new_parent, e),
                    Some("reparent"),
                    Some(branch),
                )?;
                app.set_status(format!("✗ Failed to reparent {}", branch));
                return Ok(());
            }
        };

        let merge_base = app
            .repo
            .merge_base(new_parent, branch)
            .unwrap_or(parent_rev.clone());

        // Read existing metadata or create new
        let existing = BranchMetadata::read(app.repo.inner(), branch)?;
        let updated = if let Some(meta) = existing {
            BranchMetadata {
                parent_branch_name: new_parent.clone(),
                parent_branch_revision: merge_base,
                ..meta
            }
        } else {
            BranchMetadata::new(new_parent, &merge_base)
        };

        if let Err(e) = updated.write(app.repo.inner(), branch) {
            tx.finish_err(
                &format!("Failed to write metadata for {}: {}", branch, e),
                Some("reparent"),
                Some(branch),
            )?;
            app.set_status(format!("✗ Failed to reparent {}", branch));
            return Ok(());
        }
    }

    // Now restack all affected branches (in order from the pending chain)
    let current_branch = app.repo.current_branch()?;

    for (branch, new_parent) in &reparent_ops {
        match app.repo.rebase_branch_onto(branch, new_parent, false) {
            Ok(RebaseResult::Success) => {
                // Update metadata with new parent revision
                if let Some(mut meta) = BranchMetadata::read(app.repo.inner(), branch)? {
                    if let Ok(new_parent_rev) = app.repo.branch_commit(new_parent) {
                        meta.parent_branch_revision = new_parent_rev;
                        let _ = meta.write(app.repo.inner(), branch);
                    }
                }

                // Record after-OID
                let _ = tx.record_after(&app.repo, branch);
            }
            Ok(RebaseResult::Conflict) => {
                tx.finish_err("Rebase conflict", Some("restack"), Some(branch))?;
                app.set_status(format!(
                    "✗ Conflict rebasing {} (stax undo to recover)",
                    branch
                ));
                return Ok(());
            }
            Err(e) => {
                tx.finish_err(
                    &format!("Rebase failed: {}", e),
                    Some("restack"),
                    Some(branch),
                )?;
                app.set_status(format!("✗ Rebase failed for {}", branch));
                return Ok(());
            }
        }
    }

    // Return to original branch
    let _ = app.repo.checkout(&current_branch);

    // Finish transaction successfully
    tx.finish_ok()?;

    app.set_status(format!(
        "✓ Reordered {} {}",
        reparent_ops.len(),
        branch_word
    ));

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::app::tests::{minimal_app, skeleton_branch, test_repo};
    use super::app::{FocusedPane, Mode};
    use super::event::KeyAction;
    use super::{TuiOperationReporter, TuiOperationStatus, app::PendingAction};
    use super::{handle_mouse, handle_normal_action, handle_palette_key};
    use crossterm::event::{
        KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
    };
    use ratatui::layout::Rect;

    fn mouse(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
        MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        }
    }

    fn three_branch_app() -> (tempfile::TempDir, super::App) {
        let (tempdir, repo) = test_repo();
        let app = minimal_app(
            repo,
            vec![
                skeleton_branch("b", Some("main"), false),
                skeleton_branch("a", Some("main"), false),
                skeleton_branch("main", None, true),
            ],
        );
        (tempdir, app)
    }

    #[test]
    fn click_selects_stack_row_and_wheel_scrolls_patch() {
        let (_repo_dir, mut app) = three_branch_app();
        let area = Rect::new(0, 0, 100, 40);
        app.focused_pane = FocusedPane::Diff;

        // Row 0 is the stack border, so row 2 is the second branch.
        handle_mouse(
            &mut app,
            mouse(MouseEventKind::Down(MouseButton::Left), 5, 2),
            area,
        );
        assert_eq!(app.focused_pane, FocusedPane::Stack);
        assert_eq!(app.selected_index, 1);

        let lines: Vec<_> = (0..20)
            .map(|i| crate::application::DiffLine {
                content: if i == 0 {
                    "@@ -1,19 +1,19 @@".into()
                } else {
                    " x".into()
                },
                kind: crate::application::DiffLineKind::Context,
            })
            .collect();
        app.patch = crate::tui::patch::PatchView::build(&lines);
        handle_mouse(&mut app, mouse(MouseEventKind::ScrollDown, 80, 10), area);
        assert_eq!(app.diff_scroll, 3);
        handle_mouse(&mut app, mouse(MouseEventKind::ScrollUp, 80, 10), area);
        assert_eq!(app.diff_scroll, 0);

        // Clicks map through the list's scroll offset; empty space below the list is ignored.
        app.stack_list_offset.set(1);
        handle_mouse(
            &mut app,
            mouse(MouseEventKind::Down(MouseButton::Left), 5, 2),
            area,
        );
        assert_eq!(app.selected_index, 2);
        app.stack_list_offset.set(0);
        handle_mouse(
            &mut app,
            mouse(MouseEventKind::Down(MouseButton::Left), 5, 10),
            area,
        );
        assert_eq!(app.selected_index, 2);
        handle_mouse(
            &mut app,
            mouse(MouseEventKind::Down(MouseButton::Left), 5, 2),
            area,
        );
        assert_eq!(app.selected_index, 1);

        // Mouse is ignored while a modal owns input.
        app.mode = Mode::Help;
        handle_mouse(
            &mut app,
            mouse(MouseEventKind::Down(MouseButton::Left), 5, 1),
            area,
        );
        assert_eq!(app.selected_index, 1);
    }

    fn github_remote() -> crate::remote::RemoteInfo {
        crate::remote::RemoteInfo {
            name: "origin".into(),
            forge: crate::remote::ForgeType::GitHub,
            host: "github.com".into(),
            namespace: "acme".into(),
            repo: "widgets".into(),
            base_url: "https://github.com".into(),
            api_base_url: None,
        }
    }

    #[test]
    fn clicking_summary_pr_link_opens_the_pr() {
        let (_repo_dir, mut app) = three_branch_app();
        app.branches[0].pr_number = Some(42);
        app.set_pr_remote(github_remote());
        let area = Rect::new(0, 0, 100, 40);
        let summary =
            crate::tui::ui::dashboard_layout(area, app.pane_visibility, app.branches.len())
                .summary
                .expect("summary pane");
        let link = crate::tui::widgets::details::pr_link(&app, &app.branches[0], summary)
            .expect("link visible");
        let link_row = link.y;
        let link_end = link.x + link.width;
        assert!(link_end < summary.x + summary.width - 1, "{summary:?}");
        assert!(link_row > summary.y + 2, "{link:?}");

        // Elsewhere in the pane only focuses it.
        handle_mouse(
            &mut app,
            mouse(
                MouseEventKind::Down(MouseButton::Left),
                summary.x + 2,
                summary.y + 2,
            ),
            area,
        );
        assert_eq!(app.focused_pane, FocusedPane::Summary);
        assert!(app.pending_command.is_none());

        // Past the end of the link text on the link row is not the link.
        handle_mouse(
            &mut app,
            mouse(MouseEventKind::Down(MouseButton::Left), link_end, link_row),
            area,
        );
        assert!(app.pending_command.is_none());

        handle_mouse(
            &mut app,
            mouse(
                MouseEventKind::Down(MouseButton::Left),
                link.x + 2,
                link_row,
            ),
            area,
        );
        let pending = app
            .pending_command
            .as_ref()
            .expect("link click queues open");
        assert_eq!(
            pending.action,
            super::PendingAction::Operation(OperationRequest::ResolvePullRequestUrl {
                branch: "b".into()
            })
        );
    }

    #[test]
    fn summary_link_click_is_ignored_without_a_pr() {
        let (_repo_dir, mut app) = three_branch_app();
        app.set_pr_remote(github_remote());
        let area = Rect::new(0, 0, 100, 40);
        let summary =
            crate::tui::ui::dashboard_layout(area, app.pane_visibility, app.branches.len())
                .summary
                .expect("summary pane");
        // No row of the pane opens anything when the branch has no PR.
        for row in summary.y..summary.y + summary.height {
            handle_mouse(
                &mut app,
                mouse(MouseEventKind::Down(MouseButton::Left), summary.x + 3, row),
                area,
            );
        }
        assert!(app.pending_command.is_none());
    }

    #[test]
    fn stopped_rebase_prompt_covers_operations_and_handed_off_commands() {
        let quiet = super::CommandResult::default();
        let conflicted_operation = super::CommandResult {
            message: None,
            offer_undo: true,
        };
        assert!(!super::needs_rebase_prompt(&quiet, false));
        // e.g. `stax sync` run from `f` left a rebase behind.
        assert!(super::needs_rebase_prompt(&quiet, true));
        assert!(super::needs_rebase_prompt(&conflicted_operation, false));
    }

    #[test]
    fn modified_letters_do_not_trigger_actions() {
        use super::event::KeyContext;
        let ctrl_u = KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL);
        assert_eq!(
            KeyAction::from_key(ctrl_u, KeyContext::Normal),
            KeyAction::None
        );
        let alt_f = KeyEvent::new(KeyCode::Char('f'), KeyModifiers::ALT);
        assert_eq!(
            KeyAction::from_key(alt_f, KeyContext::Normal),
            KeyAction::None
        );
        let shift_m = KeyEvent::new(KeyCode::Char('M'), KeyModifiers::SHIFT);
        assert_eq!(
            KeyAction::from_key(shift_m, KeyContext::Normal),
            KeyAction::Char('M')
        );
    }

    #[test]
    fn palette_enter_runs_the_matching_action() {
        let (_repo_dir, mut app) = three_branch_app();
        handle_normal_action(&mut app, KeyAction::Char(':')).unwrap();
        assert_eq!(app.mode, Mode::Palette);
        for c in "undo".chars() {
            handle_palette_key(
                &mut app,
                KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE),
            )
            .unwrap();
        }
        handle_palette_key(&mut app, KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)).unwrap();
        assert_eq!(app.mode, Mode::Normal);
        let command = app.pending_command.expect("undo queued");
        assert_eq!(
            command.action,
            PendingAction::Run(super::keymap::StaxCommand::Undo)
        );
    }

    #[test]
    fn stack_navigation_keys_handle_ends_and_forks() {
        let (_repo_dir, mut app) = three_branch_app();
        handle_normal_action(&mut app, KeyAction::Char('[')).unwrap();
        assert!(app.pending_command.is_none(), "trunk has no parent");

        // main has two children: select the first and ask instead of guessing.
        handle_normal_action(&mut app, KeyAction::Char(']')).unwrap();
        assert!(app.pending_command.is_none());
        assert_eq!(app.selected_index, 0);
        assert!(
            app.status_message
                .as_deref()
                .is_some_and(|m| m.contains("2 child branches"))
        );

        handle_normal_action(&mut app, KeyAction::Char('G')).unwrap();
        assert_eq!(app.selected_index, 2);
        handle_normal_action(&mut app, KeyAction::Char('g')).unwrap();
        assert_eq!(app.selected_index, 0);
    }
    use crate::application::{
        OperationEvent, OperationProgress, OperationReporter, OperationRequest, OperationStage,
        PullRequestMode, RestackScope,
    };

    #[test]
    fn migrated_tui_actions_never_use_legacy_commands() {
        for request in [
            OperationRequest::Checkout {
                branch: "feature".into(),
            },
            OperationRequest::CreateBranch {
                name: "child".into(),
                parent: "feature".into(),
            },
            OperationRequest::RenameBranch {
                branch: "feature".into(),
                new_name: "renamed".into(),
            },
            OperationRequest::DeleteBranch {
                branch: "feature".into(),
                force: true,
            },
            OperationRequest::MoveSubtree {
                source: "feature".into(),
                new_parent: "main".into(),
                auto_stash: false,
            },
            OperationRequest::ReorderStack {
                original_order: vec!["a".into(), "b".into()],
                proposed_order: vec!["b".into(), "a".into()],
                auto_stash: false,
            },
            OperationRequest::Restack {
                scope: RestackScope::StackContaining("feature".into()),
                auto_stash: false,
            },
            OperationRequest::Restack {
                scope: RestackScope::All,
                auto_stash: false,
            },
            OperationRequest::SubmitStack {
                new_pull_requests: PullRequestMode::Draft,
            },
            OperationRequest::ResolvePullRequestUrl {
                branch: "feature".into(),
            },
        ] {
            assert!(matches!(
                PendingAction::Operation(request),
                PendingAction::Operation(_)
            ));
        }
    }

    #[test]
    fn tui_reporter_preserves_submit_stage_order_and_counts() {
        let request = OperationRequest::SubmitStack {
            new_pull_requests: PullRequestMode::Draft,
        };
        let progress = [
            (OperationStage::Preparing, 0, Some(3), None),
            (OperationStage::Pushing, 1, Some(3), Some("base")),
            (OperationStage::Pushing, 2, Some(3), Some("child")),
            (
                OperationStage::UpdatingPullRequests,
                3,
                Some(3),
                Some("tip"),
            ),
        ];
        let mut status = TuiOperationStatus::default();
        let mut reporter = TuiOperationReporter {
            status: &mut status,
        };
        reporter.report(OperationEvent::Started(request.clone()));
        let mut observed = Vec::new();
        for (stage, completed, total, branch) in progress {
            reporter.report(OperationEvent::Progress(OperationProgress {
                stage,
                completed,
                total,
                branch: branch.map(str::to_string),
                message: format!("{stage:?}"),
            }));
            observed.push((
                reporter.status.stage,
                reporter.status.completed,
                reporter.status.total,
            ));
        }
        let before_terminal = reporter.status.clone();

        reporter.report(OperationEvent::Failed(crate::application::OperationError {
            request,
            kind: crate::application::OperationErrorKind::Runtime,
            details: crate::application::OperationErrorDetails::None,
            primary: "failed".into(),
            action: "retry".into(),
            diagnostic_chain: "diagnostic".into(),
            receipt: None,
            side_effects: crate::application::OperationSideEffects::None,
        }));

        assert_eq!(
            observed,
            vec![
                (Some(OperationStage::Preparing), 0, Some(3)),
                (Some(OperationStage::Pushing), 1, Some(3)),
                (Some(OperationStage::Pushing), 2, Some(3)),
                (Some(OperationStage::UpdatingPullRequests), 3, Some(3)),
            ],
        );
        assert_eq!(reporter.status, &before_terminal);
    }
}
