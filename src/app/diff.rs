//! The Diff panel: loading, colouring and scrolling diffs.

use super::history::style_blame_line;
use super::{App, DiffSource};
use crate::jobs::Slot;
use crate::svn::Svn;
use crate::types::FileTreeNode;
use log::debug;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

impl App {
    /// Show the diff of the file under the cursor. On a folder this does nothing.
    pub fn refresh_diff(&mut self) {
        let node = self
            .file_list_state
            .selected()
            .and_then(|i| self.visible_items.get(i));
        if let Some(FileTreeNode::File { path, status, .. }) = node {
            let (path, status) = (path.clone(), status.clone());
            self.load_file_diff(path, &status, false);
        }
    }

    fn load_file_diff(&mut self, path: String, status: &str, quiet: bool) {
        debug!("Fetching diff for file: {path}");
        let source = DiffSource::File(path.clone());
        if status == "?" {
            let text = "Not under version control yet. Press A in the Files panel to add it.";
            self.jobs.cancel(Slot::Diff);
            self.show_diff(source, None, text.into());
            return;
        }
        self.load_diff(source, None, quiet, move |svn| svn.diff_file(&path));
    }

    /// Fetch a diff in the background, then show it below `heading`.
    /// If that fails, the reason takes the place of the diff.
    pub(super) fn load_diff(
        &mut self,
        source: DiffSource,
        heading: Option<String>,
        quiet: bool,
        fetch: impl FnOnce(&Svn) -> Result<Vec<u8>, String> + Send + 'static,
    ) {
        let label = if quiet { "" } else { "Loading diff" };
        self.jobs.start(Slot::Diff, label, &self.svn, move |svn| {
            let diff = fetch(svn).unwrap_or_else(String::into_bytes);
            Box::new(move |app| app.show_diff(source, heading, diff))
        });
    }

    fn show_diff(&mut self, source: DiffSource, heading: Option<String>, diff: Vec<u8>) {
        let heading_style = Style::default()
            .fg(Color::Yellow)
            .add_modifier(Modifier::BOLD);
        let text = String::from_utf8_lossy(&diff);
        let lines = match source {
            DiffSource::Blame { .. } => text.lines().map(style_blame_line).collect(),
            _ => Self::style_diff_output(&text),
        };
        self.current_diff = heading
            .map(|text| Line::from(Span::styled(text, heading_style)))
            .into_iter()
            .chain(lines)
            .collect();
        self.diff_bytes = diff;
        // When the same diff is reloaded, stay in place.
        self.diff_scroll = if self.diff_source == source {
            self.diff_scroll.min(self.last_diff_line())
        } else {
            0
        };
        self.diff_source = source;
    }

    pub(super) fn clear_diff(&mut self) {
        self.jobs.cancel(Slot::Diff);
        self.show_diff(DiffSource::Nothing, None, Vec::new());
    }

    /// The file whose uncommitted changes are shown, if any.
    pub fn current_diff_file(&self) -> Option<&str> {
        match &self.diff_source {
            DiffSource::File(path) => Some(path),
            _ => None,
        }
    }

    /// After files may have changed on disk, reload the diff that is shown.
    pub(super) fn update_shown_diff(&mut self) {
        // A diff that is being loaded is up to date anyway.
        if self.jobs.is_running(Slot::Diff) {
            return;
        }
        let Some(path) = self.current_diff_file().map(str::to_string) else {
            return;
        };
        match self.file_list.iter().find(|f| f.path == path) {
            Some(file) => {
                let status = file.status.clone();
                self.load_file_diff(path, &status, true);
            }
            None => {
                // Committed or reverted. Go on with the file under the cursor.
                self.clear_diff();
                self.refresh_diff();
            }
        }
    }

    pub(super) fn last_diff_line(&self) -> usize {
        self.current_diff.len().saturating_sub(1)
    }

