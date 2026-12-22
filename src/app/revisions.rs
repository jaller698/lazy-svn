//! The Revisions panel: the log, a revision's files, and updating to a revision.

use super::App;
use super::REVISION_LOAD_BATCH_SIZE;
use crate::svn;
use log::{debug, info, warn};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

impl App {
    pub fn refresh_working_copy_revision(&mut self) {
        debug!("Refreshing working copy revision info");
        let result = self.svn.info();
        let output = self.or_show_error(result).unwrap_or_default();

        self.working_copy_revision = svn::parse_info_field(&output, "Revision");
        self.repository_url = svn::parse_info_field(&output, "URL");

        match (&self.working_copy_revision, &self.repository_url) {
            (Some(rev), Some(url)) => info!("Working copy: revision {rev}, url {url}"),
            (Some(rev), None) => warn!("Working copy: revision {rev}, URL not found"),
            (None, _) => warn!("Could not determine working copy revision"),
        }
    }

    pub fn refresh_log(&mut self) {
        debug!("Fetching SVN log");
        let result = self.svn.log(self.revision_log_limit);
        let output = self.or_show_error(result).unwrap_or_default();
        self.revision_list = svn::parse_log(&output);

        if !self.revision_list.is_empty() && self.revision_list_state.selected().is_none() {
            self.revision_list_state.select(Some(0));
            self.refresh_revision_diff();
        }
        info!("SVN log: {} revision(s) loaded", self.revision_list.len());
    }

    fn increase_revision_log_limit(&mut self) {
        self.revision_log_limit = self
            .revision_log_limit
            .saturating_add(REVISION_LOAD_BATCH_SIZE);
    }

    pub fn load_more_revisions(&mut self) {
        self.increase_revision_log_limit();
        info!(
            "Loading more revisions (new limit: {})",
            self.revision_log_limit
        );
        self.refresh_log();
    }

    pub(super) fn revision_number(revision: &str) -> &str {
        revision.trim_start_matches('r')
    }

