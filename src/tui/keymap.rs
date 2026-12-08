//! Single source of truth for dashboard key bindings.
//!
//! The normal-mode key handler, the help overlay, the command palette, and the
//! footer hints all read [`BINDINGS`], so a new action only needs one entry here.

use crate::tui::event::KeyAction;

/// A `stax` subcommand the dashboard hands the terminal to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StaxCommand {
    Sync,
    Undo,
    Redo,
    Modify,
    Merge,
    Continue,
    Abort,
    Ready,
    Board,
    PrBrowse,
    Worktrees,
    Split,
}

impl StaxCommand {
    pub fn args(self) -> &'static [&'static str] {
        match self {
            Self::Sync => &["sync"],
            Self::Undo => &["undo"],
            Self::Redo => &["redo"],
            Self::Modify => &["modify"],
            Self::Merge => &["merge"],
            Self::Continue => &["continue"],
            Self::Abort => &["abort"],
            Self::Ready => &["ready"],
            Self::Board => &["board"],
            Self::PrBrowse => &["pr", "browse"],
            Self::Worktrees => &["worktree"],
            Self::Split => &["split"],
        }
    }

    /// Line-oriented commands print a result the user needs to read before the
    /// dashboard repaints over it; full-screen tools do not.
    pub fn waits_for_enter(self) -> bool {
        !matches!(
            self,
            Self::Ready | Self::Board | Self::PrBrowse | Self::Worktrees | Self::Split
        )
    }

    pub fn display(self) -> String {
        format!("stax {}", self.args().join(" "))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Navigate,
    Branch,
    Stack,
    Tools,
    View,
}

impl Section {
    pub const ALL: [Section; 5] = [
        Section::Navigate,
        Section::Branch,
        Section::Stack,
        Section::Tools,
        Section::View,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Section::Navigate => "Navigate",
            Section::Branch => "Branch",
            Section::Stack => "Stack",
            Section::Tools => "Tools",
            Section::View => "View",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Binding {
    /// Label shown in help and the palette (empty when palette-only).
    pub key: &'static str,
    /// Character that triggers the binding in normal mode.
    pub ch: Option<char>,
    pub action: KeyAction,
    pub label: &'static str,
    pub section: Section,
}

const fn bind(
    key: &'static str,
    ch: Option<char>,
    action: KeyAction,
    label: &'static str,
    section: Section,
) -> Binding {
    Binding {
        key,
        ch,
        action,
        label,
        section,
    }
}

use KeyAction as A;
use Section as S;
use StaxCommand as C;

pub const BINDINGS: &[Binding] = &[
    bind(
        "↑ k",
        Some('k'),
        A::Up,
        "Select previous / scroll up",
        S::Navigate,
    ),
    bind(
        "↓ j",
        Some('j'),
        A::Down,
        "Select next / scroll down",
        S::Navigate,
    ),
    bind(
        "Enter",
        None,
        A::Enter,
        "Check out selected branch",
        S::Navigate,
    ),
    bind(
        "[",
        Some('['),
        A::CheckoutParent,
        "Check out parent (down)",
        S::Navigate,
    ),
    bind(
        "]",
        Some(']'),
        A::CheckoutChild,
        "Check out child (up)",
        S::Navigate,
    ),
    bind("g", Some('g'), A::Top, "Jump to top", S::Navigate),
    bind("G", Some('G'), A::Bottom, "Jump to bottom", S::Navigate),
    bind("PgUp", None, A::PageUp, "Page up", S::Navigate),
    bind("PgDn", None, A::PageDown, "Page down", S::Navigate),
    bind(
        "{",
        Some('{'),
        A::PrevFile,
        "Previous file in patch",
        S::Navigate,
    ),
    bind(
        "}",
        Some('}'),
        A::NextFile,
        "Next file in patch",
        S::Navigate,
    ),
    bind("/", Some('/'), A::Search, "Search branches", S::Navigate),
    bind(
        "n",
        Some('n'),
        A::NewBranch,
        "New branch on current",
        S::Branch,
    ),
    bind(
        "c",
        Some('c'),
        A::Run(C::Modify),
        "Commit / amend (modify)",
        S::Branch,
    ),
    bind(
        "e",
        Some('e'),
        A::Rename,
        "Rename current branch",
        S::Branch,
    ),
    bind(
        "d",
        Some('d'),
        A::Delete,
        "Delete selected branch",
        S::Branch,
    ),
    bind(
        "m",
        Some('m'),
        A::MovePicker,
        "Move onto a new parent",
        S::Branch,
    ),
    bind("O", Some('O'), A::ReorderMode, "Reorder stack", S::Branch),
    bind(
        "x",
        Some('x'),
        A::Run(C::Split),
        "Split current branch",
        S::Branch,
    ),
    bind(
        "r",
        Some('r'),
        A::Restack,
        "Restack selected branch",
        S::Branch,
    ),
    bind("o", Some('o'), A::OpenPr, "Open PR in browser", S::Branch),
    bind(
        "s",
        Some('s'),
        A::Submit,
        "Submit stack (draft PRs)",
        S::Stack,
    ),
    bind(
        "R",
        Some('R'),
        A::RestackAll,
        "Restack all branches",
        S::Stack,
    ),
    bind(
        "f",
        Some('f'),
        A::Run(C::Sync),
        "Sync trunk + clean merged",
        S::Stack,
    ),
    bind(
        "M",
        Some('M'),
        A::Run(C::Merge),
        "Merge stack PRs",
        S::Stack,
    ),
    bind(
        "u",
        Some('u'),
        A::Run(C::Undo),
        "Undo last operation",
        S::Stack,
    ),
    bind("U", Some('U'), A::Run(C::Redo), "Redo last undo", S::Stack),
    bind(
        "",
        None,
        A::Run(C::Continue),
        "Continue after conflicts",
        S::Stack,
    ),
    bind(
        "",
        None,
        A::Run(C::Abort),
        "Abort in-progress rebase",
        S::Stack,
    ),
    bind(
        "p",
        Some('p'),
        A::Run(C::PrBrowse),
        "PR browser + review",
        S::Tools,
    ),
    bind("a", Some('a'), A::Run(C::Ready), "PR readiness", S::Tools),
    bind(
        "b",
        Some('b'),
        A::Run(C::Board),
        "PR / issue board",
        S::Tools,
    ),
    bind(
        "w",
        Some('w'),
        A::Run(C::Worktrees),
        "Worktree dashboard",
        S::Tools,
    ),
    bind("Tab", None, A::Tab, "Cycle pane focus", S::View),
    bind(
        "1",
        Some('1'),
        A::ToggleStackPane,
        "Show/hide Stack pane",
        S::View,
    ),
    bind(
        "2",
        Some('2'),
        A::ToggleSummaryPane,
        "Show/hide Summary pane",
        S::View,
    ),
    bind(
        "3",
        Some('3'),
        A::TogglePatchPane,
        "Show/hide Patch pane",
        S::View,
    ),
    bind(":", Some(':'), A::Palette, "Command palette", S::View),
    bind("?", Some('?'), A::Help, "Help", S::View),
    bind("q", Some('q'), A::Quit, "Quit", S::View),
];

pub fn binding_for_char(c: char) -> Option<&'static Binding> {
    BINDINGS.iter().find(|binding| binding.ch == Some(c))
}

/// Bindings that make sense to run from the palette (motion keys do not).
pub fn palette_entries() -> impl Iterator<Item = &'static Binding> {
    BINDINGS.iter().filter(|binding| {
        !matches!(
            binding.action,
            A::Up
                | A::Down
                | A::Top
                | A::Bottom
                | A::PageUp
                | A::PageDown
                | A::PrevFile
                | A::NextFile
                | A::Tab
                | A::Palette
        )
    })
}

