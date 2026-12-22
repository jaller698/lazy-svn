//! Application state, shared by every panel.
//!
//! Each submodule adds the `App` methods for one panel or feature.

mod branches;
mod commit;
mod diff;
mod files;
mod hunk;
mod ignore;
mod nvim;
mod revisions;
#[cfg(test)]
mod svn_tests;
mod trash;

use crate::paths::Paths;
use crate::svn::Svn;
use crate::types::{
    ActiveWindow, Branch, CommitField, FileTreeNode, SvnFile, SvnRevision, SvnRevisionFile,
};
use ratatui::text::Line;
use ratatui::widgets::ListState;
use std::collections::HashSet;
use std::path::PathBuf;

use hunk::HunkTarget;
use trash::Trash;

const REVISION_LOAD_BATCH_SIZE: usize = 50;

/// A message for the status bar. It goes away at the next key press.
#[derive(Debug, PartialEq, Clone)]
pub struct Notice {
    pub text: String,
    pub is_error: bool,
}

pub struct App {
    pub svn: Svn,
    pub paths: Paths,
    pub notice: Option<Notice>,
    pub active_window: ActiveWindow,
    /// Window that was active before the help popup was opened; used to
    /// restore focus when help is closed.
    pub prev_window: Option<ActiveWindow>,
    pub file_list: Vec<SvnFile>,
    pub file_list_state: ListState,
    /// Flat list of tree entries currently visible (respects collapsed dirs).
    pub visible_items: Vec<FileTreeNode>,
    /// Set of directory paths (with trailing `/`) that are currently collapsed.
    pub collapsed_dirs: HashSet<String>,
    /// Set of file paths that the user has marked for the next commit.
    pub selected_files: HashSet<String>,
    pub branch_list: Vec<Branch>,
    /// Why there are no branches to list, if that failed.
    pub branch_error: Option<String>,
    pub branch_list_state: ListState,
    pub current_diff: Vec<Line<'static>>,
    pub diff_scroll: u16,
    /// The working-copy file path whose diff is currently shown, or `None`
    /// when the diff shows a revision or nothing.
    pub current_diff_file: Option<String>,
    pub revision_list: Vec<SvnRevision>,
    pub revision_log_limit: usize,
    pub revision_list_state: ListState,
    /// Files changed in the currently selected revision (populated by
    /// `refresh_revision_files()`).
    pub revision_files: Vec<SvnRevisionFile>,
    pub revision_file_list_state: ListState,
    pub working_copy_revision: Option<String>,
    pub repository_url: Option<String>,
    /// Commit message being composed in the commit popup.
    pub commit_message: String,
    /// Byte offset of the cursor within `commit_message`.
    /// Always kept at a valid UTF-8 char boundary.
    pub commit_message_cursor: usize,
    /// Optional SVN username for the commit.
    pub commit_username: String,
    /// Optional SVN password for the commit.
    /// The password is stored as a plain `String` and is cleared immediately after
    /// the commit completes or is cancelled. It is never written to disk by this
    /// application, but may briefly be visible in process argument lists when passed
    /// to `svn` via `--password`. Users who require stronger security should rely on
    /// SVN's own credential caching (~/.subversion/auth) instead.
    pub commit_password: String,
    /// Which field is currently active in the commit popup.
    pub commit_active_field: CommitField,
    /// Targets pending y/n confirmation before `svn delete` runs.
    pub delete_targets: Vec<String>,
    /// Targets pending y/n confirmation before `svn revert` runs.
    pub revert_targets: Vec<String>,
    /// The hunk pending y/n confirmation before it is reverted.
    pub hunk_target: Option<HunkTarget>,
    /// The branch pending y/n confirmation before `svn switch` runs.
    pub switch_target: Option<Branch>,
    /// What the last `svn delete` removed; cleared after undo.
    pub last_backup: Option<Trash>,
    /// Patterns loaded from `~/.config/lazysvn/ignore`; files matching any of
    /// these are hidden from the Files panel.
    pub ignore_patterns: Vec<String>,
    /// The file path pending y/n confirmation before being added to the ignore file.
    pub ignore_target: Option<String>,
}

impl App {
    /// Load everything for the working copy in the current directory.
    pub fn new() -> App {
        let svn = Svn {
            dir: PathBuf::from("."),
        };
        App::open(svn, Paths::from_env())
    }

