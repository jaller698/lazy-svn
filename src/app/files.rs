//! The Files panel: working-copy status, the file tree, marking files, and
//! the add, delete, undo and revert actions.

use super::App;
use super::ignore::matches_ignore_pattern;
use crate::paths;
use crate::svn;
use crate::types::{ActiveWindow, FileTreeNode, SvnFile};
use log::{debug, error, info, warn};
use std::collections::{BTreeSet, HashSet};
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

impl App {
    pub fn refresh_status(&mut self) {
        debug!("Refreshing SVN status");
        let output = svn::status().map(|o| svn::stdout(&o)).unwrap_or_default();

        let patterns = self.ignore_patterns.clone();
        self.file_list = svn::parse_status(&output)
            .into_iter()
            .filter(|f| !patterns.iter().any(|p| matches_ignore_pattern(&f.path, p)))
            .collect();

        info!("SVN status: {} changed file(s)", self.file_list.len());

        self.rebuild_visible_items();

        if !self.visible_items.is_empty() && self.file_list_state.selected().is_none() {
            // Select the first file entry (skip directory rows at the top).
            let first_file = self
                .visible_items
                .iter()
                .position(|n| matches!(n, FileTreeNode::File { .. }));
            if let Some(idx) = first_file {
                self.file_list_state.select(Some(idx));
                self.refresh_diff();
            } else {
                self.file_list_state.select(Some(0));
            }
        }

        self.refresh_working_copy_revision();
    }

    /// Rebuild `visible_items` from `file_list` while honouring `collapsed_dirs`.
    /// The current selection index is clamped so it stays in-bounds.
    pub(super) fn rebuild_visible_items(&mut self) {
        let mut result = Vec::new();
        Self::build_tree_for_prefix("", 0, &self.file_list, &self.collapsed_dirs, &mut result);
        self.visible_items = result;

        // Keep the selection in-bounds after a rebuild.
        let len = self.visible_items.len();
        if len == 0 {
            self.file_list_state.select(None);
        } else if let Some(sel) = self.file_list_state.selected() {
            if sel >= len {
                self.file_list_state.select(Some(len - 1));
            }
        }
    }

    /// Recursively populate `result` with the visible entries rooted at `prefix`.
    ///
    /// * Directories are listed first (alphabetically), then files at the
    ///   same level.
    /// * Children of a collapsed directory are omitted.
    fn build_tree_for_prefix(
        prefix: &str,
        depth: usize,
        file_list: &[SvnFile],
        collapsed_dirs: &HashSet<String>,
        result: &mut Vec<FileTreeNode>,
    ) {
        let mut subdirs: BTreeSet<String> = BTreeSet::new();
        let mut files_at_level: Vec<&SvnFile> = Vec::new();

        for file in file_list {
            if !file.path.starts_with(prefix) {
                continue;
            }
            let rest = &file.path[prefix.len()..];
            if let Some(slash_pos) = rest.find('/') {
                // There is a sub-directory component – record the immediate child dir.
                let subdir = format!("{}{}/", prefix, &rest[..slash_pos]);
                subdirs.insert(subdir);
            } else {
                files_at_level.push(file);
            }
        }

        // Emit directory rows and recurse into them (unless collapsed).
        for dir_path in &subdirs {
            let trimmed = dir_path.trim_end_matches('/');
            let name = trimmed.rsplit('/').next().unwrap_or(trimmed).to_string();
            let collapsed = collapsed_dirs.contains(dir_path.as_str());
            result.push(FileTreeNode::Dir {
                path: dir_path.clone(),
                name,
                depth,
                collapsed,
            });
            if !collapsed {
                Self::build_tree_for_prefix(dir_path, depth + 1, file_list, collapsed_dirs, result);
            }
        }

        // Emit file rows at this level (sorted by path for stability).
        files_at_level.sort_by(|a, b| a.path.cmp(&b.path));
        for file in files_at_level {
            let name = file
                .path
                .rsplit('/')
                .next()
                .unwrap_or(&file.path)
                .to_string();
            result.push(FileTreeNode::File {
                status: file.status.clone(),
                path: file.path.clone(),
                name,
                depth,
            });
        }
    }

