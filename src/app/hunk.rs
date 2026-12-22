//! Reverting one hunk of the working-copy diff.

use super::App;
use crate::types::ActiveWindow;
use log::info;
use ratatui::text::Line;
use std::fs;

/// The hunk waiting for the user to confirm its revert.
pub struct HunkTarget {
    pub path: String,
    /// The hunk as shown in the diff, for the confirmation popup.
    pub lines: Vec<Line<'static>>,
    /// Which hunk in `diff`, counting from 0.
    index: usize,
    /// The diff the user was looking at.
    diff: Vec<u8>,
}

impl App {
    /// The hunk at the top of the Diff panel, as its number and the line where
    /// it starts. Above the first hunk, this is the first one.
    pub fn current_hunk(&self) -> Option<(usize, usize)> {
        let top = self.diff_scroll;
        self.hunk_starts()
            .enumerate()
            .take_while(|&(n, start)| n == 0 || start <= top)
            .last()
    }

    /// The line in the file where the first change of the current hunk is.
    pub(super) fn current_change_line(&self) -> Option<usize> {
        let (_, start) = self.current_hunk()?;
        let header = self.current_diff[start].to_string();
        // Such as `@@ -10,7 +12,9 @@`.
        let new_side = header
            .split_whitespace()
            .find_map(|s| s.strip_prefix('+'))?;
        let first: usize = new_side.split(',').next()?.parse().ok()?;
        let unchanged = self.current_diff[start + 1..]
            .iter()
            .take_while(|line| line.to_string().starts_with(' '))
            .count();
        Some((first + unchanged).max(1))
    }

    /// Prepare to revert the current hunk, and ask the user to confirm.
    pub fn revert_current_hunk(&mut self) {
        let Some(path) = self.current_diff_file().map(str::to_string) else {
            self.show_error("Only changes in a file from the Files panel can be reverted");
            return;
        };
        let modified = self
            .file_list
            .iter()
            .any(|f| f.path == path && f.status == "M");
        if !modified {
            self.show_error("Only hunks of a modified file can be reverted");
            return;
        }
        let Some((index, start)) = self.current_hunk() else {
            self.show_error("There is no hunk to revert");
            return;
        };

        let end = self
            .hunk_starts()
            .find(|&next| next > start)
            .unwrap_or(self.current_diff.len());
        self.hunk_target = Some(HunkTarget {
            path,
            lines: self.current_diff[start..end].to_vec(),
            index,
            diff: self.diff_bytes.clone(),
        });
        self.active_window = ActiveWindow::ConfirmRevertHunk;
    }

    /// Called when the user confirms the prompt (presses 'y').
    pub fn confirm_revert_hunk(&mut self) {
        self.active_window = ActiveWindow::Diff;
        let Some(target) = self.hunk_target.take() else {
            return;
        };
        if self.is_busy() {
            return;
        }
        match self.revert_hunk(&target) {
            Ok(()) => {
                info!("Reverted hunk {} of {}", target.index + 1, target.path);
                self.show_info(format!("Reverted one hunk in {}", target.path));
            }
            Err(e) => self.show_error(e),
        }
        self.refresh_status();
    }

    fn revert_hunk(&self, target: &HunkTarget) -> Result<(), String> {
        let file = self.svn.dir.join(&target.path);
        let is_plain_file = file.symlink_metadata().is_ok_and(|m| m.is_file());
        if !is_plain_file {
            return Err(format!("{} is not a regular file", target.path));
        }
        let content =
            fs::read(&file).map_err(|e| format!("Could not read {}: {e}", target.path))?;
        let reverted = without_hunk(&content, &target.diff, target.index)?;
        fs::write(&file, reverted).map_err(|e| format!("Could not write {}: {e}", target.path))
    }
}

/// Return `content` with hunk number `index` of `diff` undone.
///
/// Works on bytes, so any encoding and line ending survives. The hunk has to
/// match `content` exactly; there is no guessing as in `patch`.
fn without_hunk(content: &[u8], diff: &[u8], index: usize) -> Result<Vec<u8>, String> {
    let hunk = parse_hunk(diff, index).ok_or("Could not read this hunk")?;
    let start: usize = content
        .split_inclusive(|&b| b == b'\n')
        .take(hunk.new_start)
        .map(<[u8]>::len)
        .sum();
    let end = start + hunk.new.len();
    // Without a final newline, the hunk has to reach the end of the file.
    let ends_on_line = hunk.new.is_empty() || hunk.new.ends_with(b"\n") || end == content.len();
    if !content[start..].starts_with(&hunk.new) || !ends_on_line {
        return Err(
            "The file does not match this hunk. It may have changed, or use SVN keywords or \
             line-ending conversion"
                .into(),
        );
    }
    Ok([&content[..start], &hunk.old, &content[end..]].concat())
}

