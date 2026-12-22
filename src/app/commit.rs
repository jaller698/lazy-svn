//! The commit popup: message editing, draft persistence and `svn commit`.

use super::conflicts::conflict_among;
use super::{AfterEditing, App};
use crate::svn::Svn;
use crate::text::TextInput;
use crate::types::{ActiveWindow, CommitField, SvnFile};
use log::{info, warn};
use std::fs;
use std::path::Path;

/// What the user fills in to commit.
#[derive(Default)]
pub struct CommitForm {
    pub message: TextInput,
    pub username: TextInput,
    /// Kept only until the commit is done or cancelled, and never written to
    /// disk. SVN before 1.10 can only take it as an argument, and then other
    /// users can see it in the list of processes while `svn` runs.
    pub password: TextInput,
    /// The field that receives what the user types.
    pub active_field: CommitField,
}

impl CommitForm {
    pub fn active_input(&mut self) -> &mut TextInput {
        match self.active_field {
            CommitField::Message => &mut self.message,
            CommitField::Username => &mut self.username,
            CommitField::Password => &mut self.password,
        }
    }
}

impl App {
    /// Open the commit window, with the draft if there is one.
    pub fn open_commit_window(&mut self) {
        if let Some(conflict) = conflict_among(&self.files_to_commit()) {
            self.show_error(conflict);
            return;
        }
        self.load_draft_if_empty();
        self.active_window = ActiveWindow::Commit;
    }

    /// Write the message in an editor right away, and commit when it is saved.
    pub fn commit_with_editor(&mut self) {
        self.load_draft_if_empty();
        self.edit_commit_message(AfterEditing::Commit);
    }

    fn load_draft_if_empty(&mut self) {
        if self.commit.message.is_empty() {
            self.load_commit_draft();
        }
    }

    /// Close the commit window. The message stays available as a draft.
    pub fn cancel_commit(&mut self) {
        self.save_commit_draft();
        self.active_window = ActiveWindow::ChangedFiles;
        self.commit = CommitForm::default();
    }

    /// The marked files, or all changed files if none are marked.
    pub fn files_to_commit(&self) -> Vec<SvnFile> {
        let mut files: Vec<SvnFile> = self
            .file_list
            .iter()
            .filter(|f| self.selected_files.is_empty() || self.selected_files.contains(&f.path))
            .cloned()
            .collect();
        files.sort_by(|a, b| a.path.cmp(&b.path));
        files
    }

    /// Persist the current commit message to disk as a draft so it survives
    /// Esc cancellations and commit failures.
    pub fn save_commit_draft(&self) {
        self.save_commit_draft_to(&self.paths.commit_draft());
    }

    fn save_commit_draft_to(&self, path: &Path) {
        if self.commit.message.is_empty() {
            self.clear_commit_draft_at(path);
            return;
        }
        if let Some(parent) = path.parent() {
            if let Err(e) = fs::create_dir_all(parent) {
                warn!("Could not create draft directory {:?}: {}", parent, e);
                return;
            }
        }
        if let Err(e) = fs::write(path, self.commit.message.text()) {
            warn!("Failed to save commit draft {:?}: {}", path, e);
        } else {
            info!("Saved commit draft to {:?}", path);
        }
    }

    /// Load a previously saved commit draft from disk into the message field,
    /// placing the cursor at the end.  Does nothing if no draft exists.
    pub fn load_commit_draft(&mut self) {
        self.load_commit_draft_from(&self.paths.commit_draft());
    }

    fn load_commit_draft_from(&mut self, path: &Path) {
        if !path.exists() {
            return;
        }
        match fs::read_to_string(path) {
            Ok(content) if !content.is_empty() => {
                self.commit.message.set(content);
                info!("Loaded commit draft from {:?}", path);
            }
            Ok(_) => {}
            Err(e) => warn!("Failed to load commit draft {:?}: {}", path, e),
        }
    }

    /// Remove the draft file from disk (called after a successful commit).
    pub fn clear_commit_draft(&self) {
        self.clear_commit_draft_at(&self.paths.commit_draft());
    }

    fn clear_commit_draft_at(&self, path: &Path) {
        if path.exists() {
            if let Err(e) = fs::remove_file(path) {
                warn!("Failed to remove commit draft {:?}: {}", path, e);
            } else {
                info!("Removed commit draft {:?}", path);
            }
        }
    }

    /// Run `svn commit` on the marked files, or all if none are marked.
    pub fn do_commit(&mut self) {
        self.commit_files(self.files_to_commit());
    }

