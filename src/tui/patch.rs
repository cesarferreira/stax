//! Turns raw `git diff` lines into display rows: file banners instead of git
//! headers, old/new line numbers, and intra-line change ranges for paired edits.

use crate::application::DiffLine;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    File,
    Meta,
    Hunk,
    Add,
    Del,
    Context,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatchRow {
    pub kind: RowKind,
    pub old: Option<usize>,
    pub new: Option<usize>,
    pub text: String,
    /// Changed char range within `text` when this line pairs with an opposite edit.
    pub emphasis: Option<(usize, usize)>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PatchView {
    pub rows: Vec<PatchRow>,
    /// Row index of each file banner, in order.
    pub files: Vec<usize>,
    /// Widest line number, for gutter sizing.
    pub max_line_number: usize,
}

impl PatchView {
    pub fn build(lines: &[DiffLine]) -> Self {
        let mut view = PatchView::default();
        let (mut old, mut new) = (0usize, 0usize);
        let mut in_hunk = false;

        for line in lines {
            let raw = line.content.as_str();
            if let Some(rest) = raw.strip_prefix("diff --git ") {
                in_hunk = false;
                view.files.push(view.rows.len());
                view.push(RowKind::File, None, None, file_path(rest));
                continue;
            }
            if raw.starts_with("@@") {
                in_hunk = true;
                let (o, n) = parse_hunk(raw);
                old = o;
                new = n;
                view.max_line_number = view.max_line_number.max(o).max(n);
                view.push(RowKind::Hunk, None, None, raw);
                continue;
            }
            if !in_hunk {
                if let Some(meta) = header_meta(raw) {
                    view.push(RowKind::Meta, None, None, meta);
                }
                continue;
            }
            match raw.as_bytes().first() {
                Some(b'+') => {
                    view.push(RowKind::Add, None, Some(new), &raw[1..]);
                    new += 1;
                }
                Some(b'-') => {
                    view.push(RowKind::Del, Some(old), None, &raw[1..]);
                    old += 1;
                }
                Some(b'\\') => view.push(RowKind::Meta, None, None, raw.trim_start_matches("\\ ")),
                _ => {
                    view.push(
                        RowKind::Context,
                        Some(old),
                        Some(new),
                        raw.strip_prefix(' ').unwrap_or(raw),
                    );
                    old += 1;
                    new += 1;
                }
            }
            view.max_line_number = view.max_line_number.max(old).max(new);
        }

        view.mark_word_changes();
        view
    }

    fn push(&mut self, kind: RowKind, old: Option<usize>, new: Option<usize>, text: &str) {
        self.rows.push(PatchRow {
            kind,
            old,
            new,
            text: text.replace('\t', "    "),
            emphasis: None,
        });
    }

    /// Pairs each run of deletions with the additions right after it and marks
    /// the differing middle of each pair (common prefix/suffix stay plain).
    fn mark_word_changes(&mut self) {
        let mut i = 0;
        while i < self.rows.len() {
            if self.rows[i].kind != RowKind::Del {
                i += 1;
                continue;
            }
            let del_start = i;
            while i < self.rows.len() && self.rows[i].kind == RowKind::Del {
                i += 1;
            }
            let add_start = i;
            while i < self.rows.len() && self.rows[i].kind == RowKind::Add {
                i += 1;
            }
            let dels = add_start - del_start;
            let adds = i - add_start;
            for k in 0..dels.min(adds) {
                let (d, a) = (del_start + k, add_start + k);
                if let Some((del_range, add_range)) =
                    changed_ranges(&self.rows[d].text, &self.rows[a].text)
                {
                    self.rows[d].emphasis = Some(del_range);
                    self.rows[a].emphasis = Some(add_range);
                }
            }
        }
    }

    /// Index into `files` of the file shown at `row`.
    pub fn file_at(&self, row: usize) -> Option<usize> {
        self.files.iter().rposition(|&start| start <= row)
    }

    pub fn next_file_row(&self, row: usize) -> Option<usize> {
        self.files.iter().copied().find(|&start| start > row)
    }

    pub fn prev_file_row(&self, row: usize) -> Option<usize> {
        self.files.iter().copied().rev().find(|&start| start < row)
    }
}

fn file_path(rest: &str) -> &str {
    // "a/old b/new": take the new side. Quoted or spaced paths fall back to the raw text.
    // shortcut: assumes git's default a/ b/ prefixes; with diff.noprefix or diff.mnemonicPrefix
    // the banner shows the raw pair. Pin --src-prefix/--dst-prefix in the diff loader if that bites.
    rest.rsplit_once(" b/").map_or(rest, |(_, new)| new)
}

fn header_meta(raw: &str) -> Option<&str> {
    if raw.starts_with("index ")
        || raw.starts_with("--- ")
        || raw.starts_with("+++ ")
        || raw.starts_with("similarity index")
        || raw.starts_with("rename to ")
        || raw.is_empty()
    {
        return None;
    }
    Some(if raw.starts_with("new file mode") {
        "new file"
    } else if raw.starts_with("deleted file mode") {
        "deleted file"
    } else if raw.starts_with("rename from ") {
        raw.trim_start_matches("rename ")
    } else if raw.starts_with("Binary files") {
        "binary file"
    } else {
        raw
    })
}

/// Parses the start lines of `@@ -a,b +c,d @@`.
fn parse_hunk(raw: &str) -> (usize, usize) {
    let mut parts = raw.split_whitespace().skip(1);
    let mut start = || {
        parts
            .next()
            .and_then(|p| p.get(1..)?.split(',').next()?.parse().ok())
            .unwrap_or(1)
    };
    let old = start();
    (old, start())
}

/// Char ranges that differ between two lines, or `None` when they share nothing
/// (highlighting a whole line adds no information).
fn changed_ranges(a: &str, b: &str) -> Option<((usize, usize), (usize, usize))> {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let prefix = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let max_suffix = a.len().min(b.len()) - prefix;
    let suffix = a
        .iter()
        .rev()
        .zip(b.iter().rev())
        .take(max_suffix)
        .take_while(|(x, y)| x == y)
        .count();
    if prefix + suffix == 0 || (prefix == a.len() && prefix == b.len()) {
        return None;
    }
    Some(((prefix, a.len() - suffix), (prefix, b.len() - suffix)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::DiffLineKind;

    fn lines(raw: &[&str]) -> Vec<DiffLine> {
        raw.iter()
            .map(|l| DiffLine {
                content: l.to_string(),
                kind: DiffLineKind::Context,
            })
            .collect()
    }

    #[test]
    fn hides_git_headers_and_numbers_lines() {
        let view = PatchView::build(&lines(&[
            "diff --git a/src/lib.rs b/src/lib.rs",
            "index 111..222 100644",
            "--- a/src/lib.rs",
            "+++ b/src/lib.rs",
            "@@ -10,3 +10,3 @@ fn main()",
            " keep",
            "-let x = 1;",
            "+let x = 2;",
            "diff --git a/new.rs b/new.rs",
            "new file mode 100644",
            "@@ -0,0 +1 @@",
            "+fresh",
        ]));
        let kinds: Vec<_> = view.rows.iter().map(|r| r.kind).collect();
        assert_eq!(
            kinds,
            vec![
                RowKind::File,
                RowKind::Hunk,
                RowKind::Context,
                RowKind::Del,
                RowKind::Add,
                RowKind::File,
                RowKind::Meta,
                RowKind::Hunk,
                RowKind::Add,
            ]
        );
        assert_eq!(view.rows[0].text, "src/lib.rs");
        assert_eq!(view.rows[1].text, "@@ -10,3 +10,3 @@ fn main()");
        assert_eq!((view.rows[2].old, view.rows[2].new), (Some(10), Some(10)));
        assert_eq!(view.rows[3].old, Some(11));
        assert_eq!(view.rows[4].new, Some(11));
        assert_eq!(view.rows[6].text, "new file");
        assert_eq!(view.rows[8].new, Some(1));
        assert_eq!(view.files, vec![0, 5]);
        assert_eq!(view.file_at(7), Some(1));
        assert_eq!(view.next_file_row(0), Some(5));
        assert_eq!(view.prev_file_row(5), Some(0));
    }

    #[test]
    fn marks_only_the_changed_middle_of_paired_lines() {
        let view = PatchView::build(&lines(&[
            "diff --git a/a b/a",
            "@@ -1 +1 @@",
            "-let x = 1;",
            "+let x = 22;",
        ]));
        assert_eq!(view.rows[2].emphasis, Some((8, 9)));
        assert_eq!(view.rows[3].emphasis, Some((8, 10)));
    }

    #[test]
    fn unrelated_lines_get_no_emphasis() {
        assert_eq!(changed_ranges("abc", "xyz"), None);
        assert_eq!(changed_ranges("same", "same"), None);
        assert_eq!(changed_ranges("ab", "abc"), Some(((2, 2), (2, 3))));
    }
}
