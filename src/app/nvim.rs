//! Opening the current diff in the Neovim instance that hosts lazySVN.

use super::{App, DiffSource};
use crate::export::exported_files;
use crate::jobs::Slot;
use crate::svn::Svn;
use crate::types::{ActiveWindow, Target};
use log::{error, info, warn};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

/// Returns the connected Neovim server address from the environment.
pub(super) fn nvim_server_address() -> Option<String> {
    std::env::var("NVIM").ok().filter(|value| !value.is_empty())
}

/// Escape a string for single-quoted Vimscript string literal usage.
pub(super) fn vim_single_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

fn build_nvim_open_diff_expr(left: &Path, right: &Path, title: &str) -> String {
    format!(
        "v:lua.require'lazy-svn'.open_diff({},{},{})",
        vim_single_quote(left.to_string_lossy().as_ref()),
        vim_single_quote(right.to_string_lossy().as_ref()),
        vim_single_quote(title),
    )
}

fn temp_diff_file_path(hint: &str, side: &str) -> PathBuf {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let sanitized: String = hint
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    std::env::temp_dir().join(format!("lazysvn-{}-{}-{}.tmp", sanitized, side, millis))
}

fn write_temp_diff_file(hint: &str, side: &str, content: &str) -> Result<PathBuf, String> {
    let path = temp_diff_file_path(hint, side);
    fs::write(&path, content).map_err(|e| format!("Could not write {}: {e}", path.display()))?;
    Ok(path)
}

/// Both versions of a file in the working copy.
fn working_copy_sides(svn: &Svn, path: &str, status: &str) -> (String, String) {
    let old = match status {
        "A" | "?" => String::new(),
        _ => svn.cat(path, "BASE").unwrap_or_default(),
    };
    let new = match status {
        "D" => String::new(),
        _ => fs::read(svn.dir.join(path))
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .unwrap_or_default(),
    };
    (old, new)
}

/// Run a Vimscript expression in the Neovim instance at `server`.
pub(super) fn run_in_nvim(server: &str, expression: &str) -> Result<(), String> {
    let output = Command::new("nvim")
        .args(["--server", server, "--remote-expr", expression])
        .output()
        .map_err(|e| format!("Could not run nvim: {e}"))?;
    if output.status.success() {
        info!("Opened a file in Neovim");
        Ok(())
    } else {
        let message = String::from_utf8_lossy(&output.stderr).trim().to_string();
        error!("Neovim failed on {expression}: {message}");
        Err(format!("Neovim could not open the file: {message}"))
    }
}

/// Show the uncommitted changes in one file.
fn open_file(svn: &Svn, server: &str, path: &str, status: &str) -> Result<(), String> {
    let (old, new) = working_copy_sides(svn, path, status);
    let left = write_temp_diff_file(path, "left", &old)?;
    let right = write_temp_diff_file(path, "right", &new)?;
    let title = format!("{path} (working copy)");
    run_in_nvim(server, &build_nvim_open_diff_expr(&left, &right, &title))
}

/// Show every file that `revision` changed below `target`.
fn open_revision(svn: &Svn, server: &str, revision: &str, target: &Target) -> Result<(), String> {
    let dir = export_revision(svn, revision, target)?;
    let expression = format!(
        "v:lua.require'lazy-svn'.open_revision({},{})",
        vim_single_quote(&dir.to_string_lossy()),
        vim_single_quote(revision),
    );
    let result = run_in_nvim(server, &expression);
    if result.is_err() {
        // Otherwise Neovim removes it when the user is done.
        remove_export(&dir);
    }
    result
}

/// Fetch both versions of the changed files into a new temporary folder.
fn export_revision(svn: &Svn, revision: &str, target: &Target) -> Result<PathBuf, String> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_nanos());
    let dir = std::env::temp_dir().join(format!("lazysvn-r{revision}-{nanos}"));
    fs::create_dir(&dir).map_err(|e| format!("Could not create {}: {e}", dir.display()))?;

    let result = svn.export_revision(revision, target, &dir).and_then(|()| {
        if exported_files(&dir).is_empty() {
            Err(format!("r{revision} has no text changes to show"))
        } else {
            Ok(())
        }
    });
    if let Err(e) = result {
        remove_export(&dir);
        return Err(e);
    }
    Ok(dir)
}

fn remove_export(dir: &Path) {
    if let Err(e) = fs::remove_dir_all(dir) {
        warn!("Could not remove {}: {e}", dir.display());
    }
}

impl App {
    /// Open what is selected in Neovim's diff mode: a file, or a whole revision.
    pub fn open_in_nvim(&mut self) {
        let Some(server) = nvim_server_address() else {
            self.show_error(
                "Not running inside Neovim. Open lazySVN with :LazySVN to use this key",
            );
            return;
        };
        // In the log, go by the cursor: the diff may still be loading.
        let source = match self.active_window {
            ActiveWindow::Revisions => self
                .selected_revision_source()
                .unwrap_or(DiffSource::Nothing),
            _ => self.diff_source.clone(),
        };
        let (revision, target) = match source {
            DiffSource::Nothing => {
                self.show_error("Select a file or a revision first");
                return;
            }
            DiffSource::File(path) => {
                let file = self.file_list.iter().find(|entry| entry.path == path);
                let status = file.map(|f| f.status.clone()).unwrap_or_default();
                self.start_nvim_job(move |svn| open_file(svn, &server, &path, &status));
                return;
            }
            DiffSource::Revision(revision) => {
                let Some(url) = self.revision_url(&revision) else {
                    self.show_error("Wait until the files have been loaded");
                    return;
                };
                (revision, Target::new(url))
            }
            DiffSource::RevisionFile { revision, target } => (revision, target),
            DiffSource::Blame { .. } => {
                self.show_error("Go back to the diff with Esc to open it in Neovim");
                return;
            }
        };
        self.start_nvim_job(move |svn| open_revision(svn, &server, &revision, &target));
    }

    pub(super) fn start_nvim_job(
        &mut self,
        work: impl FnOnce(&Svn) -> Result<(), String> + Send + 'static,
    ) {
        let label = "Opening in Neovim";
        self.jobs.start(Slot::Neovim, label, &self.svn, move |svn| {
            let result = work(svn);
            Box::new(move |app| {
                if let Err(e) = result {
                    app.show_error(e);
                }
            })
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_nvim_open_diff_expr_quotes_arguments() {
        let left = Path::new("/tmp/left'file.rs");
        let right = Path::new("/tmp/right file.rs");
        let expr = build_nvim_open_diff_expr(left, right, "title's test");

        assert_eq!(
            expr,
            "v:lua.require'lazy-svn'.open_diff('/tmp/left''file.rs','/tmp/right file.rs','title''s test')"
        );
    }

    #[test]
    fn test_temp_diff_file_path_sanitizes_hint() {
        let path = temp_diff_file_path("src/main.rs", "left");
        let filename = path.file_name().unwrap_or_default().to_string_lossy();

        assert!(filename.starts_with("lazysvn-src_main.rs-left-"));
        assert!(filename.ends_with(".tmp"));
    }
}
