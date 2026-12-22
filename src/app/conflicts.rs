//! Conflicts: keeping SVN's own files out of the way, and marking conflicts as
//! resolved. The user resolves them in an editor; see `editor`.

use super::App;
use crate::svn::Svn;
use crate::types::{ActiveWindow, SvnFile};
use log::info;
use std::fs;

/// How the lines that SVN puts above a conflict in a file start.
const CONFLICT_MARKER: &[u8] = b"<<<<<<< ";

/// Says what to do about conflicts, after `what` caused them.
pub(super) fn conflict_notice(what: &str) -> String {
    format!("{what}, with conflicts in the files marked C. {HOW_TO_RESOLVE}")
}

const HOW_TO_RESOLVE: &str = "Press e to edit a file, and then m to mark it as resolved";

/// Whether SVN made `path` for a conflict in `file`, such as `a.txt.mine` or
/// `a.txt.r12` for `a.txt`. It removes these when the conflict is resolved.
fn is_conflict_helper(path: &str, file: &str) -> bool {
    let is_number = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    let is_revision = |text: &str| text.strip_prefix('r').is_some_and(is_number);
    // A conflict in the properties of a folder is described inside it.
    if path.strip_prefix(file) == Some("/dir_conflicts.prej") || path == "dir_conflicts.prej" {
        return true;
    }
    let Some(suffix) = path.strip_prefix(file).and_then(|s| s.strip_prefix('.')) else {
        return false;
    };
    let merged = ["merge-left.", "merge-right."];
    matches!(suffix, "mine" | "working" | "prej")
        || is_revision(suffix)
        || merged
            .iter()
            .any(|side| suffix.strip_prefix(side).is_some_and(is_revision))
}

/// The number of the first line with a conflict, counting from 1.
pub(super) fn first_conflict_line(content: &[u8]) -> Option<usize> {
    let mut lines = content.split(|&b| b == b'\n');
    lines
        .position(|line| line.starts_with(CONFLICT_MARKER))
        .map(|i| i + 1)
}

fn has_conflict_markers(svn: &Svn, path: &str) -> bool {
    fs::read(svn.dir.join(path)).is_ok_and(|content| first_conflict_line(&content).is_some())
}

/// Why `files` can't be committed, if there is a conflict among them. SVN
/// refuses too, but only after the other files have been added.
pub(super) fn conflict_among(files: &[SvnFile]) -> Option<String> {
    let conflicts: Vec<&str> = files
        .iter()
        .filter(|f| f.status == "C")
        .map(|f| f.path.as_str())
        .collect();
    match conflicts.as_slice() {
        [] => None,
        [path] => Some(format!(
            "Resolve the conflict in {path} first. {HOW_TO_RESOLVE}"
        )),
        _ => Some(format!(
            "Resolve the conflicts in {} files first. {HOW_TO_RESOLVE}",
            conflicts.len()
        )),
    }
}

impl App {
    /// Leave out the unversioned files that belong to a conflict.
    pub(super) fn hide_conflict_helpers(&mut self) {
        let conflicts: Vec<String> = self
            .file_list
            .iter()
            .filter(|f| f.status == "C")
            .map(|f| f.path.clone())
            .collect();
        self.file_list.retain(|f| {
            let is_helper = |conflict: &String| is_conflict_helper(&f.path, conflict);
            f.status != "?" || !conflicts.iter().any(is_helper)
        });
    }

    /// The conflicts that `mark_as_resolved` is about: in the file that the diff
    /// shows, or in the file or folder under the cursor.
    pub fn conflicts_in_focus(&self) -> Vec<String> {
        let path = match self.focused_panel() {
            ActiveWindow::ChangedFiles => self.path_under_cursor(),
            ActiveWindow::Diff => self.current_diff_file(),
            _ => None,
        };
        let Some(path) = path else {
            return Vec::new();
        };
        let is_in_focus =
            |file: &str| file == path || (path.ends_with('/') && file.starts_with(path));
        self.file_list
            .iter()
            .filter(|f| f.status == "C" && is_in_focus(&f.path))
            .map(|f| f.path.clone())
            .collect()
    }

    /// Mark conflicts as resolved. Ask first if a file still has the markers
    /// that SVN put in it.
    pub fn mark_as_resolved(&mut self) {
        let paths = self.conflicts_in_focus();
        if paths.is_empty() {
            self.show_error("There is no conflict to mark as resolved here");
            return;
        }
        if paths.iter().any(|p| has_conflict_markers(&self.svn, p)) {
            self.resolve_targets = paths;
            self.open_popup(ActiveWindow::ConfirmResolve);
        } else {
            self.resolve(paths);
        }
    }

    /// Called when the user confirms the prompt (presses 'y').
    pub fn confirm_resolve(&mut self) {
        self.close_popup();
        let paths = std::mem::take(&mut self.resolve_targets);
        if !paths.is_empty() && !self.is_busy() {
            self.resolve(paths);
        }
    }

    fn resolve(&mut self, paths: Vec<String>) {
        info!("Marking {} conflict(s) as resolved", paths.len());
        self.start_action("Marking as resolved", move |svn| {
            let result = svn.resolve(&paths);
            Box::new(move |app| {
                match (result, paths.as_slice()) {
                    (Ok(_), [path]) => app.show_info(format!("Marked {path} as resolved")),
                    (Ok(_), _) => {
                        app.show_info(format!("Marked {} files as resolved", paths.len()));
                    }
                    (Err(e), _) => app.show_error(e),
                }
                app.refresh_status();
            })
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::svn_file;

    #[test]
    fn test_is_conflict_helper() {
        for name in [
            "a.txt.mine",
            "a.txt.r12",
            "a.txt.working",
            "a.txt.merge-left.r3",
            "a.txt.merge-right.r4",
            "a.txt.prej",
        ] {
            assert!(is_conflict_helper(name, "a.txt"), "{name}");
        }
        assert!(is_conflict_helper("dir/dir_conflicts.prej", "dir"));
        for name in ["a.txt", "a.txt.r", "a.txt.rs", "a.txt.bak", "b.txt.mine"] {
            assert!(!is_conflict_helper(name, "a.txt"), "{name}");
        }
    }

    #[test]
    fn test_helpers_are_only_hidden_during_a_conflict() {
        let mut app = App::test_new();
        app.file_list = vec![
            svn_file("C", "a.txt"),
            svn_file("?", "a.txt.mine"),
            svn_file("M", "b.txt"),
            svn_file("?", "b.txt.mine"),
        ];
        app.hide_conflict_helpers();
        let paths: Vec<&str> = app.file_list.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, ["a.txt", "b.txt", "b.txt.mine"]);
    }

    #[test]
    fn test_first_conflict_line() {
        assert_eq!(
            first_conflict_line(b"a\nb\n<<<<<<< .mine\nc\n=======\n"),
            Some(3)
        );
        assert_eq!(first_conflict_line(b"a\n=======\n"), None);
    }

    #[test]
    fn test_a_folder_stands_for_the_conflicts_inside() {
        let mut app = App::test_new();
        app.file_list = vec![
            svn_file("C", "src/a.rs"),
            svn_file("M", "src/b.rs"),
            svn_file("C", "srcs.rs"),
        ];
        app.rebuild_visible_items();
        app.file_list_state.select(Some(0));
        assert_eq!(app.conflicts_in_focus(), ["src/a.rs"]);
    }
}
