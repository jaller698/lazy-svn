//! Writing the commit message in Neovim, or in the user's editor when lazySVN
//! runs outside Neovim.

use super::App;
use super::nvim::{nvim_server_address, run_in_nvim, vim_single_quote};
use crate::jobs::Slot;
use crate::types::{ActiveWindow, SvnFile};
use log::warn;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Below this line nothing belongs to the message. It looks like the one Git
/// uses, because editors and language servers know that one.
const IGNORE_BELOW: &str = "# ------------------------ >8 ------------------------";

/// What to do with the message after the user saved it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AfterEditing {
    Commit,
    OpenCommitWindow,
}

/// A message to be edited in a program that needs the whole terminal.
pub struct EditorRequest {
    file: PathBuf,
    after: AfterEditing,
    files: Vec<SvnFile>,
}

/// What the editor starts with: the message, and what will be committed.
fn editor_text(message: &str, files: &[SvnFile], after: AfterEditing) -> String {
    let explanation = match after {
        AfterEditing::Commit => "Save and close to commit. Close without saving to cancel.",
        AfterEditing::OpenCommitWindow => "Save and close to go back to the commit window.",
    };
    let mut text = format!("{message}\n\n{IGNORE_BELOW}\n# {explanation}\n#\n");
    for file in files {
        text.push_str(&format!("# {}    {}\n", file.status, file.path));
    }
    text
}

/// The message in what the user saved.
fn message_in(text: &str) -> String {
    let lines: Vec<&str> = text
        .lines()
        .take_while(|line| line.trim_end() != IGNORE_BELOW)
        .collect();
    lines.join("\n").trim().to_string()
}

/// Write `text` to a new temporary file. The name is that of a Git commit
/// message, because few tools know SVN. With it, Neovim uses the `gitcommit`
/// file type, and spelling and grammar checkers such as harper-ls just work.
fn create_message_file(text: &str) -> Result<PathBuf, String> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_nanos());
    let dir = std::env::temp_dir().join(format!("lazysvn-commit-{nanos}"));
    let file = dir.join("COMMIT_EDITMSG");
    fs::create_dir(&dir)
        .and_then(|()| fs::write(&file, text))
        .map_err(|e| format!("Could not write {}: {e}", file.display()))?;
    Ok(file)
}

/// Remove the temporary folder with the message.
fn remove_message(file: &Path) {
    if let Some(dir) = file.parent() {
        if let Err(e) = fs::remove_dir_all(dir) {
            warn!("Could not remove {}: {e}", dir.display());
        }
    }
}

/// Take the message from the file if the editor worked and saved it.
fn take_message(file: &Path, edited: Result<bool, String>) -> Result<Option<String>, String> {
    let message = match edited {
        Ok(true) => {
            // If this fails, the file stays: the message may still be in there.
            let text =
                fs::read(file).map_err(|e| format!("Could not read {}: {e}", file.display()))?;
            Ok(Some(message_in(&String::from_utf8_lossy(&text))))
        }
        Ok(false) => Ok(None),
        // The editor did not start, so there is nothing new in the file.
        Err(e) => Err(e),
    };
    remove_message(file);
    message
}

/// Open `file` in Neovim and wait until the user closes it. The Lua side
/// reports that by writing whether it was saved to a file next to it.
fn edit_in_nvim(server: &str, file: &Path, after: AfterEditing) -> Result<bool, String> {
    let commits = after == AfterEditing::Commit;
    let expression = format!(
        "v:lua.require'lazy-svn'.open_message({},v:{commits})",
        vim_single_quote(&file.to_string_lossy()),
    );
    run_in_nvim(server, &expression)?;
    let report = file.with_extension("closed");
    loop {
        match fs::read_to_string(&report).as_deref().map(str::trim) {
            Ok("saved") => return Ok(true),
            Ok("cancelled") => return Ok(false),
            // Not there yet, or not completely.
            _ => thread::sleep(Duration::from_millis(100)),
        }
    }
}

/// Run the editor of the user on `file`. Returns whether the file was saved.
fn edit_in_terminal(file: &Path) -> Result<bool, String> {
    // SVN looks at the same variables in the same order.
    let editor = ["SVN_EDITOR", "VISUAL", "EDITOR"]
        .iter()
        .filter_map(|name| std::env::var(name).ok())
        .find(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "vi".to_string());
    let modified = || fs::metadata(file).and_then(|m| m.modified()).ok();
    let before = modified();
    // Through a shell, because the variable may contain arguments.
    let status = Command::new("sh")
        .args(["-c", &format!("{editor} \"$1\""), "sh"])
        .arg(file)
        .status()
        .map_err(|e| format!("Could not run {editor}: {e}"))?;
    if status.code() == Some(127) {
        return Err(format!("Could not find the editor {editor}. Set $EDITOR"));
    }
    Ok(status.success() && modified() != before)
}

