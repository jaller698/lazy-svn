//! Every `svn` command lazySVN runs, and the parsers for their output.
//!
//! Nothing here touches `App`.

use crate::export;
use crate::types::{SvnFile, SvnRevision, SvnRevisionFile};
use log::{debug, error};
use std::ffi::OsStr;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;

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
    cancel: Cancel,
    command_log: CommandLog,
}

/// The commands that changed something or failed, for the user to look back at.
#[derive(Clone, Default)]
pub struct CommandLog(Arc<Mutex<Vec<LoggedCommand>>>);

#[derive(Debug, Clone, PartialEq)]
pub struct LoggedCommand {
    pub text: String,
    /// The first line of the error, if it failed.
    pub error: Option<String>,
}

/// How many commands to remember.
const MAX_LOGGED_COMMANDS: usize = 100;

impl CommandLog {
    fn add(&self, text: String, error: Option<&String>) {
        let error = error.map(|e| e.lines().next().unwrap_or_default().to_string());
        let command = LoggedCommand { text, error };
        let mut log = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        // Without a connection, auto-refresh would repeat the same failure.
        if command.error.is_some() && log.last() == Some(&command) {
            return;
        }
        if log.len() == MAX_LOGGED_COMMANDS {
            log.remove(0);
        }
        log.push(command);
    }

    /// The latest `count` commands, oldest first.
    pub fn latest(&self, count: usize) -> Vec<LoggedCommand> {
        let log = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        log[log.len().saturating_sub(count)..].to_vec()
    }
}

/// The command as the user would type it, without the password.
fn command_text(args: &[String]) -> String {
    let mut text = "svn".to_string();
    let mut hide_next = false;
    for arg in args {
        let safe = |c: char| c.is_alphanumeric() || "-_./:=@^~%+,".contains(c);
        text.push(' ');
        if hide_next {
            text.push_str("***");
        } else if !arg.is_empty() && arg.chars().all(safe) {
            text.push_str(arg);
        } else {
            let one_line = arg.replace('\n', " ");
            text.push_str(&format!("'{}'", one_line.replace('\'', "'\\''")));
        }
        hide_next = arg == "--password" && !hide_next;
    }
    text
}

pub type SvnResult = Result<String, String>;

/// Stops the `svn` process of a background job from another thread.
#[derive(Clone, Default)]
pub struct Cancel(Arc<Mutex<CancelState>>);

#[derive(Default)]
struct CancelState {
    cancelled: bool,
    child: Option<Child>,
}

impl Cancel {
    pub fn cancel(&self) {
        let mut state = self.lock();
        state.cancelled = true;
        if let Some(child) = &mut state.child {
            // An error here means that the process has already ended.
            let _ = child.kill();
        }
    }

    fn lock(&self) -> MutexGuard<'_, CancelState> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Run `command` to its end, or until it is cancelled.
    /// Returns `None` if it was cancelled.
    fn run(&self, command: &mut Command) -> io::Result<Option<Output>> {
        let (mut out_pipe, mut err_pipe) = {
            let mut state = self.lock();
            if state.cancelled {
                return Ok(None);
            }
            let mut child = command
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?;
            let pipes = (child.stdout.take(), child.stderr.take());
            state.child = Some(child);
            pipes
        };

        // Read both pipes at once. Otherwise svn blocks when one is full.
        let (stdout, stderr) = thread::scope(|scope| {
            let errors = scope.spawn(|| read_all(&mut err_pipe));
            let stdout = read_all(&mut out_pipe);
            (stdout, errors.join().unwrap_or_else(|_| Ok(Vec::new())))
        });

        let mut state = self.lock();
        let Some(mut child) = state.child.take() else {
            return Ok(None);
        };
        let status = child.wait()?;
        if state.cancelled {
            return Ok(None);
        }
        Ok(Some(Output {
            status,
            stdout: stdout?,
            stderr: stderr?,
        }))
    }
}

fn read_all(pipe: &mut Option<impl Read>) -> io::Result<Vec<u8>> {
    let mut content = Vec::new();
    if let Some(pipe) = pipe {
        pipe.read_to_end(&mut content)?;
    }
    Ok(content)
}

impl Svn {
    pub fn new(dir: PathBuf) -> Svn {
        Svn {
            dir,
            cancel: Cancel::default(),
            command_log: CommandLog::default(),
        }
    }

