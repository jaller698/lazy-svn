//! Searching in the active panel.

use super::App;
use crate::types::{ActiveWindow, FileTreeNode};

pub struct Search {
    /// The panel that is searched.
    pub window: ActiveWindow,
    pub text: String,
    /// Whether the user is still typing the text.
    pub is_typing: bool,
    /// Where the cursor was before the search.
    start: usize,
}

impl Search {
    /// Whether a row matches. Capitals only matter if the user typed one.
    pub fn matches(&self, row: &str) -> bool {
        if self.text.is_empty() {
            false
        } else if self.text.chars().any(char::is_uppercase) {
            row.contains(&self.text)
        } else {
            row.to_lowercase().contains(&self.text)
        }
    }
}

impl App {
    pub fn start_search(&mut self) {
        self.search = Some(Search {
            window: self.active_window.clone(),
            text: String::new(),
            is_typing: true,
            start: self.current_row(),
        });
    }

    /// The search in the active panel, if there is one.
    pub fn active_search(&self) -> Option<&Search> {
        self.search
            .as_ref()
            .filter(|s| s.window == self.active_window)
    }

    /// Whether the keyboard is taken by the search text.
    pub fn is_typing_search(&self) -> bool {
        self.active_search().is_some_and(|s| s.is_typing)
    }

    /// Change the search text, and move to the first match from where the
    /// search started.
    pub fn edit_search(&mut self, edit: impl FnOnce(&mut String)) {
        let Some(search) = &mut self.search else {
            return;
        };
        edit(&mut search.text);
        let start = search.start;
        let matches = self.search_matches();
        let next = matches
            .iter()
            .find(|&&row| row >= start)
            .or(matches.first());
        self.select_row(next.copied().unwrap_or(start));
    }

    /// Stop typing. The matches stay available with n and N.
    pub fn accept_search(&mut self) {
        match &mut self.search {
            Some(search) if !search.text.is_empty() => search.is_typing = false,
            _ => self.search = None,
        }
    }

    /// End the search and go back to where it started.
    pub fn cancel_search(&mut self) {
        if let Some(search) = self.search.take() {
            self.select_row(search.start);
        }
    }

    /// Go to the next match, or the previous one, starting over at the end.
    pub fn go_to_match(&mut self, forward: bool) {
        if self.active_search().is_none() {
            self.show_info("Press / to search first");
            return;
        }
        let current = self.current_row();
        let matches = self.search_matches();
        let target = if forward {
            matches
                .iter()
                .find(|&&row| row > current)
                .or(matches.first())
        } else {
            let before = matches.iter().rev().find(|&&row| row < current);
            before.or(matches.last())
        };
        if let Some(&row) = target {
            self.select_row(row);
        }
    }

    /// The rows of the active panel that match the search.
    pub fn search_matches(&self) -> Vec<usize> {
        let Some(search) = self.active_search() else {
            return Vec::new();
        };
        self.rows()
            .iter()
            .enumerate()
            .filter(|(_, row)| search.matches(row))
            .map(|(i, _)| i)
            .collect()
    }

    /// The searchable text of each row in the active panel.
    fn rows(&self) -> Vec<String> {
        match self.active_window {
            ActiveWindow::ChangedFiles => self
                .visible_items
                .iter()
                .map(|node| match node {
                    // Only the name, or a folder would match all its contents.
                    FileTreeNode::Dir { name, .. } | FileTreeNode::File { name, .. } => {
                        name.clone()
                    }
                })
                .collect(),
            ActiveWindow::Branches => self.branch_list.iter().map(|b| b.name.clone()).collect(),
            ActiveWindow::Revisions => self
                .revision_list
                .iter()
                .map(|r| format!("{} {} {} {}", r.revision, r.author, r.date, r.message))
                .collect(),
            ActiveWindow::RevisionFiles => {
                self.revision_files.iter().map(|f| f.path.clone()).collect()
            }
            ActiveWindow::Diff => self.current_diff.iter().map(|l| l.to_string()).collect(),
            _ => Vec::new(),
        }
    }

    /// The selected row of the active panel, or the top line of the diff.
    pub fn current_row(&self) -> usize {
        match self.active_window {
            ActiveWindow::ChangedFiles => self.file_list_state.selected(),
            ActiveWindow::Branches => self.branch_list_state.selected(),
            ActiveWindow::Revisions => self.revision_list_state.selected(),
            ActiveWindow::RevisionFiles => self.revision_file_list_state.selected(),
            _ => Some(self.diff_scroll),
        }
        .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::svn_file;

    fn app_with_files(names: &[&str]) -> App {
        let mut app = App::test_new();
        app.file_list = names.iter().map(|name| svn_file("?", name)).collect();
        app.rebuild_visible_items();
        app.file_list_state.select(Some(0));
        app
    }

    fn search(app: &mut App, text: &str) {
        app.start_search();
        app.edit_search(|t| t.push_str(text));
    }

    #[test]
    fn test_moves_between_matches_and_starts_over() {
        let mut app = app_with_files(&["a.rs", "b.txt", "c.rs", "d.rs"]);
        app.file_list_state.select(Some(1));
        search(&mut app, "rs");
        assert_eq!(app.current_row(), 2);
        app.accept_search();
        app.go_to_match(true);
        assert_eq!(app.current_row(), 3);
        app.go_to_match(true);
        assert_eq!(app.current_row(), 0);
        app.go_to_match(false);
        assert_eq!(app.current_row(), 3);
    }

    #[test]
    fn test_cancel_returns_to_the_start() {
        let mut app = app_with_files(&["a", "b", "c"]);
        search(&mut app, "c");
        assert_eq!(app.current_row(), 2);
        app.cancel_search();
        assert_eq!(app.current_row(), 0);
        assert!(app.search.is_none());
    }

    #[test]
    fn test_capitals_only_matter_when_typed() {
        let mut app = app_with_files(&["README", "readme"]);
        search(&mut app, "read");
        assert_eq!(app.search_matches().len(), 2);
        app.edit_search(|t| *t = "READ".into());
        assert_eq!(app.search_matches(), [0]);
    }

    #[test]
    fn test_searches_the_diff() {
        let mut app = App::test_new();
        app.current_diff = App::style_diff_output(" a\n+needle\n b\n-Needle\n");
        app.active_window = ActiveWindow::Diff;
        search(&mut app, "needle");
        assert_eq!(app.search_matches(), [1, 3]);
        assert_eq!(app.diff_scroll, 1);
    }
}