    /// Toggle the collapsed state of the directory that is currently selected,
    /// then rebuild the visible items.
    pub fn toggle_folder(&mut self) {
        if let Some(i) = self.file_list_state.selected() {
            if let Some(FileTreeNode::Dir { path, .. }) = self.visible_items.get(i) {
                let path = path.clone();
                if self.collapsed_dirs.contains(&path) {
                    self.collapsed_dirs.remove(&path);
                } else {
                    self.collapsed_dirs.insert(path);
                }
                self.rebuild_visible_items();
            }
        }
    }

    /// Toggle whether the currently selected item is marked.
    /// - For a **file**: toggle that single file.
    /// - For a **directory**: toggle all files under that directory prefix.
    ///   If all children are already selected, they are deselected; otherwise all are selected.
    pub fn toggle_file_selection(&mut self) {
        if let Some(i) = self.file_list_state.selected() {
            match self.visible_items.get(i).cloned() {
                Some(FileTreeNode::File { path, .. }) => {
                    if self.selected_files.contains(&path) {
                        self.selected_files.remove(&path);
                    } else {
                        self.selected_files.insert(path);
                    }
                }
                Some(FileTreeNode::Dir { path: dir_path, .. }) => {
                    // `dir_path` always ends with `/` (e.g. `"src/"`), so
                    // `starts_with` only matches real children and not paths
                    // that merely share a common prefix (e.g. `"srcbar/..."`).
                    let children: Vec<String> = self
                        .file_list
                        .iter()
                        .filter(|f| f.path.starts_with(dir_path.as_str()))
                        .map(|f| f.path.clone())
                        .collect();

                    if children.is_empty() {
                        return;
                    }

                    let all_selected = children.iter().all(|p| self.selected_files.contains(p));

                    if all_selected {
                        for p in &children {
                            self.selected_files.remove(p);
                        }
                    } else {
                        for p in children {
                            self.selected_files.insert(p);
                        }
                    }
                }
                None => {}
            }
        }
        self.save_selection();
    }

    pub fn next_file(&mut self) {
        let len = self.visible_items.len();
        if len == 0 {
            return;
        }
        let i = match self.file_list_state.selected() {
            Some(i) => {
                if i >= len - 1 {
                    0
                } else {
                    i + 1
                }
            }
            None => 0,
        };
        self.file_list_state.select(Some(i));
        if matches!(self.visible_items.get(i), Some(FileTreeNode::File { .. })) {
            self.refresh_diff();
        }
    }

    pub fn previous_file(&mut self) {
        let len = self.visible_items.len();
        if len == 0 {
            return;
        }
        let i = match self.file_list_state.selected() {
            Some(i) => {
                if i == 0 {
                    len - 1
                } else {
                    i - 1
                }
            }
            None => 0,
        };
        self.file_list_state.select(Some(i));
        if matches!(self.visible_items.get(i), Some(FileTreeNode::File { .. })) {
            self.refresh_diff();
        }
    }

    /// Persist the current selection to disk.
    pub fn save_selection(&self) {
        self.save_selection_to(&paths::selection());
    }

    fn save_selection_to(&self, path: &Path) {
        if self.selected_files.is_empty() {
            if path.exists() && fs::remove_file(path).is_err() {
                warn!("Failed to remove selection file {:?}", path);
            }
            return;
        }
        if let Some(parent) = path.parent() {
            if let Err(e) = fs::create_dir_all(parent) {
                warn!("Could not create selection directory {:?}: {}", parent, e);
                return;
            }
        }
        let mut selected: Vec<&str> = self.selected_files.iter().map(String::as_str).collect();
        selected.sort_unstable();
        let payload = format!("{}\n", selected.join("\n"));
        if let Err(e) = fs::write(path, payload) {
            warn!("Failed to save selection {:?}: {}", path, e);
        }
    }

    /// Load persisted selection from disk, ignoring files no longer present.
    pub fn load_selection(&mut self) {
        self.load_selection_from(&paths::selection());
    }

    fn load_selection_from(&mut self, path: &Path) {
        self.selected_files.clear();
        let Ok(contents) = fs::read_to_string(path) else {
            return;
        };
        let known_files: HashSet<&str> = self.file_list.iter().map(|f| f.path.as_str()).collect();
        for line in contents.lines().map(str::trim).filter(|l| !l.is_empty()) {
            if known_files.contains(line) {
                self.selected_files.insert(line.to_string());
            }
        }
    }

