//! Opening the current diff in the Neovim instance that hosts lazySVN.

use super::{App, DiffSource};
use crate::jobs::Slot;
use crate::svn::Svn;
use log::{error, info};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

/// Returns the connected Neovim server address from the environment.
fn nvim_server_address() -> Option<String> {
    std::env::var("NVIM").ok().filter(|value| !value.is_empty())
}

/// Escape a string for single-quoted Vimscript string literal usage.
fn vim_single_quote(value: &str) -> String {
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

/// Both versions of the file, and a title for the diff.
fn diff_sides(svn: &Svn, source: &DiffSource, status: &str) -> Option<(String, String, String)> {
    let cat = |path: &str, revision: &str| svn.cat(path, revision).unwrap_or_default();
    match source {
        DiffSource::File(path) => {
            let old = match status {
                "A" | "?" => String::new(),
                _ => cat(path, "BASE"),
            };
            let new = match status {
                "D" => String::new(),
                _ => fs::read(svn.dir.join(path))
                    .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
                    .unwrap_or_default(),
            };
            Some((old, new, format!("{path} (working copy)")))
        }
        DiffSource::RevisionFile {
            revision,
            path,
            status,
        } => {
            let before = revision.parse::<u64>().ok()?.saturating_sub(1).to_string();
            let old = if status.starts_with('A') {
                String::new()
            } else {
                cat(path, &before)
            };
            let new = if status.starts_with('D') {
                String::new()
            } else {
                cat(path, revision)
            };
            Some((old, new, format!("{path} (r{before} ↔ r{revision})")))
        }
        DiffSource::Nothing | DiffSource::Revision(_) => None,
    }
}

/// Show the diff in the Neovim instance at `server`.
fn open_in_nvim(
    svn: &Svn,
    server: &str,
    path: &str,
    source: &DiffSource,
    status: &str,
) -> Result<(), String> {
    let (old, new, title) = diff_sides(svn, source, status).ok_or("There is no diff to open")?;
    let left = write_temp_diff_file(path, "left", &old)?;
    let right = write_temp_diff_file(path, "right", &new)?;
    let output = Command::new("nvim")
        .arg("--server")
        .arg(server)
        .arg("--remote-expr")
        .arg(build_nvim_open_diff_expr(&left, &right, &title))
        .output()
        .map_err(|e| format!("Could not run nvim: {e}"))?;
    if output.status.success() {
        info!("Opened diff in Neovim for '{title}'");
        Ok(())
    } else {
        let message = String::from_utf8_lossy(&output.stderr).trim().to_string();
        error!("Neovim could not open '{title}': {message}");
        Err(format!("Neovim could not open the diff: {message}"))
    }
}

impl App {
    pub fn open_current_diff_in_nvim(&mut self) {
        let Some(server) = nvim_server_address() else {
            self.show_error(
                "Not running inside Neovim. Open lazySVN with :LazySVN to use this key",
            );
            return;
        };
        let source = self.diff_source.clone();
        let (DiffSource::File(path) | DiffSource::RevisionFile { path, .. }) = &source else {
            self.show_error("Select a single file first");
            return;
        };
        let path = path.clone();
        let status = self
            .file_list
            .iter()
            .find(|entry| entry.path == path)
            .map(|entry| entry.status.clone())
            .unwrap_or_default();
        let label = "Opening in Neovim";
        self.jobs.start(Slot::Neovim, label, &self.svn, move |svn| {
            let result = open_in_nvim(svn, &server, &path, &source, &status);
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
