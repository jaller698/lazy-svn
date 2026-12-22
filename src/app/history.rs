//! The history of one file, shown in the Revisions panel, and blame, shown in
//! the Diff panel.

use super::{App, DiffSource};
use crate::jobs::Slot;
use crate::svn::{self, HistoryStart, Svn};
use crate::types::{ActiveWindow, SvnFile, SvnRevision, Target};
use log::info;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};

/// A file that the user points at.
struct PickedFile {
    target: Target,
    /// `None` for the version in the working copy.
    revision: Option<String>,
}

fn in_working_copy(path: &str) -> PickedFile {
    PickedFile {
        target: Target::new(path.trim_end_matches('/')),
        revision: None,
    }
}

/// The file in a diff, if it is about only one.
fn picked_from(source: &DiffSource) -> Option<PickedFile> {
    match source {
        DiffSource::File(path) => Some(in_working_copy(path)),
        DiffSource::Blame { target, revision } => Some(PickedFile {
            target: target.clone(),
            revision: revision.clone(),
        }),
        DiffSource::RevisionFile { revision, target } => Some(PickedFile {
            target: target.clone(),
            revision: Some(revision.clone()),
        }),
        DiffSource::Nothing | DiffSource::Revision(_) => None,
    }
}

/// Color a line of `svn blame`: the revision, the author, then the text.
pub(super) fn style_blame_line(line: &str) -> Line<'static> {
    let rest = line.trim_start();
    let revision_end = line.len() - rest.len() + rest.find(' ').unwrap_or(rest.len());
    let (revision, rest) = line.split_at(revision_end);
    let author = rest.trim_start();
    let author_end = rest.len() - author.len() + author.find(' ').unwrap_or(author.len());
    let (author, text) = rest.split_at(author_end);
    Line::from(vec![
        Span::styled(revision.to_string(), Style::default().fg(Color::Yellow)),
        Span::styled(author.to_string(), Style::default().fg(Color::Cyan)),
        Span::raw(text.to_string()),
    ])
}

/// The file that the log is limited to.
#[derive(Clone)]
pub struct History {
    start: HistoryStart,
    /// The repository root, if the file is not in the current folder.
    /// See `SvnRevision::outside`.
    outside: Option<String>,
}

impl History {
    pub fn target(&self) -> &Target {
        &self.start.target
    }

    /// Find the history of `file`. `folder` is the URL of the current folder.
    fn find(
        svn: &Svn,
        file: &PickedFile,
        folder: Option<&str>,
        limit: usize,
    ) -> Result<(History, Vec<SvnRevision>), String> {
        let (start, log) = svn.history(&file.target, file.revision.as_deref(), limit)?;
        let is_url = file.target.path.contains("://");
        let is_inside = |folder: &str| file.target.path.starts_with(&format!("{folder}/"));
        let outside = if is_url && !folder.is_some_and(is_inside) {
            Some(svn.root_url()?)
        } else {
            None
        };
        let history = History { start, outside };
        let revisions = history.parse(&log);
        Ok((history, revisions))
    }

    pub(super) fn load(&self, svn: &Svn, limit: usize) -> Result<Vec<SvnRevision>, String> {
        let log = svn.history_from(&self.start, limit)?;
        Ok(self.parse(&log))
    }

    fn parse(&self, log: &str) -> Vec<SvnRevision> {
        let mut revisions = svn::parse_log(log);
        for revision in &mut revisions {
            revision.outside = self.outside.clone();
        }
        revisions
    }
}

impl App {
    /// The file under the cursor, or the one that the Diff panel shows.
    fn picked_file(&self) -> Option<PickedFile> {
        match self.active_window {
            ActiveWindow::ChangedFiles => self.path_under_cursor().map(in_working_copy),
            ActiveWindow::RevisionFiles => {
                let selected = self.revision_file_list_state.selected()?;
                Some(PickedFile {
                    target: Target::new(&*self.revision_files.get(selected)?.path),
                    revision: self.revision_files_of.clone(),
                })
            }
            ActiveWindow::Revisions => picked_from(&self.selected_revision_source()?),
            _ => picked_from(&self.diff_source),
        }
    }

