//! The Revisions panel: the log, a revision's files, and updating to a revision.

use super::{App, DiffSource, REVISION_LOAD_BATCH_SIZE};
use crate::jobs::Slot;
use crate::svn;
use crate::types::{ActiveWindow, SvnRevision};
use log::{debug, info, warn};
use std::time::Instant;

impl App {
    pub(super) fn set_working_copy_info(&mut self, info: &str) {
        self.working_copy_revision = svn::parse_info_field(info, "Revision");
        self.repository_url = svn::parse_info_field(info, "URL");

        match (&self.working_copy_revision, &self.repository_url) {
            (Some(rev), Some(url)) => debug!("Working copy: revision {rev}, url {url}"),
            (Some(rev), None) => warn!("Working copy: revision {rev}, URL not found"),
            (None, _) => warn!("Could not determine working copy revision"),
        }
    }

    pub fn refresh_log(&mut self) {
        self.load_log(false);
    }

    /// Fetch the log in the background. With `quiet`, nothing is shown while
    /// it runs or if it fails.
    pub(super) fn load_log(&mut self, quiet: bool) {
        debug!("Fetching SVN log");
        let label = if quiet { "" } else { "Loading revisions" };
        let limit = self.revision_log_limit;
        self.jobs.start(Slot::Log, label, &self.svn, move |svn| {
            let result = svn.log(limit);
            Box::new(move |app| {
                app.log_loaded_at = Instant::now();
                match result {
                    Ok(output) => {
                        let newest = app.newest_revision();
                        app.show_log(svn::parse_log(&output));
                        if quiet && newest.is_some() && app.newest_revision() > newest {
                            app.announce_new_revisions(newest);
                        }
                    }
                    Err(e) if !quiet => app.show_error(e),
                    Err(_) => {}
                }
            })
        });
    }

    fn show_log(&mut self, revisions: Vec<SvnRevision>) {
        info!("SVN log: {} revision(s) loaded", revisions.len());
        // Stay on the same revision when newer ones appear above it.
        let selected = self.selected_revision().map(|r| r.revision.clone());
        self.revision_list = revisions;
        let position = self
            .revision_list
            .iter()
            .position(|r| Some(&r.revision) == selected.as_ref());
        if position.is_some() {
            self.revision_list_state.select(position);
        } else if self.revision_list.is_empty() {
            self.revision_list_state.select(None);
        } else {
            self.revision_list_state.select(Some(0));
            // The diff of a file goes first, also while the files are loading.
            let shows_nothing = self.diff_source == DiffSource::Nothing
                && self.file_list.is_empty()
                && !self.jobs.is_running(Slot::Diff);
            if shows_nothing || self.active_window == ActiveWindow::Revisions {
                self.refresh_revision_diff();
            }
        }
    }

    fn newest_revision(&self) -> Option<u64> {
        let newest = self.revision_list.first()?;
        Self::revision_number(&newest.revision).parse().ok()
    }

    /// Tell the user what others committed after the revision `last_seen`.
    fn announce_new_revisions(&mut self, last_seen: Option<u64>) {
        // Something the user is still reading goes first.
        if self.notice.is_some() {
            return;
        }
        let is_new =
            |r: &&SvnRevision| Self::revision_number(&r.revision).parse::<u64>().ok() > last_seen;
        let new: Vec<&SvnRevision> = self.revision_list.iter().take_while(is_new).collect();
        let text = match new.as_slice() {
            [only] => format!(
                "New: {} by {}: {}",
                only.revision, only.author, only.message
            ),
            _ => format!("{} new revisions on the server", new.len()),
        };
        self.show_info(text);
    }

    /// Load older revisions when the cursor reaches the end of the list.
    pub(super) fn load_more_at_end(&mut self) {
        let is_at_end =
            self.revision_list_state.selected() == self.revision_list.len().checked_sub(1);
        // A list shorter than the limit already has everything.
        let has_more = self.revision_list.len() >= self.revision_log_limit;
        if is_at_end && has_more && !self.jobs.is_running(Slot::Log) {
            self.load_more_revisions();
        }
    }