    pub(super) fn style_diff_output(output: &str) -> Vec<Line<'static>> {
        output
            .lines()
            .map(|line| {
                if line.starts_with('+') && !line.starts_with("+++") {
                    Line::from(Span::styled(
                        line.to_string(),
                        Style::default().fg(Color::Green),
                    ))
                } else if line.starts_with('-') && !line.starts_with("---") {
                    Line::from(Span::styled(
                        line.to_string(),
                        Style::default().fg(Color::Red),
                    ))
                } else if line.starts_with("@@") {
                    Line::from(Span::styled(
                        line.to_string(),
                        Style::default().fg(Color::Cyan),
                    ))
                } else {
                    Line::from(line.to_string())
                }
            })
            .collect()
    }

    pub fn scroll_diff_down(&mut self) {
        self.scroll_diff(1);
    }

    pub fn scroll_diff_up(&mut self) {
        self.scroll_diff(-1);
    }

    pub fn scroll_diff_next_hunk(&mut self) {
        let current = self.diff_scroll;
        let next = self.hunk_starts().find(|&i| i > current);
        if let Some(next) = next {
            self.diff_scroll = next;
        }
    }

    pub fn scroll_diff_prev_hunk(&mut self) {
        let current = self.diff_scroll;
        let previous = self.hunk_starts().take_while(|&i| i < current).last();
        if let Some(previous) = previous {
            self.diff_scroll = previous;
        }
    }

    /// The line numbers in the diff where a hunk starts.
    pub(super) fn hunk_starts(&self) -> impl Iterator<Item = usize> + '_ {
        self.current_diff
            .iter()
            .enumerate()
            .filter(|(_, line)| {
                line.spans
                    .first()
                    .is_some_and(|s| s.content.starts_with("@@"))
            })
            .map(|(i, _)| i)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_scroll_diff_down_increments() {
        let mut app = App::test_new();
        app.current_diff = vec![Line::from("a"), Line::from("b"), Line::from("c")];
        app.diff_scroll = 0;

        app.scroll_diff_down();
        assert_eq!(app.diff_scroll, 1);
        app.scroll_diff_down();
        assert_eq!(app.diff_scroll, 2);
    }

    #[test]
    fn test_scroll_diff_down_caps_at_max() {
        let mut app = App::test_new();
        // Two lines → max scroll = len - 1 = 1.
        app.current_diff = vec![Line::from("a"), Line::from("b")];
        app.diff_scroll = 1;

        app.scroll_diff_down();
        assert_eq!(app.diff_scroll, 1);
    }

    #[test]
    fn test_scroll_diff_up_decrements() {
        let mut app = App::test_new();
        app.current_diff = diff_with_hunks();
        app.diff_scroll = 3;

        app.scroll_diff_up();
        assert_eq!(app.diff_scroll, 2);
    }

    #[test]
    fn test_scroll_diff_up_clamps_at_zero() {
        let mut app = App::test_new();
        app.diff_scroll = 0;

        app.scroll_diff_up();
        assert_eq!(app.diff_scroll, 0);
    }

    fn diff_with_hunks() -> Vec<Line<'static>> {
        vec![
            Line::from("context line"),
            Line::from(Span::styled(
                "@@ -1,3 +1,3 @@",
                Style::default().fg(Color::Cyan),
            )),
            Line::from("+added"),
            Line::from(Span::styled(
                "@@ -10,3 +10,3 @@",
                Style::default().fg(Color::Cyan),
            )),
            Line::from("-removed"),
        ]
    }

    #[test]
    fn test_scroll_diff_next_hunk_jumps_forward() {
        let mut app = App::test_new();
        app.current_diff = diff_with_hunks();
        app.diff_scroll = 0;

        app.scroll_diff_next_hunk();
        assert_eq!(app.diff_scroll, 1); // first `@@` is at index 1

        app.scroll_diff_next_hunk();
        assert_eq!(app.diff_scroll, 3); // second `@@` is at index 3
    }

    #[test]
    fn test_hunk_navigation_on_empty_diff_does_not_panic() {
        let mut app = App::test_new();
        app.current_diff = Vec::new();
        app.scroll_diff_next_hunk();
        app.scroll_diff_prev_hunk();
        assert_eq!(app.diff_scroll, 0);
    }

    #[test]
    fn test_scroll_diff_prev_hunk_jumps_backward() {
        let mut app = App::test_new();
        app.current_diff = diff_with_hunks();
        app.diff_scroll = 4;

        app.scroll_diff_prev_hunk();
        assert_eq!(app.diff_scroll, 3); // second `@@` at index 3

        app.scroll_diff_prev_hunk();
        assert_eq!(app.diff_scroll, 1); // first `@@` at index 1
    }

    #[test]
    fn test_style_diff_output_added_lines_green_triple_plus_unchanged() {
        let output = "+added line\n+++not a change\ncontext";
        let lines = App::style_diff_output(output);
        // Line starting with `+` (not `+++`) → green foreground.
        assert!(
            lines[0]
                .spans
                .iter()
                .any(|s| s.style.fg == Some(Color::Green))
        );
        // Line starting with `+++` → no green foreground.
        assert!(
            lines[1]
                .spans
                .iter()
                .all(|s| s.style.fg != Some(Color::Green))
        );
        // Plain context line → no foreground colour.
        assert!(lines[2].spans.iter().all(|s| s.style.fg.is_none()));
    }

    #[test]
    fn test_style_diff_output_removed_lines_red_triple_minus_unchanged() {
        let output = "-removed\n---not a removal\ncontext";
        let lines = App::style_diff_output(output);
        // `-` lines are red.
        assert!(
            lines[0]
                .spans
                .iter()
                .any(|s| s.style.fg == Some(Color::Red))
        );
        // `---` lines have no red foreground.
        assert!(
            lines[1]
                .spans
                .iter()
                .all(|s| s.style.fg != Some(Color::Red))
        );
    }

    #[test]
    fn test_style_diff_output_hunk_headers_cyan() {
        let output = "@@ -1,3 +1,3 @@\ncontext";
        let lines = App::style_diff_output(output);
        // `@@` lines are cyan.
        assert!(
            lines[0]
                .spans
                .iter()
                .any(|s| s.style.fg == Some(Color::Cyan))
        );
        // Context lines have no foreground colour.
        assert!(lines[1].spans.iter().all(|s| s.style.fg.is_none()));
    }
}