    /// Like `picked_file`, but tell the user if there is no history to look at.
    fn picked_file_with_history(&mut self) -> Option<PickedFile> {
        let Some(file) = self.picked_file() else {
            let hint = "Pick a file first. H in the Files panel lists its revisions";
            self.show_error(match self.active_window {
                ActiveWindow::Revisions => hint,
                _ => "Select a file first",
            });
            return None;
        };
        let is_unversioned = |f: &SvnFile| f.path == file.target.path && f.status == "?";
        if file.revision.is_none() && self.file_list.iter().any(is_unversioned) {
            self.show_error(format!(
                "{} is not under version control yet",
                file.target.path
            ));
            return None;
        }
        Some(file)
    }

    /// List only the revisions that changed the file.
    pub fn show_file_history(&mut self) {
        let Some(file) = self.picked_file_with_history() else {
            return;
        };
        let limit = self.revision_log_limit;
        let folder = self.repository_url.clone();
        let label = format!("Loading the history of {}", file.target.name());
        self.jobs.start(Slot::Log, &label, &self.svn, move |svn| {
            let result = History::find(svn, &file, folder.as_deref(), limit);
            Box::new(move |app| match result {
                Ok((history, revisions)) => {
                    info!("Showing the history of {}", file.target.path);
                    app.history = Some(history);
                    app.log_from = None;
                    app.revision_list_state.select(None);
                    app.show_log(revisions);
                    app.focus(ActiveWindow::Revisions);
                }
                Err(e) => {
                    app.show_error(e);
                    app.load_first_log();
                }
            })
        });
    }

    /// Show who last changed each line of the file, and when.
    pub fn show_blame(&mut self) {
        let Some(file) = self.picked_file_with_history() else {
            return;
        };
        let version = match &file.revision {
            Some(revision) => format!("{} in r{revision}", file.target.name()),
            None => file.target.name().to_string(),
        };
        let heading = format!("Blame of {version}. Press Enter to go to the revision of a line.");
        let PickedFile { target, revision } = file;
        let source = DiffSource::Blame {
            target: target.clone(),
            revision: revision.clone(),
        };
        self.focus(ActiveWindow::Diff);
        self.load_diff(source, Some(heading), false, move |svn| {
            svn.blame(&target, revision.as_deref())
        });
    }

    /// Go to the revision that last changed the line at the top of the panel.
    pub fn go_to_blamed_revision(&mut self) {
        if !matches!(self.diff_source, DiffSource::Blame { .. }) {
            return;
        }
        let top = self.blamed_line().and_then(|i| self.current_diff.get(i));
        let text = top.map(|line| line.to_string()).unwrap_or_default();
        match text.split_whitespace().next() {
            Some("-") => self.show_error("This line has not been committed yet"),
            Some(revision) if revision.parse::<u64>().is_ok() => {
                self.focus(ActiveWindow::Revisions);
                self.go_to_revision(revision);
            }
            _ => {}
        }
    }

    /// The line of the Diff panel that `go_to_blamed_revision` is about.
    /// The heading stands for the first line below it.
    pub fn blamed_line(&self) -> Option<usize> {
        let is_blame = matches!(self.diff_source, DiffSource::Blame { .. });
        is_blame.then(|| self.diff_scroll.max(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_style_blame_line_keeps_the_text() {
        for line in [
            "     3    chris   indented",
            "     -          - new",
            "  12 ann",
            "",
        ] {
            assert_eq!(style_blame_line(line).to_string(), line);
        }
        let line = style_blame_line("     3    chris   indented");
        assert_eq!(line.spans[0].content, "     3");
        assert_eq!(line.spans[1].content, "    chris");
    }
}