    /// The same working copy, with commands that `cancel` can stop.
    pub fn with_cancel(&self, cancel: Cancel) -> Svn {
        Svn {
            cancel,
            ..self.clone()
        }
    }

    pub fn command_log(&self) -> &CommandLog {
        &self.command_log
    }

    fn run<S: AsRef<OsStr>>(&self, args: &[S]) -> Result<Vec<u8>, String> {
        self.run_with_env(args, &[])
    }

    fn run_with_env<S: AsRef<OsStr>>(
        &self,
        args: &[S],
        env: &[(&str, &OsStr)],
    ) -> Result<Vec<u8>, String> {
        let name = args
            .first()
            .map(|a| a.as_ref().to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut command = Command::new("svn");
        command.args(args).current_dir(&self.dir);
        command.envs(env.iter().copied());
        let result = match self.cancel.run(&mut command) {
            Ok(None) => return Err("Cancelled".to_string()),
            Ok(Some(output)) if output.status.success() => Ok(output.stdout),
            Ok(Some(output)) => {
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
        };

        const CHANGES: [&str; 6] = ["add", "commit", "delete", "revert", "switch", "update"];
        if result.is_err() || CHANGES.contains(&name.as_str()) {
            let args: Vec<String> = args
                .iter()
                .map(|a| a.as_ref().to_string_lossy().into_owned())
                .collect();
            self.command_log
                .add(command_text(&args), result.as_ref().err());
        }
        result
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

    /// At most `limit` revisions of the current folder, newest first, starting
    /// at `from`. That can be `HEAD`, which includes revisions on the server
    /// that are newer than the working copy.
    pub fn log(&self, from: &str, limit: usize) -> SvnResult {
        let range = format!("{from}:1");
        self.text(&["log", "-r", &range, "--limit", &limit.to_string()])
    }

    /// One revision, wherever in the repository it was made.
    pub fn log_anywhere(&self, revision: &str, root_url: &str) -> SvnResult {
        self.on_paths(&["log", "-r", revision], &[root_url])
    }

    pub fn root_url(&self) -> SvnResult {
        self.text(&["info", "--show-item", "repos-root-url"])
            .map(|url| url.trim().to_string())
    }

    /// Write both versions of every file that `revision` changed below `target`
    /// into `dir`. SVN hands them over by running this program once per file;
    /// see the `export` module for that side and for the layout of `dir`.
    pub fn export_revision(&self, revision: &str, target: &str, dir: &Path) -> Result<(), String> {
        let program = std::env::current_exe()
            .map_err(|e| format!("Could not find the lazySVN program: {e}"))?;
        let program = program.to_string_lossy();
        let args = ["diff", "-c", revision, "--diff-cmd", &program, &peg(target)];
        self.run_with_env(&args, &[(export::DIR_VARIABLE, dir.as_os_str())])
            .map(|_| ())
    }

    pub fn list(&self, url: &str) -> SvnResult {
        self.on_paths(&["list"], &[url])
    }

    /// The working-copy changes in one file, always as a unified diff.
    /// Diffs are bytes, because files may not be UTF-8.
    pub fn diff_file(&self, path: &str) -> Result<Vec<u8>, String> {
        self.run(&["diff", "--internal-diff", &peg(path)])
    }

    /// The changes made in `revision`, optionally limited to one path or URL.
    pub fn diff_revision(&self, revision: &str, target: Option<&str>) -> Result<Vec<u8>, String> {
        let mut args = vec!["diff".to_string(), "-c".into(), revision.into()];
        args.extend(target.map(peg));
        self.run(&args)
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
        paths: &[&str],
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
                outside: None,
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
    fn test_command_text_hides_the_password() {
        let args = [
            "commit",
            "-m",
            "it's\ndone",
            "--password",
            "secret",
            "a.txt",
        ];
        let text = command_text(&args.map(str::to_string));
        assert_eq!(text, r"svn commit -m 'it'\''s done' --password *** a.txt");
    }

    #[test]
    fn test_command_log_does_not_repeat_a_failure() {
        let log = CommandLog::default();
        let error = "E170013: no connection\nmore".to_string();
        log.add("svn log".into(), Some(&error));
        log.add("svn log".into(), Some(&error));
        log.add("svn add a".into(), None);
        log.add("svn add a".into(), None);
        let commands = log.latest(10);
        assert_eq!(commands.len(), 3);
        assert_eq!(commands[0].error.as_deref(), Some("E170013: no connection"));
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
