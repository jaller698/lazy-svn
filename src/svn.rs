//! Every `svn` command lazySVN runs, and the parsers for their output.
//!
//! Nothing here touches `App`. The command functions return the raw process
//! result so that each caller decides how to report a failure.

use crate::types::{SvnFile, SvnRevision, SvnRevisionFile};
use log::debug;
use std::ffi::OsStr;
use std::io;
use std::process::{Command, Output};

const LOG_SEPARATOR: &str =
    "------------------------------------------------------------------------";

fn run<I, S>(args: I) -> io::Result<Output>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    Command::new("svn").args(args).output()
}

/// Run a subcommand with fixed `args` on a list of paths.
fn run_on<S: AsRef<OsStr>>(args: &[&str], paths: &[S]) -> io::Result<Output> {
    Command::new("svn").args(args).args(paths).output()
}

pub fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

pub fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

// ── Commands ────────────────────────────────────────────────────────────────

pub fn status() -> io::Result<Output> {
    run(["status"])
}

pub fn info() -> io::Result<Output> {
    run(["info"])
}

/// The URL of the working copy, or `None` if `svn info` fails.
pub fn working_copy_url() -> Option<String> {
    run(["info", "--show-item", "url"])
        .ok()
        .filter(|o| o.status.success())
        .map(|o| stdout(&o).trim().to_string())
}

/// The newest `limit` revisions. Starts at HEAD so that revisions on the
/// server that are newer than the working copy are included.
pub fn log(limit: usize) -> io::Result<Output> {
    run(["log", "-r", "HEAD:1", "--limit", &limit.to_string()])
}

pub fn list(url: &str) -> io::Result<Output> {
    run(["list", url])
}

/// The working-copy changes in one file.
pub fn diff_file(path: &str) -> io::Result<Output> {
    run(["diff", path])
}

/// The changes made in `revision`, optionally limited to one path or URL.
pub fn diff_revision(revision: &str, target: Option<&str>) -> io::Result<Output> {
    run(["diff", "-c", revision].into_iter().chain(target))
}

/// The list of files changed in `revision`.
pub fn diff_summary(revision: &str, target: Option<&str>) -> io::Result<Output> {
    run(["diff", "--summarize", "-c", revision]
        .into_iter()
        .chain(target))
}

pub fn cat(target: &str, revision: &str) -> io::Result<Output> {
    run(["cat", "-r", revision, target])
}

pub fn update(revision: &str) -> io::Result<Output> {
    run(["update", "-r", revision])
}

pub fn add<S: AsRef<OsStr>>(paths: &[S]) -> io::Result<Output> {
    run_on(&["add"], paths)
}

pub fn delete<S: AsRef<OsStr>>(paths: &[S]) -> io::Result<Output> {
    run_on(&["delete"], paths)
}

/// Delete `paths` even if they are modified or unversioned.
pub fn delete_force<S: AsRef<OsStr>>(paths: &[S]) -> io::Result<Output> {
    run_on(&["delete", "--force"], paths)
}

pub fn revert<S: AsRef<OsStr>>(paths: &[S]) -> io::Result<Output> {
    run_on(&["revert", "--depth", "infinity"], paths)
}

/// Commit `paths`. An empty `username` or `password` is left out.
pub fn commit(
    message: &str,
    username: &str,
    password: &str,
    paths: &[String],
) -> io::Result<Output> {
    let mut cmd = Command::new("svn");
    cmd.arg("commit").arg("-m").arg(message);
    if !username.is_empty() {
        cmd.arg("--username").arg(username);
    }
    if !password.is_empty() {
        cmd.arg("--password").arg(password);
    }
    cmd.args(paths);

    // print the full command with arguments (except password) for debugging purposes
    let debug_cmd = cmd
        .get_args()
        .map(|arg| {
            if arg == "--password" {
                "--password <redacted>".into()
            } else {
                arg.to_owned()
            }
        })
        .collect::<Vec<_>>();
    debug!("svn commit command: {:?}", debug_cmd);

    cmd.output()
}

// ── Parsers ─────────────────────────────────────────────────────────────────

/// Parse `svn status`: a status character, then the path from column 9.
pub fn parse_status(output: &str) -> Vec<SvnFile> {
    output
        .lines()
        .filter(|line| line.len() > 8)
        .map(|line| SvnFile {
            status: line[..1].to_string(),
            path: line[8..].to_string(),
        })
        .collect()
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

/// Parse `svn list`, dropping the trailing slash of directory entries.
pub fn parse_list(output: &str) -> Vec<String> {
    output
        .lines()
        .map(|line| line.trim_end_matches('/').to_string())
        .filter(|line| !line.is_empty())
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
    fn test_parse_list() {
        assert_eq!(parse_list("feat/\n\nREADME\n"), ["feat", "README"]);
    }
}
