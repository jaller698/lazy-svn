//! Every `svn` command lazySVN runs, and the parsers for their output.
//!
//! Nothing here touches `App`.

use crate::types::{SvnFile, SvnRevision, SvnRevisionFile};
use log::{debug, error};
use std::ffi::OsStr;
use std::path::PathBuf;
use std::process::{Command, Stdio};

const LOG_SEPARATOR: &str =
    "------------------------------------------------------------------------";

/// Runs `svn` in one working copy.
///
/// Every command returns its standard output, or on failure a message to show
/// the user. Failures are logged here, so callers don't have to.
#[derive(Clone)]
pub struct Svn {
    /// The directory that `svn status` paths are relative to.
    pub dir: PathBuf,
}

pub type SvnResult = Result<String, String>;

impl Svn {
    fn run<S: AsRef<OsStr>>(&self, args: &[S]) -> Result<Vec<u8>, String> {
        let name = args
            .first()
            .map(|a| a.as_ref().to_string_lossy().into_owned())
            .unwrap_or_default();
        let result = Command::new("svn")
            .args(args)
            .current_dir(&self.dir)
            .stdin(Stdio::null())
            .output();
        match result {
            Ok(output) if output.status.success() => Ok(output.stdout),
            Ok(output) => {
                let message = String::from_utf8_lossy(&output.stderr).trim().to_string();
                error!("svn {name} failed: {message}");
                if message.is_empty() {
                    Err(format!("svn {name} failed ({})", output.status))
                } else {
                    Err(message)
                }
            }
            Err(e) => {
                error!("Failed to run svn {name}: {e}");
                Err(format!("Could not run svn: {e}"))
            }
        }
    }

    fn text<S: AsRef<OsStr>>(&self, args: &[S]) -> SvnResult {
        self.run(args)
            .map(|out| String::from_utf8_lossy(&out).into_owned())
    }

    /// Run a subcommand with fixed `args` on a list of paths.
    fn on_paths<S: AsRef<str>>(&self, args: &[&str], paths: &[S]) -> SvnResult {
        let mut all: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        all.extend(paths.iter().map(|p| peg(p.as_ref())));
        self.text(&all)
    }

    pub fn status(&self) -> SvnResult {
        self.text(&["status"])
    }

    pub fn info(&self) -> SvnResult {
        self.text(&["info"])
    }

    /// `svn info` for the top folder of the working copy.
    pub fn root_info(&self) -> SvnResult {
        let root = self.text(&["info", "--show-item", "wc-root"])?;
        self.on_paths(&["info"], &[root.trim()])
    }

    /// The newest `limit` revisions. Starts at HEAD so that revisions on the
    /// server that are newer than the working copy are included.
    pub fn log(&self, limit: usize) -> SvnResult {
        self.text(&["log", "-r", "HEAD:1", "--limit", &limit.to_string()])
    }

    pub fn list(&self, url: &str) -> SvnResult {
        self.on_paths(&["list"], &[url])
    }

    /// The working-copy changes in one file, always as a unified diff.
    pub fn diff_file(&self, path: &str) -> SvnResult {
        self.diff_file_bytes(path)
            .map(|out| String::from_utf8_lossy(&out).into_owned())
    }

    /// Like `diff_file`, without assuming that the file is UTF-8.
    pub fn diff_file_bytes(&self, path: &str) -> Result<Vec<u8>, String> {
        self.run(&["diff", "--internal-diff", &peg(path)])
    }

    /// The changes made in `revision`, optionally limited to one path or URL.
    pub fn diff_revision(&self, revision: &str, target: Option<&str>) -> SvnResult {
        self.on_paths(&["diff", "-c", revision], target.as_slice())
    }

    /// The list of files changed in `revision`.
    pub fn diff_summary(&self, revision: &str, target: Option<&str>) -> SvnResult {
        self.on_paths(&["diff", "--summarize", "-c", revision], target.as_slice())
    }

    pub fn cat(&self, target: &str, revision: &str) -> SvnResult {
        self.on_paths(&["cat", "-r", revision], &[target])
    }

    /// Update to `revision`, leaving any conflicts for the user to resolve.
    pub fn update(&self, revision: &str) -> SvnResult {
        self.text(&["update", "--accept", "postpone", "-r", revision])
    }

