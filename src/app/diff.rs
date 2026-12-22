//! The Diff panel: loading, colouring and scrolling diffs.

use super::App;
use crate::svn;
use crate::types::FileTreeNode;
use log::{debug, error};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};

impl App {
    pub fn refresh_diff(&mut self) {
        if let Some(i) = self.file_list_state.selected() {
            if let Some(FileTreeNode::File { path, .. }) = self.visible_items.get(i) {
                let path = path.clone();
                debug!("Fetching diff for file: {}", path);
                let output = svn::diff_file(&path)
                    .map(|o| svn::stdout(&o))
                    .unwrap_or_else(|e| {
                        error!("Failed to fetch diff for {}: {e}", path);
                        "Error fetching diff".into()
                    });

                self.current_diff = Self::style_diff_output(&output);
                self.diff_scroll = 0;
                self.current_diff_file = Some(path);
            }
        }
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
        let max_scroll = self.current_diff.len().saturating_sub(1) as u16;
        if self.diff_scroll < max_scroll {
            self.diff_scroll += 1;
        }
    }

    pub fn scroll_diff_up(&mut self) {
        self.diff_scroll = self.diff_scroll.saturating_sub(1);
    }

    pub fn scroll_diff_next_hunk(&mut self) {
        let start = (self.diff_scroll as usize).saturating_add(1);
        if let Some(offset) = self.current_diff[start..].iter().position(|line| {
            line.spans
                .first()
                .map_or(false, |s| s.content.starts_with("@@"))
        }) {
            self.diff_scroll = (start + offset) as u16;
        }
    }

    pub fn scroll_diff_prev_hunk(&mut self) {
        let end = self.diff_scroll as usize;
        if let Some(pos) = self.current_diff[..end].iter().rposition(|line| {
            line.spans
                .first()
                .map_or(false, |s| s.content.starts_with("@@"))
        }) {
            self.diff_scroll = pos as u16;
        }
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
