//! The Branches panel.

use super::App;
use crate::svn;
use log::{debug, info};
use ratatui::widgets::ListState;

impl App {
    pub fn refresh_branches(&mut self) {
        // Get the working copy URL and derive the branches URL by replacing /trunk with /branches
        debug!("Refreshing branch list");
        let result = self.svn.info().and_then(|info| {
            let wc_url = svn::parse_info_field(&info, "URL")
                .ok_or("could not determine working copy URL")?;
            self.svn.list(&wc_url.replace("/trunk", "/branches"))
        });
        let output = match result {
            Ok(output) => output,
            Err(e) => {
                let first_line = e.lines().next().unwrap_or_default();
                self.branch_list = vec![format!("Error: {first_line}")];
                self.branch_list_state = ListState::default();
                return;
            }
        };

        self.branch_list = svn::parse_list(&output);

        info!("Branch list: {} branch(es) loaded", self.branch_list.len());

        if !self.branch_list.is_empty() && self.branch_list_state.selected().is_none() {
            self.branch_list_state.select(Some(0));
        }
    }

    pub fn next_branch(&mut self) {
        let i = match self.branch_list_state.selected() {
            Some(i) => {
                if i >= self.branch_list.len().saturating_sub(1) {
                    0
                } else {
                    i + 1
                }
            }
            None => 0,
        };
        self.branch_list_state.select(Some(i));
    }

    pub fn previous_branch(&mut self) {
        let i = match self.branch_list_state.selected() {
            Some(i) => {
                if i == 0 {
                    self.branch_list.len().saturating_sub(1)
                } else {
                    i - 1
                }
            }
            None => 0,
        };
        self.branch_list_state.select(Some(i));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_next_branch_advances_selection() {
        let mut app = App::test_new();
        app.branch_list = vec!["main".into(), "dev".into(), "feature".into()];
        app.branch_list_state.select(Some(0));

        app.next_branch();
        assert_eq!(app.branch_list_state.selected(), Some(1));
        app.next_branch();
        assert_eq!(app.branch_list_state.selected(), Some(2));
    }

    #[test]
    fn test_next_branch_wraps_around() {
        let mut app = App::test_new();
        app.branch_list = vec!["a".into(), "b".into()];
        app.branch_list_state.select(Some(1));

        app.next_branch();
        assert_eq!(app.branch_list_state.selected(), Some(0));
    }

    #[test]
    fn test_previous_branch_retreats_selection() {
        let mut app = App::test_new();
        app.branch_list = vec!["main".into(), "dev".into()];
        app.branch_list_state.select(Some(1));

        app.previous_branch();
        assert_eq!(app.branch_list_state.selected(), Some(0));
    }

    #[test]
    fn test_previous_branch_wraps_around() {
        let mut app = App::test_new();
        app.branch_list = vec!["a".into(), "b".into(), "c".into()];
        app.branch_list_state.select(Some(0));

        app.previous_branch();
        assert_eq!(app.branch_list_state.selected(), Some(2));
    }
}
