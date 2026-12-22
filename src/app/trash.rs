//! Deleting files with a backup, and undoing the last delete.

use super::App;
use crate::types::ActiveWindow;
use log::{debug, error, info};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// The files removed by one delete, and what is needed to bring them back.
pub struct Trash {
    /// Holds a copy of each target at its relative path.
    dir: PathBuf,
    targets: Vec<String>,
    /// Targets that SVN knew about, to be restored with `svn revert`.
    versioned: Vec<String>,
    /// Newly added files, and those inside deleted folders. SVN forgets them
    /// on delete, so they have to be added again.
    added: Vec<String>,
}

impl App {
    /// Called when the user confirms the delete prompt (presses 'y').
    /// Backs up the targets, then runs `svn delete --force`.
    /// Nothing is deleted if the backup fails.
    pub fn confirm_delete(&mut self) {
        let targets: Vec<String> = std::mem::take(&mut self.delete_targets);
        self.active_window = ActiveWindow::ChangedFiles;
        if targets.is_empty() {
            return;
        }

        let dir = match back_up(&self.svn.dir, &targets) {
            Ok(dir) => dir,
            Err(e) => {
                error!("Backup before delete failed: {e}");
                self.show_error(format!(
                    "Nothing was deleted, because the backup failed: {e}"
                ));
                return;
            }
        };

        let status_of = |path: &str| {
            self.file_list
                .iter()
                .find(|f| f.path == path)
                .map(|f| f.status.as_str())
        };
        let versioned = targets
            .iter()
            .filter(|t| !matches!(status_of(t), Some("?" | "A" | "D")))
            .cloned()
            .collect();
        let mut added: Vec<String> = self
            .file_list
            .iter()
            .filter(|f| f.status == "A" && targets.iter().any(|t| is_inside(&f.path, t)))
            .map(|f| f.path.clone())
            .collect();
        // Folders have to be added before what is inside them.
        added.sort();

        info!("Running svn delete for {} item(s)", targets.len());
        debug!("svn delete targets: {targets:?}, backup in {dir:?}");
        match self.svn.delete_force(&targets) {
            Ok(_) => self.show_info(format!(
                "Deleted {} item(s). Press u to undo",
                targets.len()
            )),
            Err(e) => self.show_error(e),
        }

        // Keep the backup after a failure too: some targets may be gone.
        self.last_backup = Some(Trash {
            dir,
            targets,
            versioned,
            added,
        });
        self.selected_files.clear();
        self.save_selection();
        self.refresh_status();
    }

    /// Undo the last delete, bringing back uncommitted changes too.
    /// Only one level of undo is supported. If it fails, the backup is kept
    /// so that the user can try again.
    pub fn undo_last_delete(&mut self) {
        let Some(trash) = self.last_backup.take() else {
            self.show_info("There is no delete to undo");
            return;
        };

        info!("Undoing last delete ({} item(s))", trash.targets.len());
        match self.restore(&trash) {
            Ok(()) => {
                self.show_info(format!("Restored {} item(s)", trash.targets.len()));
                if let Err(e) = fs::remove_dir_all(&trash.dir) {
                    debug!("Could not remove backup {:?}: {e}", trash.dir);
                }
            }
            Err(e) => {
                error!("Undo failed: {e}");
                self.show_error(format!(
                    "Undo failed: {e}\nThe backup is in {}",
                    trash.dir.display()
                ));
                self.last_backup = Some(trash);
            }
        }
        self.refresh_status();
    }

    fn restore(&self, trash: &Trash) -> Result<(), String> {
        // Never overwrite something that was created after the delete.
        for target in &trash.targets {
            let backed_up = exists(&trash.dir.join(target));
            if backed_up && exists(&self.svn.dir.join(target)) {
                return Err(format!("{target} exists again"));
            }
        }

        // Revert first: it brings back the committed version, and the copy
        // then puts the uncommitted changes on top.
        if !trash.versioned.is_empty() {
            self.svn.revert(&trash.versioned)?;
        }
        for target in &trash.targets {
            let from = trash.dir.join(target);
            if exists(&from) {
                copy_tree(&from, &self.svn.dir.join(target))
                    .map_err(|e| format!("could not restore {target}: {e}"))?;
            }
        }
        if !trash.added.is_empty() {
            self.svn.add_shallow(&trash.added)?;
        }
        Ok(())
    }
}

/// Whether `path` is `folder` itself or something below it.
fn is_inside(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// Like `Path::exists`, but also true for a symlink that points nowhere.
fn exists(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

/// Copy `targets` to a new private directory and return it.
fn back_up(root: &Path, targets: &[String]) -> io::Result<PathBuf> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("lazy-svn-{}-{nanos}", std::process::id()));
    create_private_dir(&dir)?;
    for target in targets {
        let from = root.join(target);
        // Files that are already missing have nothing to back up.
        if exists(&from) {
            copy_tree(&from, &dir.join(target))?;
        }
    }
    Ok(dir)
}

fn create_private_dir(dir: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir)
}

/// Copy a file, symlink or folder, creating parent folders as needed.
fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    let file_type = from.symlink_metadata()?.file_type();
    if file_type.is_dir() {
        fs::create_dir_all(to)?;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            copy_tree(&entry.path(), &to.join(entry.file_name()))?;
        }
        return Ok(());
    }
    #[cfg(unix)]
    if file_type.is_symlink() {
        if exists(to) {
            fs::remove_file(to)?;
        }
        return std::os::unix::fs::symlink(fs::read_link(from)?, to);
    }
    fs::copy(from, to).map(|_| ())
}