    /// Point the working copy at `root` to another URL in the repository,
    /// keeping local changes and leaving any conflicts for the user to resolve.
    pub fn switch(&self, url: &str, root: &str) -> SvnResult {
        self.on_paths(&["switch", "--accept", "postpone"], &[url, root])
    }

    pub fn add<S: AsRef<str>>(&self, paths: &[S]) -> SvnResult {
        self.on_paths(&["add"], paths)
    }

    /// Add exactly `paths`, without the contents of any folders among them.
    pub fn add_shallow<S: AsRef<str>>(&self, paths: &[S]) -> SvnResult {
        self.on_paths(&["add", "--depth", "empty"], paths)
    }

    pub fn delete<S: AsRef<str>>(&self, paths: &[S]) -> SvnResult {
        self.on_paths(&["delete"], paths)
    }

    /// Delete `paths` even if they are modified or unversioned.
    pub fn delete_force<S: AsRef<str>>(&self, paths: &[S]) -> SvnResult {
        self.on_paths(&["delete", "--force"], paths)
    }

    pub fn revert<S: AsRef<str>>(&self, paths: &[S]) -> SvnResult {
        self.on_paths(&["revert", "--depth", "infinity"], paths)
    }

    /// Commit `paths`. An empty `username` or `password` is left out.
    pub fn commit(
        &self,
        message: &str,
        username: &str,
        password: &str,
        paths: &[String],
    ) -> SvnResult {
        debug!("Committing {paths:?} as '{username}'");
        let mut args = vec!["commit", "-m", message];
        if !username.is_empty() {
            args.extend(["--username", username]);
        }
        if !password.is_empty() {
            args.extend(["--password", password]);
        }
        self.on_paths(&args, paths)
    }
}

/// Protect a path or URL that contains `@`. SVN reads what follows the last
/// `@` as a revision, so `icon@2x.png` has to be passed as `icon@2x.png@`.
fn peg(target: &str) -> String {
    if target.contains('@') {
        format!("{target}@")
    } else {
        target.to_string()
    }
}

/// Whether the output of `svn update` or `svn switch` reports conflicts.
pub fn has_conflicts(output: &str) -> bool {
    output.contains("Summary of conflicts:")
}

// ── Parsers ─────────────────────────────────────────────────────────────────

/// Parse `svn status`: a status character, then the path from column 9.
///
/// Changelist headers, conflict details and the closing summary are skipped.
pub fn parse_status(output: &str) -> Vec<SvnFile> {
    output
        .lines()
        .filter(|line| is_status_line(line))
        .map(|line| SvnFile {
            status: line[..1].to_string(),
            path: line[8..].to_string(),
        })
        .collect()
}

/// Whether the first eight columns hold what `svn help status` allows there.
fn is_status_line(line: &str) -> bool {
    const COLUMNS: [&str; 8] = [" ACDIMRX?!~", " MC", " L", " +", " SX", " KOTB", " C", " "];
    line.len() > 8
        && !line.starts_with("        ")
        && COLUMNS
            .iter()
            .zip(line.bytes())
            .all(|(allowed, b)| allowed.as_bytes().contains(&b))
}

/// Find the value of a `Key: value` line in `svn info` output.
pub fn parse_info_field(output: &str, key: &str) -> Option<String> {
    output.lines().find_map(|line| {
        line.strip_prefix(key)?
            .strip_prefix(": ")
            .map(|value| value.trim().to_string())
    })
}

/// Parse `svn log`. Multi-line messages are joined with spaces.
pub fn parse_log(output: &str) -> Vec<SvnRevision> {
    output
        .split(LOG_SEPARATOR)
        .filter_map(|block| {
            let block = block.trim();
            if block.is_empty() {
                return None;
            }
            let mut lines = block.lines();
            let header = lines.next()?;
            let parts: Vec<&str> = header.splitn(4, " | ").collect();
            if parts.len() < 3 {
                return None;
            }
            // Skip the blank line between header and message
            lines.next();
            Some(SvnRevision {
                revision: parts[0].to_string(),
                author: parts[1].to_string(),
                date: parts[2].to_string(),
                message: lines.collect::<Vec<_>>().join(" ").trim().to_string(),
            })
        })
        .collect()
}