    /// Run `svn add` on the marked files that have unversioned (`?`) status.
    /// If no files are marked, adds all unversioned files in the file list.
    /// Refreshes the status afterwards.
    pub fn svn_add_marked(&mut self) {
        let status_map: std::collections::HashMap<&str, &str> = self
            .file_list
            .iter()
            .map(|f| (f.path.as_str(), f.status.as_str()))
            .collect();

        let candidates: Vec<&str> = if self.selected_files.is_empty() {
            self.file_list
                .iter()
                .filter(|f| f.status == "?")
                .map(|f| f.path.as_str())
                .collect()
        } else {
            self.selected_files
                .iter()
                .filter(|p| status_map.get(p.as_str()).map_or(false, |&s| s == "?"))
                .map(|p| p.as_str())
                .collect()
        };

        if candidates.is_empty() {
            debug!("svn_add_marked: no unversioned files to add");
            return;
        }

        info!("Running svn add for {} file(s)", candidates.len());
        match svn::add(&candidates) {
            Ok(output) => {
                if !output.status.success() {
                    let stderr = svn::stderr(&output);
                    error!("svn add failed: {stderr}");
                }
            }
            Err(e) => error!("Failed to run svn add: {e}"),
        }

        self.refresh_status();
    }

    /// Run `svn delete` on the marked files/folders.
    /// If no files are marked, operates on the currently selected item.
    /// Transitions to the ConfirmDelete window so the user can confirm.
    pub fn svn_delete_marked(&mut self) {
        let targets: Vec<String> = if self.selected_files.is_empty() {
            // Fall back to whatever item is currently highlighted.
            if let Some(i) = self.file_list_state.selected() {
                match self.visible_items.get(i) {
                    Some(FileTreeNode::File { path, .. }) => vec![path.clone()],
                    Some(FileTreeNode::Dir { path, .. }) => {
                        // `path` always ends with `/` so `starts_with` is an
                        // exact directory-boundary match (won't match sibling
                        // dirs sharing a common prefix).
                        self.file_list
                            .iter()
                            .filter(|f| f.path.starts_with(path.as_str()))
                            .map(|f| f.path.clone())
                            .collect()
                    }
                    None => vec![],
                }
            } else {
                vec![]
            }
        } else {
            self.selected_files.iter().cloned().collect()
        };

        if targets.is_empty() {
            debug!("svn_delete_marked: nothing to delete");
            return;
        }

        self.delete_targets = targets;
        self.active_window = ActiveWindow::ConfirmDelete;
    }

    /// Called when the user confirms the delete prompt (presses 'y').
    /// Backs up the targets to `/tmp/lazy-svn/<timestamp>/` then runs
    /// `svn delete --force`, and stores the backup location for undo.
    pub fn confirm_delete(&mut self) {
        let targets: Vec<String> = std::mem::take(&mut self.delete_targets);
        if targets.is_empty() {
            self.active_window = ActiveWindow::ChangedFiles;
            return;
        }

        // Create a timestamped backup directory (owner-only permissions on Unix).
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let backup_dir = PathBuf::from(format!("/tmp/lazy-svn/{}", timestamp));
        if let Err(e) = fs::create_dir_all(&backup_dir) {
            error!("Failed to create backup root {:?}: {}", backup_dir, e);
        }
        #[cfg(unix)]
        {
            let perms = fs::Permissions::from_mode(0o700);
            if let Err(e) = fs::set_permissions(&backup_dir, perms) {
                error!("Failed to set permissions on backup dir: {}", e);
            }
        }

        // Copy each target file into the backup directory, preserving relative paths.
        // SVN status paths are always relative (e.g. "src/main.rs"); trim_start_matches('/')
        // is a no-op for them but keeps the join safe for absolute paths.
        for target in &targets {
            let backup_path = backup_dir.join(target.trim_start_matches('/'));
            if let Some(parent) = backup_path.parent() {
                if let Err(e) = fs::create_dir_all(parent) {
                    error!("Failed to create backup dir {:?}: {}", parent, e);
                }
            }
            if Path::new(target).is_file() {
                if let Err(e) = fs::copy(target, &backup_path) {
                    error!("Failed to backup {}: {}", target, e);
                }
            }
        }

        info!("Running svn delete for {} item(s)", targets.len());
        debug!("svn delete targets: {:?}", targets);
        match svn::delete_force(&targets) {
            Ok(output) => {
                if !output.status.success() {
                    let stderr = svn::stderr(&output);
                    error!("svn delete failed: {stderr}");
                }
            }
            Err(e) => error!("Failed to run svn delete: {e}"),
        }

        self.last_backup = Some((backup_dir, targets));
        self.selected_files.clear();
        self.save_selection();
        self.active_window = ActiveWindow::ChangedFiles;
        self.refresh_status();
    }