    /// Run `svn commit` in the background with what the user filled in.
    /// The window closes at once. If the commit fails, the message and the marks
    /// are kept, so that the user can open it again and retry.
    pub(super) fn commit_files(&mut self, files: Vec<SvnFile>) {
        let message = self.commit.message.text().trim().to_string();
        if message.is_empty() {
            self.show_error("Write a commit message first");
            return;
        }
        if files.is_empty() {
            self.show_error("There is nothing to commit");
            return;
        }
        if let Some(conflict) = conflict_among(&files) {
            self.show_error(conflict);
            return;
        }
        if self.is_busy() {
            return;
        }

        // The message must survive a failed commit, even if the app is closed.
        self.save_commit_draft();
        self.active_window = ActiveWindow::ChangedFiles;
        let username = self.commit.username.text().to_string();
        let password = self.commit.password.text().to_string();
        self.start_action("Committing", move |svn| {
            let result = run_commit(svn, &message, &username, &password, &files);
            Box::new(move |app| {
                match result {
                    Ok(()) => {
                        app.forget_commit();
                        app.show_info(format!("Committed {} item(s)", files.len()));
                    }
                    Err(e) => app.show_error(format!("{e}\nPress c to try again")),
                }
                // Also after a failure: files may have been added by then.
                app.refresh_status();
                app.refresh_log();
            })
        });
    }

    /// Clear everything about a commit that went through.
    fn forget_commit(&mut self) {
        info!("svn commit succeeded");
        self.selected_files.clear();
        self.save_selection();
        self.commit = CommitForm::default();
        self.clear_commit_draft();
    }
}

fn run_commit(
    svn: &Svn,
    message: &str,
    username: &str,
    password: &str,
    files: &[SvnFile],
) -> Result<(), String> {
    let with_status = |status: &str| -> Vec<&str> {
        files
            .iter()
            .filter(|f| f.status == status)
            .map(|f| f.path.as_str())
            .collect()
    };

    // Unversioned files have to be added first, or SVN refuses with E200009.
    let unversioned = with_status("?");
    if !unversioned.is_empty() {
        info!("Adding {} unversioned file(s)", unversioned.len());
        svn.add(&unversioned)?;
    }

    // Likewise, record missing files as deleted.
    let missing = with_status("!");
    if !missing.is_empty() {
        info!("Deleting {} missing file(s)", missing.len());
        svn.delete(&missing)?;
    }

    info!("Running svn commit for {} file(s)", files.len());
    let paths: Vec<&str> = files.iter().map(|f| f.path.as_str()).collect();
    svn.commit(message, username, password, &paths)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::svn_file;

    #[test]
    fn test_save_and_load_commit_draft() {
        let tmp = tempfile::tempdir().unwrap();
        let draft = tmp.path().join("commit_draft.txt");

        let mut app = App::test_new();
        app.commit.message.set("my draft message");
        app.save_commit_draft_to(&draft);

        // A second app instance should load the draft.
        let mut app2 = App::test_new();
        assert!(app2.commit.message.is_empty());
        app2.load_commit_draft_from(&draft);
        assert_eq!(app2.commit.message.text(), "my draft message");

        // clear_commit_draft should remove the file.
        app2.clear_commit_draft_at(&draft);
        let mut app3 = App::test_new();
        app3.load_commit_draft_from(&draft);
        assert!(app3.commit.message.is_empty());
    }

    #[test]
    fn test_save_empty_draft_removes_file() {
        let tmp = tempfile::tempdir().unwrap();
        let draft = tmp.path().join("commit_draft.txt");

        let mut app = App::test_new();
        app.commit.message.set("initial draft");
        app.save_commit_draft_to(&draft);
        assert!(draft.exists());

        // Now clear and save again – should remove the draft file.
        app.commit.message.set("");
        app.save_commit_draft_to(&draft);

        let mut app2 = App::test_new();
        app2.load_commit_draft_from(&draft);
        assert!(app2.commit.message.is_empty());
    }

    #[test]
    fn test_do_commit_empty_message_is_refused() {
        let mut app = App::test_new();
        app.commit.message.set("   "); // only whitespace
        app.file_list = vec![svn_file("M", "foo.rs")];
        app.do_commit();
        assert!(app.notice.as_ref().is_some_and(|n| n.is_error));
        assert!(!app.jobs.any_running());
    }

    #[test]
    fn test_do_commit_no_files_is_refused() {
        let mut app = App::test_new();
        app.commit.message.set("fix: something");
        // file_list and selected_files are both empty.
        app.do_commit();
        assert!(app.notice.as_ref().is_some_and(|n| n.is_error));
        assert!(!app.jobs.any_running());
    }
}