    pub fn refresh_revision_diff(&mut self) {
        if let Some(i) = self.revision_list_state.selected() {
            if let Some(rev) = self.revision_list.get(i) {
                let rev_num = Self::revision_number(&rev.revision);
                debug!("Fetching diff for revision {rev_num}");
                if !rev_num.chars().all(|c| c.is_ascii_digit()) {
                    warn!("Invalid revision number: {rev_num}");
                    self.current_diff = vec![Line::from("Invalid revision number".to_string())];
                    self.diff_scroll = 0;
                    self.current_diff_file = None;
                    return;
                }
                let output = self
                    .svn
                    .diff_revision(rev_num, self.repository_url.as_deref())
                    .unwrap_or_else(|e| e);
                let revision_info = format!(
                    "Revision {}: {} | {} | {}",
                    rev.revision, rev.author, rev.date, rev.message
                );
                //format the diff output with colored lines and insert the revision info at the top
                let revision_info = Line::from(Span::styled(
                    revision_info,
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD),
                ));

                let mut diff_lines = Self::style_diff_output(&output);
                diff_lines.insert(0, Line::from(revision_info));
                self.current_diff = diff_lines;

                self.diff_scroll = 0;
                self.current_diff_file = None;
            }
        }
        self.refresh_revision_files();
    }

    pub fn refresh_revision_files(&mut self) {
        self.revision_files.clear();
        let Some(i) = self.revision_list_state.selected() else {
            self.revision_file_list_state.select(None);
            return;
        };
        let Some(rev) = self.revision_list.get(i) else {
            self.revision_file_list_state.select(None);
            return;
        };

        let rev_num = Self::revision_number(&rev.revision);
        if !rev_num.chars().all(|c| c.is_ascii_digit()) {
            self.revision_file_list_state.select(None);
            return;
        }

        let output = self
            .svn
            .diff_summary(rev_num, self.repository_url.as_deref())
            .unwrap_or_default();
        self.revision_files = svn::parse_diff_summary(&output);

        if self.revision_files.is_empty() {
            self.revision_file_list_state.select(None);
            return;
        }

        let idx = self
            .revision_file_list_state
            .selected()
            .unwrap_or(0)
            .min(self.revision_files.len().saturating_sub(1));
        self.revision_file_list_state.select(Some(idx));
    }

    pub fn next_revision(&mut self) {
        let len = self.revision_list.len();
        if len == 0 {
            return;
        }
        let i = match self.revision_list_state.selected() {
            Some(i) => {
                if i >= len - 1 {
                    0
                } else {
                    i + 1
                }
            }
            None => 0,
        };
        self.revision_list_state.select(Some(i));
        self.refresh_revision_diff();
    }

    pub fn previous_revision(&mut self) {
        let len = self.revision_list.len();
        if len == 0 {
            return;
        }
        let i = match self.revision_list_state.selected() {
            Some(i) => {
                if i == 0 {
                    len - 1
                } else {
                    i - 1
                }
            }
            None => 0,
        };
        self.revision_list_state.select(Some(i));
        self.refresh_revision_diff();
    }

    pub fn next_revision_file(&mut self) {
        let len = self.revision_files.len();
        if len == 0 {
            return;
        }
        let i = match self.revision_file_list_state.selected() {
            Some(i) if i + 1 < len => i + 1,
            _ => 0,
        };
        self.revision_file_list_state.select(Some(i));
        self.refresh_revision_file_diff();
    }

    pub fn previous_revision_file(&mut self) {
        let len = self.revision_files.len();
        if len == 0 {
            return;
        }
        let i = match self.revision_file_list_state.selected() {
            Some(0) | None => len - 1,
            Some(i) => i - 1,
        };
        self.revision_file_list_state.select(Some(i));
        self.refresh_revision_file_diff();
    }

    pub fn refresh_revision_file_diff(&mut self) {
        let Some(rev_idx) = self.revision_list_state.selected() else {
            return;
        };
        let Some(file_idx) = self.revision_file_list_state.selected() else {
            return;
        };
        let Some(rev) = self.revision_list.get(rev_idx) else {
            return;
        };
        let Some(file) = self.revision_files.get(file_idx) else {
            return;
        };

        let rev_num = Self::revision_number(&rev.revision);
        if !rev_num.chars().all(|c| c.is_ascii_digit()) {
            return;
        }

        let output = self
            .svn
            .diff_revision(rev_num, Some(&file.path))
            .unwrap_or_else(|e| e);

        let header = Line::from(Span::styled(
            format!("Revision {} file: {}", rev.revision, file.path),
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        ));
        let mut diff_lines = Self::style_diff_output(&output);
        diff_lines.insert(0, header);
        self.current_diff = diff_lines;
        self.current_diff_file = None;
        self.diff_scroll = 0;
    }

    pub fn update_to_revision(&mut self) {
        if let Some(i) = self.revision_list_state.selected() {
            if let Some(rev) = self.revision_list.get(i) {
                let rev_num = Self::revision_number(&rev.revision).to_string();
                let rev_num = rev_num.as_str();
                if !rev_num.chars().all(|c| c.is_ascii_digit()) {
                    warn!("update_to_revision: invalid revision number: {rev_num}");
                    return;
                }
                info!("Updating working copy to revision {rev_num}");
                match self.svn.update(rev_num) {
                    Ok(output) if svn::has_conflicts(&output) => {
                        self.show_error(format!(
                            "Updated to r{rev_num}, with conflicts to resolve"
                        ));
                    }
                    Ok(_) => self.show_info(format!("Updated to r{rev_num}")),
                    Err(e) => self.show_error(e),
                }
                self.refresh_status();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::SvnRevision;

    #[test]
    fn test_increase_revision_log_limit_by_batch_size() {
        let mut app = App::test_new();
        assert_eq!(app.revision_log_limit, REVISION_LOAD_BATCH_SIZE);
        app.increase_revision_log_limit();
        assert_eq!(app.revision_log_limit, REVISION_LOAD_BATCH_SIZE * 2);
    }

    fn make_revision(rev: &str) -> SvnRevision {
        SvnRevision {
            revision: rev.to_string(),
            author: "author".into(),
            date: "2024-01-01".into(),
            message: "msg".into(),
        }
    }

    #[test]
    fn test_next_revision_advances_selection() {
        let mut app = App::test_new();
        app.revision_list = vec![
            make_revision("r1"),
            make_revision("r2"),
            make_revision("r3"),
        ];
        app.revision_list_state.select(Some(0));

        app.next_revision();
        assert_eq!(app.revision_list_state.selected(), Some(1));
    }

    #[test]
    fn test_next_revision_wraps_around() {
        let mut app = App::test_new();
        app.revision_list = vec![make_revision("r1"), make_revision("r2")];
        app.revision_list_state.select(Some(1));

        app.next_revision();
        assert_eq!(app.revision_list_state.selected(), Some(0));
    }

    #[test]
    fn test_previous_revision_retreats_selection() {
        let mut app = App::test_new();
        app.revision_list = vec![make_revision("r1"), make_revision("r2")];
        app.revision_list_state.select(Some(1));

        app.previous_revision();
        assert_eq!(app.revision_list_state.selected(), Some(0));
    }

    #[test]
    fn test_previous_revision_wraps_around() {
        let mut app = App::test_new();
        app.revision_list = vec![
            make_revision("r1"),
            make_revision("r2"),
            make_revision("r3"),
        ];
        app.revision_list_state.select(Some(0));

        app.previous_revision();
        assert_eq!(app.revision_list_state.selected(), Some(2));
    }

    #[test]
    fn test_revision_navigation_empty_list_does_not_panic() {
        let mut app = App::test_new();
        app.next_revision();
        app.previous_revision();
        assert_eq!(app.revision_list_state.selected(), None);
    }

    #[test]
    fn test_revision_number_strips_leading_r() {
        assert_eq!(App::revision_number("r42"), "42");
        assert_eq!(App::revision_number("r1234"), "1234");
    }

    #[test]
    fn test_revision_number_no_leading_r_unchanged() {
        assert_eq!(App::revision_number("42"), "42");
        assert_eq!(App::revision_number("HEAD"), "HEAD");
    }
}