impl App {
    /// Write the commit message in Neovim, or else in `$EDITOR`.
    pub fn edit_commit_message(&mut self, after: AfterEditing) {
        if self.jobs.is_running(Slot::Editor) {
            self.show_error("The commit message is open in Neovim. Save or close it there first");
            return;
        }
        let files = self.files_to_commit();
        if files.is_empty() {
            self.show_error("There is nothing to commit");
            return;
        }
        // The message must not get lost, whatever happens to the editor.
        self.save_commit_draft();
        let text = editor_text(self.commit.message.text(), &files, after);
        let file = match create_message_file(&text) {
            Ok(file) => file,
            Err(e) => {
                self.show_error(e);
                return;
            }
        };
        self.active_window = ActiveWindow::ChangedFiles;

        let Some(server) = nvim_server_address() else {
            // The main loop runs it, because it has to hand over the terminal.
            self.editor_request = Some(EditorRequest { file, after, files });
            return;
        };
        let label = "Writing the message in Neovim";
        self.quit_confirmed = false;
        self.jobs.start(Slot::Editor, label, &self.svn, move |_| {
            let result = take_message(&file, edit_in_nvim(&server, &file, after));
            Box::new(move |app| app.finish_editing(result, after, &files))
        });
    }

    /// Run the editor on the terminal, which has to be free.
    pub fn run_editor(&mut self, request: EditorRequest) {
        let EditorRequest { file, after, files } = request;
        let result = take_message(&file, edit_in_terminal(&file));
        self.finish_editing(result, after, &files);
    }

    /// Take over the message from the editor. `None` means it was not saved.
    fn finish_editing(
        &mut self,
        result: Result<Option<String>, String>,
        after: AfterEditing,
        files: &[SvnFile],
    ) {
        let message = match result {
            Ok(message) => message,
            Err(e) => {
                self.show_error(e);
                self.show_commit_window();
                return;
            }
        };
        let was_saved = message.is_some();
        if let Some(message) = message {
            self.commit.message.set(message);
            self.save_commit_draft();
        }
        match after {
            AfterEditing::OpenCommitWindow => self.show_commit_window(),
            AfterEditing::Commit if !was_saved => self.show_info("Commit cancelled"),
            AfterEditing::Commit if self.commit.message.text().is_empty() => {
                self.show_info("Commit cancelled, because the message is empty");
            }
            AfterEditing::Commit => {
                // Exactly what the editor listed, also if more changed since.
                let mut now = self.file_list.clone();
                now.retain(|f| files.iter().any(|listed| listed.path == f.path));
                self.commit_files(now);
            }
        }
    }

    fn show_commit_window(&mut self) {
        if self.focused_panel() == self.active_window {
            self.active_window = ActiveWindow::Commit;
        } else {
            // Don't replace a popup the user is answering.
            self.show_info("Your commit message is ready. Press c to go on");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::svn_file;

    #[test]
    fn test_message_survives_the_editor() {
        let files = [svn_file("M", "a.txt")];
        let text = editor_text("Fix it\n\nDetails", &files, AfterEditing::Commit);
        assert!(text.contains("# M    a.txt"));
        assert_eq!(message_in(&text), "Fix it\n\nDetails");
        let empty = editor_text("", &files, AfterEditing::Commit);
        assert_eq!(message_in(&empty), "");
        // Lines with a # above the marker are part of the message.
        assert_eq!(message_in("# 12: fix\r\nmore\n"), "# 12: fix\nmore");
    }

    #[test]
    fn test_only_a_saved_message_is_used() {
        let mut app = App::test_new();
        app.commit.message.set("before");
        app.finish_editing(Ok(None), AfterEditing::OpenCommitWindow, &[]);
        assert_eq!(app.commit.message.text(), "before");
        assert_eq!(app.active_window, ActiveWindow::Commit);

        app.active_window = ActiveWindow::ChangedFiles;
        app.finish_editing(Ok(None), AfterEditing::Commit, &[]);
        app.finish_editing(Ok(Some(String::new())), AfterEditing::Commit, &[]);
        assert!(!app.jobs.any_running());
    }

    #[test]
    fn test_does_not_replace_an_open_popup() {
        let mut app = App::test_new();
        app.active_window = ActiveWindow::ConfirmDelete;
        let message = Some("new".to_string());
        app.finish_editing(Ok(message), AfterEditing::OpenCommitWindow, &[]);
        assert_eq!(app.active_window, ActiveWindow::ConfirmDelete);
        assert_eq!(app.commit.message.text(), "new");
    }
}