    fn open(svn: Svn, paths: Paths) -> App {
        let mut app = App::empty(svn, paths);
        app.load_ignore_patterns();
        app.refresh_status();
        app.load_selection();
        app.refresh_branches();
        app.refresh_log();
        // Loading the log shows a revision, but the cursor is on a file.
        app.refresh_diff();
        app
    }

    /// The initial state, without running any SVN commands.
    fn empty(svn: Svn, paths: Paths) -> App {
        App {
            svn,
            paths,
            notice: None,
            active_window: ActiveWindow::ChangedFiles,
            prev_window: None,
            file_list: Vec::new(),
            file_list_state: ListState::default(),
            visible_items: Vec::new(),
            collapsed_dirs: HashSet::new(),
            selected_files: HashSet::new(),
            branch_list: Vec::new(),
            branch_error: None,
            branch_list_state: ListState::default(),
            current_diff: vec![String::from("Select a file to see diff").into()],
            diff_scroll: 0,
            current_diff_file: None,
            revision_list: Vec::new(),
            revision_log_limit: REVISION_LOAD_BATCH_SIZE,
            revision_list_state: ListState::default(),
            revision_files: Vec::new(),
            revision_file_list_state: ListState::default(),
            working_copy_revision: None,
            repository_url: None,
            commit_message: String::new(),
            commit_message_cursor: 0,
            commit_username: String::new(),
            commit_password: String::new(),
            commit_active_field: CommitField::Message,
            delete_targets: Vec::new(),
            revert_targets: Vec::new(),
            hunk_target: None,
            switch_target: None,
            last_backup: None,
            ignore_patterns: Vec::new(),
            ignore_target: None,
        }
    }

    /// Construct a minimal `App` for use in tests without running any SVN commands.
    #[cfg(test)]
    pub fn test_new() -> App {
        // Nothing can exist here, so tests can't touch the real settings.
        let nowhere = PathBuf::from("/dev/null/lazy-svn-test");
        let svn = Svn {
            dir: nowhere.clone(),
        };
        App::empty(svn, Paths::in_home(nowhere))
    }

    /// Tell the user that something went wrong.
    pub fn show_error(&mut self, text: impl Into<String>) {
        self.notice = Some(Notice {
            text: text.into(),
            is_error: true,
        });
    }

    /// Tell the user what just happened.
    pub fn show_info(&mut self, text: impl Into<String>) {
        self.notice = Some(Notice {
            text: text.into(),
            is_error: false,
        });
    }

    /// Return the output of an SVN command, or show its error.
    fn or_show_error(&mut self, result: Result<String, String>) -> Option<String> {
        result.map_err(|e| self.show_error(e)).ok()
    }

    /// Open the help window, saving the current active window so it can be
    /// restored when help is closed.
    pub fn open_help(&mut self) {
        self.prev_window = Some(self.active_window.clone());
        self.active_window = ActiveWindow::Help;
        log::debug!("Opened help window");
    }

    /// Close the help window and restore the previously active window.
    pub fn close_help(&mut self) {
        self.active_window = self
            .prev_window
            .take()
            .unwrap_or(ActiveWindow::ChangedFiles);
        log::debug!("Closed help window, restored to {:?}", self.active_window);
    }
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

/// Build a file entry for tests.
#[cfg(test)]
fn svn_file(status: &str, path: &str) -> SvnFile {
    SvnFile {
        status: status.to_string(),
        path: path.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_open_help_saves_prev_window_and_switches_to_help() {
        let mut app = App::test_new();
        app.active_window = ActiveWindow::Branches;
        app.open_help();
        assert_eq!(app.active_window, ActiveWindow::Help);
        assert_eq!(app.prev_window, Some(ActiveWindow::Branches));
    }

    #[test]
    fn test_close_help_restores_prev_window() {
        let mut app = App::test_new();
        app.active_window = ActiveWindow::Revisions;
        app.open_help();
        app.close_help();
        assert_eq!(app.active_window, ActiveWindow::Revisions);
        assert_eq!(app.prev_window, None);
    }

    #[test]
    fn test_close_help_without_prev_window_defaults_to_changed_files() {
        let mut app = App::test_new();
        app.active_window = ActiveWindow::Help;
        app.prev_window = None;
        app.close_help();
        assert_eq!(app.active_window, ActiveWindow::ChangedFiles);
    }
}