struct Hunk {
    /// How many lines of the new file come before the hunk.
    new_start: usize,
    old: Vec<u8>,
    new: Vec<u8>,
}

fn parse_hunk(diff: &[u8], index: usize) -> Option<Hunk> {
    let mut lines = diff
        .split_inclusive(|&b| b == b'\n')
        .skip_while(|line| !line.starts_with(b"@@"));
    // Lines inside a hunk start with ' ', '+', '-' or '\', so every "@@" at the
    // start of a line is a header.
    let mut header = lines.next()?;
    for _ in 0..index {
        header = lines.find(|line| line.starts_with(b"@@"))?;
    }

    let header = String::from_utf8_lossy(header);
    let mut ranges = header.split(' ').skip(1);
    let (_, mut old_left) = parse_range(ranges.next()?.strip_prefix('-')?)?;
    let (first, mut new_left) = parse_range(ranges.next()?.strip_prefix('+')?)?;
    let mut hunk = Hunk {
        // An empty range names the line before it, others their first line.
        new_start: if new_left == 0 { first } else { first - 1 },
        old: Vec::new(),
        new: Vec::new(),
    };

    let mut last = b' ';
    for line in lines {
        let (&kind, text) = line.split_first()?;
        // "\ No newline at end of file" is about the line before it.
        if kind == b'\\' {
            if last != b'+' {
                hunk.old.pop();
            }
            if last != b'-' {
                hunk.new.pop();
            }
            continue;
        }
        if old_left == 0 && new_left == 0 {
            break;
        }
        if matches!(kind, b' ' | b'-') {
            old_left = old_left.checked_sub(1)?;
            hunk.old.extend_from_slice(text);
        }
        if matches!(kind, b' ' | b'+') {
            new_left = new_left.checked_sub(1)?;
            hunk.new.extend_from_slice(text);
        }
        if !matches!(kind, b' ' | b'-' | b'+') {
            return None;
        }
        last = kind;
    }
    (old_left == 0 && new_left == 0).then_some(hunk)
}

/// Parse `12,3`, or `12` for a single line, as the first line and the count.
fn parse_range(range: &str) -> Option<(usize, usize)> {
    let (first, count) = range.split_once(',').unwrap_or((range, "1"));
    let (first, count) = (first.parse().ok()?, count.parse().ok()?);
    (first > 0 || count == 0).then_some((first, count))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_current_change_line() {
        let mut app = App::test_new();
        app.current_diff = App::style_diff_output(
            "@@ -1,3 +1,4 @@\n+new\n a\n@@ -10,3 +11,3 @@\n x\n y\n-old\n+new\n",
        );
        assert_eq!(app.current_change_line(), Some(1));
        app.diff_scroll = 3;
        assert_eq!(app.current_change_line(), Some(13));
        app.current_diff.clear();
        assert_eq!(app.current_change_line(), None);
    }

    const DIFF: &[u8] = b"Index: f\n\
        ===\n\
        --- f\t(revision 1)\n\
        +++ f\t(working copy)\n\
        @@ -1,3 +1,4 @@\n a\n-b\n+B\n+x\n c\n\
        @@ -8 +9,0 @@\n-gone\n\
        @@ -10,2 +10,2 @@\n j\n-k\n\\ No newline at end of file\n+K\n";

    const CONTENT: &[u8] = b"a\nB\nx\nc\n5\n6\n7\n8\n9\nj\nK\n";

    fn undo(index: usize) -> String {
        String::from_utf8(without_hunk(CONTENT, DIFF, index).unwrap()).unwrap()
    }

    #[test]
    fn test_undoes_only_the_chosen_hunk() {
        assert_eq!(undo(0), "a\nb\nc\n5\n6\n7\n8\n9\nj\nK\n");
    }

    #[test]
    fn test_puts_back_removed_lines() {
        assert_eq!(undo(1), "a\nB\nx\nc\n5\n6\n7\n8\n9\ngone\nj\nK\n");
    }

    #[test]
    fn test_restores_a_missing_final_newline() {
        assert_eq!(undo(2), "a\nB\nx\nc\n5\n6\n7\n8\n9\nj\nk");
    }

    #[test]
    fn test_refuses_when_the_file_does_not_match() {
        assert!(without_hunk(b"something else\n", DIFF, 0).is_err());
        assert!(without_hunk(b"", DIFF, 2).is_err());
        assert!(without_hunk(CONTENT, DIFF, 3).is_err());
    }
}
