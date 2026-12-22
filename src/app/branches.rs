//! The Branches panel.

use super::App;
use crate::svn;
use log::{debug, error, info, warn};
use ratatui::widgets::ListState;

impl App {
    pub fn refresh_branches(&mut self) {
        // Get the working copy URL and derive the branches URL by replacing /trunk with /branches
        debug!("Refreshing branch list");
        let wc_url = match svn::working_copy_url() {
            Some(url) if !url.is_empty() => url,
            _ => {
                warn!("Could not determine working copy URL for branch listing");
                self.branch_list = vec!["Error: could not determine working copy URL".to_string()];
                self.branch_list_state = ListState::default();
                return;
            }
        };

        let branches_url = wc_url.replace("/trunk", "/branches");
        debug!("Listing branches at {branches_url}");
        let output = match svn::list(&branches_url) {
            Ok(o) if o.status.success() => svn::stdout(&o),
            Ok(o) => {
                let msg = svn::stderr(&o)
                    .lines()
                    .next()
                    .unwrap_or("svn list failed")
                    .to_string();
                error!("svn list failed for {branches_url}: {msg}");
                self.branch_list = vec![format!("Error: {msg}")];
                self.branch_list_state = ListState::default();
                return;
            }
            Err(e) => {
                error!("Failed to run svn list: {e}");
                self.branch_list = vec!["Error: failed to run svn".to_string()];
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