    /// Undo the last delete by restoring files from the backup directory.
    /// Only one level of undo is supported; calling this a second time without
    /// an intervening delete does nothing.
    pub fn undo_last_delete(&mut self) {
        let Some((backup_dir, paths)) = self.last_backup.take() else {
            debug!("undo_last_delete: nothing to undo");
            return;
        };

        info!("Undoing last delete ({} item(s))", paths.len());
        for original_path in &paths {
            let backup_path = backup_dir.join(original_path.trim_start_matches('/'));
            if backup_path.exists() {
                // Recreate parent directory if needed.
                if let Some(parent) = Path::new(original_path).parent() {
                    if !parent.as_os_str().is_empty() {
                        if let Err(e) = fs::create_dir_all(parent) {
                            error!("Failed to recreate dir {:?}: {}", parent, e);
                        }
                    }
                }
                if let Err(e) = fs::copy(&backup_path, original_path) {
                    error!("Failed to restore {}: {}", original_path, e);
                }
            } else {
                warn!(
                    "undo_last_delete: backup missing for '{}' (expected at {:?}), skipping",
                    original_path, backup_path
                );
            }
        }

        // Revert SVN state for any previously-versioned files.
        if let Err(e) = svn::revert(&paths) {
            error!("Failed to run svn revert during undo: {e}");
        }

        self.refresh_status();
    }

    /// Prepare `svn revert` for the currently highlighted item.
    /// Ignores any marked selection and always operates on the current item.
    /// Transitions to the ConfirmRevert window so the user can confirm.
    pub fn svn_revert_marked(&mut self) {
        let targets: Vec<String> = if let Some(i) = self.file_list_state.selected() {
            match self.visible_items.get(i) {
                Some(FileTreeNode::File { path, .. }) => vec![path.clone()],
                Some(FileTreeNode::Dir { path, .. }) => {
                    // `path` always ends with `/` so `starts_with` is an
                    // exact directory-boundary match.
                    self.file_list
                        .iter()
                        .filter(|f| f.path.starts_with(path.as_str()))
                        .map(|f| f.path.clone())
                        .collect()
                }
                None => vec![],
            }
        } else {
            vec![]
        };

        if targets.is_empty() {
            debug!("svn_revert_marked: nothing to revert");
            return;
        }

        self.revert_targets = targets;
        self.active_window = ActiveWindow::ConfirmRevert;
    }