    fn selected_revision(&self) -> Option<&SvnRevision> {
        self.revision_list.get(self.revision_list_state.selected()?)
    }

    /// The number of the selected revision, without the leading `r`.
    pub(super) fn selected_revision_number(&self) -> Option<String> {
        let number = Self::revision_number(&self.selected_revision()?.revision);
        let is_valid = !number.is_empty() && number.chars().all(|c| c.is_ascii_digit());
        is_valid.then(|| number.to_string())
    }

    /// How many of the loaded revisions are newer than the working copy.
    pub fn newer_revisions(&self) -> usize {
        let number = |r: &str| r.parse::<u64>().ok();
        let Some(current) = self.working_copy_revision.as_deref().and_then(number) else {
            return 0;
        };
        self.revision_list
            .iter()
            .filter_map(|r| number(Self::revision_number(&r.revision)))
            .filter(|&r| r > current)
            .count()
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
        let (Some(revision), Some(number)) =
            (self.selected_revision(), self.selected_revision_number())
        else {
            return;
        };
        let heading = format!(
            "Revision {}: {} | {} | {}",
            revision.revision, revision.author, revision.date, revision.message
        );
        let url = self.repository_url.clone();
        let source = DiffSource::Revision(number.clone());
        self.load_diff(source, Some(heading), false, move |svn| {
            svn.diff_revision(&number, url.as_deref())
        });
    }

    /// List the files changed in the selected revision, and show the first.
    pub fn refresh_revision_files(&mut self) {
        let Some(number) = self.selected_revision_number() else {
            return;
        };
        if self.revision_files_of.as_ref() == Some(&number) {
            self.refresh_revision_file_diff();
            return;
        }
        // Don't leave the files of another revision on screen.
        self.revision_files.clear();
        self.revision_files_of = None;
        self.revision_file_list_state.select(None);

        let url = self.repository_url.clone();
        let label = "Loading files in revision";
        self.jobs
            .start(Slot::RevisionFiles, label, &self.svn, move |svn| {
                let result = svn.diff_summary(&number, url.as_deref());
                Box::new(move |app| match result {
                    Ok(output) => {
                        app.revision_files = svn::parse_diff_summary(&output);
                        app.revision_files_of = Some(number);
                        if !app.revision_files.is_empty() {
                            app.revision_file_list_state.select(Some(0));
                        }
                        if app.active_window == ActiveWindow::RevisionFiles {
                            app.refresh_revision_file_diff();
                        }
                    }
                    Err(e) => app.show_error(e),
                })
            });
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
        self.load_more_at_end();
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
        self.load_more_at_end();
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
        let selected = self.revision_file_list_state.selected();
        let Some(file) = selected.and_then(|i| self.revision_files.get(i)) else {
            return;
        };
        let Some(number) = self.revision_files_of.clone() else {
            return;
        };
        let path = file.path.clone();
        let source = DiffSource::RevisionFile {
            revision: number.clone(),
            path: path.clone(),
            status: file.status.clone(),
        };
        let heading = format!("Revision r{number} file: {path}");
        self.load_diff(source, Some(heading), false, move |svn| {
            svn.diff_revision(&number, Some(&path))
        });
    }

    pub fn update_to_revision(&mut self) {
        let Some(number) = self.selected_revision_number() else {
            return;
        };
        if self.is_busy() {
            return;
        }
        info!("Updating working copy to revision {number}");
        self.start_action(&format!("Updating to r{number}"), move |svn| {
            let result = svn.update(&number);
            Box::new(move |app| {
                match result {
                    Ok(output) if svn::has_conflicts(&output) => {
                        app.show_error(format!("Updated to r{number}, with conflicts to resolve"));
                    }
                    Ok(_) => app.show_info(format!("Updated to r{number}")),
                    Err(e) => app.show_error(e),
                }
                app.refresh_status();
            })
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