/// Parse `svn diff --summarize`.
pub fn parse_diff_summary(output: &str) -> Vec<SvnRevisionFile> {
    output
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let status = parts.next()?.to_string();
            let path = parts.collect::<Vec<_>>().join(" ");
            (!path.is_empty()).then_some(SvnRevisionFile { status, path })
        })
        .collect()
}

/// The folders in the output of `svn list`, without their trailing slash.
pub fn parse_folders(output: &str) -> Vec<String> {
    output
        .lines()
        .filter_map(|line| line.strip_suffix('/'))
        .map(str::to_string)
        .collect()
}

/// Escape a file name for use in a URL, the way SVN itself does.
pub fn url_encode(name: &str) -> String {
    name.bytes()
        .map(|b| match b {
            b'0'..=b'9' | b'A'..=b'Z' | b'a'..=b'z' => char::from(b).to_string(),
            _ if b"!$&'()*+,-./:=@_~".contains(&b) => char::from(b).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_status() {
        let files = parse_status("M       src/a b.rs\n?       new.txt\n\nshort\n");
        let got: Vec<_> = files.iter().map(|f| (&*f.status, &*f.path)).collect();
        assert_eq!(got, [("M", "src/a b.rs"), ("?", "new.txt")]);
    }

    #[test]
    fn test_parse_status_skips_lines_that_are_not_files() {
        let files = parse_status(concat!(
            " M      props.txt\n",
            "!     C moved.txt\n",
            "      >   local file delete, incoming file edit upon update\n",
            "D       old.txt\n",
            "        > moved to new.txt\n",
            "A  +    new.txt\n",
            "\n--- Changelist 'mine':\n",
            "M       a.txt\n",
            "Summary of conflicts:\n",
            "  Tree conflicts: 1\n",
        ));
        let paths: Vec<_> = files.iter().map(|f| &*f.path).collect();
        assert_eq!(
            paths,
            ["props.txt", "moved.txt", "old.txt", "new.txt", "a.txt"]
        );
    }

    #[test]
    fn test_peg_protects_paths_with_at_sign() {
        assert_eq!(peg("a.txt"), "a.txt");
        assert_eq!(peg("icon@2x.png"), "icon@2x.png@");
    }

    #[test]
    fn test_parse_info_field() {
        let info = "Path: .\nURL: file:///repo/trunk\nRelative URL: ^/trunk\nRevision: 7\n";
        assert_eq!(
            parse_info_field(info, "URL").as_deref(),
            Some("file:///repo/trunk")
        );
        assert_eq!(parse_info_field(info, "Revision").as_deref(), Some("7"));
        assert_eq!(parse_info_field(info, "Missing"), None);
    }

    #[test]
    fn test_parse_log() {
        let sep = LOG_SEPARATOR;
        let revs = parse_log(&format!(
            "{sep}\nr2 | ann | 2026-01-02 10:00:00 +0000 (Fri, 02 Jan 2026) | 2 lines\n\nfirst\nsecond\n{sep}\nr1 | bob | 2026-01-01 | 1 line\n\n\n{sep}\n"
        ));
        assert_eq!(revs.len(), 2);
        assert_eq!(revs[0].revision, "r2");
        assert_eq!(revs[0].author, "ann");
        assert_eq!(revs[0].date, "2026-01-02 10:00:00 +0000 (Fri, 02 Jan 2026)");
        assert_eq!(revs[0].message, "first second");
        assert_eq!(revs[1].message, "");
    }

    #[test]
    fn test_parse_diff_summary() {
        let files = parse_diff_summary("M       file:///r/a.txt\nA       b.txt\n\n");
        let got: Vec<_> = files.iter().map(|f| (&*f.status, &*f.path)).collect();
        assert_eq!(got, [("M", "file:///r/a.txt"), ("A", "b.txt")]);
    }

    #[test]
    fn test_parse_folders() {
        assert_eq!(parse_folders("feat/\nREADME\nold/\n"), ["feat", "old"]);
    }

    #[test]
    fn test_url_encode() {
        assert_eq!(url_encode("a-b_1.0@x"), "a-b_1.0@x");
        assert_eq!(url_encode("50% på vej"), "50%25%20p%C3%A5%20vej");
    }
}