    /// Called when the user confirms the revert prompt (presses 'y').
    /// Runs `svn revert --depth infinity` on the pending targets.
    pub fn confirm_revert(&mut self) {
        let targets: Vec<String> = std::mem::take(&mut self.revert_targets);
        if targets.is_empty() {
            self.active_window = ActiveWindow::ChangedFiles;
            return;
        }

        info!("Running svn revert for {} item(s)", targets.len());
        match svn::revert(&targets) {
            Ok(output) => {
                if !output.status.success() {
                    let stderr = svn::stderr(&output);
                    error!("svn revert failed for {:?}: {stderr}", targets);
                }
            }
            Err(e) => error!("Failed to run svn revert: {e}"),
        }

        self.selected_files.clear();
        self.save_selection();
        self.active_window = ActiveWindow::ChangedFiles;
        self.refresh_status();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::svn_file;

    #[test]
    fn test_build_tree_flat_files_no_dirs() {
        let files = vec![svn_file("A", "b.rs"), svn_file("M", "a.rs")];
        let collapsed = HashSet::new();
        let mut result = Vec::new();
        App::build_tree_for_prefix("", 0, &files, &collapsed, &mut result);
        // No subdirectories; both entries are files, sorted by path.
        assert_eq!(result.len(), 2);
        assert!(matches!(result[0], FileTreeNode::File { .. }));
        assert!(matches!(result[1], FileTreeNode::File { .. }));
        if let FileTreeNode::File { path, .. } = &result[0] {
            assert_eq!(path, "a.rs");
        }
        if let FileTreeNode::File { path, .. } = &result[1] {
            assert_eq!(path, "b.rs");
        }
    }

    #[test]
    fn test_build_tree_dirs_emitted_before_files_at_same_level() {
        let files = vec![svn_file("M", "src/main.rs"), svn_file("A", "root.rs")];
        let collapsed = HashSet::new();
        let mut result = Vec::new();
        App::build_tree_for_prefix("", 0, &files, &collapsed, &mut result);
        // src/ dir first, then src/main.rs (child), then root.rs at top level.
        assert_eq!(result.len(), 3);
        assert!(matches!(result[0], FileTreeNode::Dir { .. }));
        assert!(matches!(result[1], FileTreeNode::File { .. }));
        assert!(matches!(result[2], FileTreeNode::File { .. }));
        if let FileTreeNode::File { path, .. } = &result[2] {
            assert_eq!(path, "root.rs");
        }
    }

    #[test]
    fn test_build_tree_collapsed_dir_hides_children() {
        let files = vec![svn_file("M", "src/main.rs"), svn_file("A", "src/lib.rs")];
        let mut collapsed = HashSet::new();
        collapsed.insert("src/".to_string());
        let mut result = Vec::new();
        App::build_tree_for_prefix("", 0, &files, &collapsed, &mut result);
        // Only the dir row is visible; its children are suppressed.
        assert_eq!(result.len(), 1);
        if let FileTreeNode::Dir {
            collapsed, path, ..
        } = &result[0]
        {
            assert!(collapsed, "dir should be marked collapsed");
            assert_eq!(path, "src/");
        } else {
            panic!("expected Dir node");
        }
    }

    #[test]
    fn test_build_tree_nested_dirs_have_correct_depth() {
        let files = vec![svn_file("M", "a/b/c.rs")];
        let collapsed = HashSet::new();
        let mut result = Vec::new();
        App::build_tree_for_prefix("", 0, &files, &collapsed, &mut result);
        // a/ (depth 0) → a/b/ (depth 1) → a/b/c.rs (depth 2)
        assert_eq!(result.len(), 3);
        if let FileTreeNode::Dir { depth, path, .. } = &result[0] {
            assert_eq!(*depth, 0);
            assert_eq!(path, "a/");
        } else {
            panic!("expected Dir");
        }
        if let FileTreeNode::Dir { depth, path, .. } = &result[1] {
            assert_eq!(*depth, 1);
            assert_eq!(path, "a/b/");
        } else {
            panic!("expected Dir");
        }
        if let FileTreeNode::File { depth, path, .. } = &result[2] {
            assert_eq!(*depth, 2);
            assert_eq!(path, "a/b/c.rs");
        } else {
            panic!("expected File");
        }
    }

    #[test]
    fn test_toggle_folder_collapses_then_expands() {
        let mut app = App::test_new();
        app.file_list = vec![svn_file("M", "src/main.rs"), svn_file("A", "src/lib.rs")];
        app.rebuild_visible_items();
        // Initially expanded: dir row + 2 file rows.
        assert_eq!(app.visible_items.len(), 3);
        // Select the directory row (index 0).
        app.file_list_state.select(Some(0));

        app.toggle_folder();
        // After collapse only the directory row remains visible.
        assert_eq!(app.visible_items.len(), 1);

        app.toggle_folder();
        // After re-expand all three rows are visible again.
        assert_eq!(app.visible_items.len(), 3);
    }

    #[test]
    fn test_toggle_folder_on_file_row_does_nothing() {
        let mut app = App::test_new();
        app.file_list = vec![svn_file("M", "main.rs")];
        app.rebuild_visible_items();
        app.file_list_state.select(Some(0));
        // index 0 is a File, not a Dir.
        app.toggle_folder();
        assert_eq!(app.visible_items.len(), 1);
    }

    #[test]
    fn test_toggle_file_selection_single_file_toggles() {
        let mut app = App::test_new();
        app.file_list = vec![svn_file("M", "main.rs")];
        app.rebuild_visible_items();
        app.file_list_state.select(Some(0));

        app.toggle_file_selection();
        assert!(app.selected_files.contains("main.rs"));

        app.toggle_file_selection();
        assert!(!app.selected_files.contains("main.rs"));
    }

    #[test]
    fn test_toggle_file_selection_directory_selects_all_children() {
        let mut app = App::test_new();
        app.file_list = vec![svn_file("M", "src/a.rs"), svn_file("A", "src/b.rs")];
        app.rebuild_visible_items();
        // Index 0 is the `src/` directory row.
        app.file_list_state.select(Some(0));

        app.toggle_file_selection();
        assert!(app.selected_files.contains("src/a.rs"));
        assert!(app.selected_files.contains("src/b.rs"));

        // Second toggle deselects all children.
        app.toggle_file_selection();
        assert!(!app.selected_files.contains("src/a.rs"));
        assert!(!app.selected_files.contains("src/b.rs"));
    }

    #[test]
    fn test_svn_delete_marked_no_selection_uses_hovered_file() {
        let mut app = App::test_new();
        app.file_list = vec![svn_file("M", "foo.rs")];
        app.rebuild_visible_items();
        app.file_list_state.select(Some(0));

        app.svn_delete_marked();
        assert_eq!(app.active_window, ActiveWindow::ConfirmDelete);
        assert_eq!(app.delete_targets, vec!["foo.rs".to_string()]);
    }

    #[test]
    fn test_svn_delete_marked_with_selected_files() {
        let mut app = App::test_new();
        app.file_list = vec![svn_file("M", "a.rs"), svn_file("M", "b.rs")];
        app.rebuild_visible_items();
        app.selected_files.insert("a.rs".to_string());
        app.selected_files.insert("b.rs".to_string());

        app.svn_delete_marked();
        assert_eq!(app.active_window, ActiveWindow::ConfirmDelete);
        let mut targets = app.delete_targets.clone();
        targets.sort();
        assert_eq!(targets, vec!["a.rs".to_string(), "b.rs".to_string()]);
    }

    #[test]
    fn test_svn_delete_marked_no_items_does_nothing() {
        let mut app = App::test_new();
        // No file_list, no selected_files, no selection.
        app.svn_delete_marked();
        assert_eq!(app.active_window, ActiveWindow::ChangedFiles);
        assert!(app.delete_targets.is_empty());
    }

    #[test]
    fn test_svn_revert_marked_no_selection_uses_hovered_file() {
        let mut app = App::test_new();
        app.file_list = vec![svn_file("M", "foo.rs")];
        app.rebuild_visible_items();
        app.file_list_state.select(Some(0));

        app.svn_revert_marked();
        assert_eq!(app.active_window, ActiveWindow::ConfirmRevert);
        assert_eq!(app.revert_targets, vec!["foo.rs".to_string()]);
    }

    #[test]
    fn test_svn_revert_marked_no_items_does_nothing() {
        let mut app = App::test_new();
        app.svn_revert_marked();
        assert_eq!(app.active_window, ActiveWindow::ChangedFiles);
        assert!(app.revert_targets.is_empty());
    }

    #[test]
    fn test_next_file_advances_selection() {
        let mut app = App::test_new();
        app.file_list = vec![svn_file("M", "a.rs"), svn_file("A", "b.rs")];
        app.rebuild_visible_items();
        app.file_list_state.select(Some(0));

        app.next_file();
        assert_eq!(app.file_list_state.selected(), Some(1));
    }

    #[test]
    fn test_next_file_wraps_around() {
        let mut app = App::test_new();
        app.file_list = vec![svn_file("M", "a.rs"), svn_file("M", "b.rs")];
        app.rebuild_visible_items();
        app.file_list_state.select(Some(1));

        app.next_file();
        assert_eq!(app.file_list_state.selected(), Some(0));
    }

    #[test]
    fn test_previous_file_wraps_around() {
        let mut app = App::test_new();
        app.file_list = vec![svn_file("M", "a.rs"), svn_file("M", "b.rs")];
        app.rebuild_visible_items();
        app.file_list_state.select(Some(0));

        app.previous_file();
        assert_eq!(app.file_list_state.selected(), Some(1));
    }
}