/// Case-insensitive subsequence match over key and label; lower score ranks first.
pub fn palette_score(binding: &Binding, query: &str) -> Option<usize> {
    if query.is_empty() {
        return Some(0);
    }
    let query = query.to_lowercase();
    let label = binding.label.to_lowercase();
    if let Some(pos) = label.find(&query) {
        return Some(pos);
    }
    if binding.key.eq_ignore_ascii_case(&query) {
        return Some(0);
    }
    let mut chars = label.chars().enumerate();
    let mut last = 0;
    for wanted in query.chars() {
        let (idx, _) = chars.by_ref().find(|(_, c)| *c == wanted)?;
        last = idx;
    }
    Some(100 + last)
}

pub fn palette_matches(query: &str) -> Vec<&'static Binding> {
    let mut matches: Vec<(usize, usize, &Binding)> = palette_entries()
        .enumerate()
        .filter_map(|(order, b)| palette_score(b, query).map(|score| (score, order, b)))
        .collect();
    matches.sort_by_key(|(score, order, _)| (*score, *order));
    matches.into_iter().map(|(_, _, b)| b).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_char_binding_is_unique() {
        let mut seen = HashSet::new();
        for binding in BINDINGS {
            if let Some(c) = binding.ch {
                assert!(seen.insert(c), "duplicate binding for {c:?}");
            }
        }
    }

    #[test]
    fn palette_finds_actions_by_word_and_key() {
        let first = |q: &str| palette_matches(q).first().map(|b| b.action);
        assert_eq!(first("sync"), Some(A::Run(C::Sync)));
        assert_eq!(first("undo"), Some(A::Run(C::Undo)));
        assert_eq!(first("wrktr"), Some(A::Run(C::Worktrees)));
        assert!(palette_matches("zzzz").is_empty());
        assert!(palette_matches("").iter().all(|b| b.action != A::Up));
    }

    #[test]
    fn full_screen_tools_do_not_pause() {
        assert!(!C::PrBrowse.waits_for_enter());
        assert!(C::Sync.waits_for_enter());
        assert_eq!(C::PrBrowse.display(), "stax pr browse");
    }
}
