//! Moving around: focus, the cursor in each list, and scrolling the diff.

use super::App;
use crate::types::ActiveWindow;
use ratatui::layout::{Position, Rect};
use ratatui::widgets::ListState;

/// Where the panels were last drawn, for paging and mouse clicks.
#[derive(Default, Clone, Copy)]
pub struct PanelAreas {
    pub files: Rect,
    pub branches: Rect,
    pub revisions: Rect,
    pub diff: Rect,
    /// Whether there is room for the command log below the diff.
    pub fits_command_log: bool,
}

/// How many lines the mouse wheel and J/K scroll.
const SCROLL_STEP: isize = 3;

impl App {
    /// Move to a panel and show what is selected there.
    pub fn focus(&mut self, window: ActiveWindow) {
        if self.is_typing_search() {
            self.accept_search();
        }
        self.revision_prompt = None;
        if window == ActiveWindow::Diff && self.active_window != ActiveWindow::Diff {
            self.diff_opened_from = self.active_window.clone();
        }
        self.active_window = window;
        match self.active_window {
            ActiveWindow::ChangedFiles if self.path_under_cursor() != self.current_diff_file() => {
                self.refresh_diff();
            }
            ActiveWindow::Revisions => {
                let selected = self.selected_revision_source();
                if selected.is_some_and(|s| s != self.diff_source) {
                    self.refresh_revision_diff();
                }
            }
            ActiveWindow::RevisionFiles => self.refresh_revision_files(),
            _ => {}
        }
    }

    pub fn focus_next_panel(&mut self) {
        self.focus(match self.active_window {
            ActiveWindow::ChangedFiles => ActiveWindow::Branches,
            ActiveWindow::Branches => ActiveWindow::Revisions,
            _ => ActiveWindow::ChangedFiles,
        });
    }

    pub fn focus_previous_panel(&mut self) {
        self.focus(match self.active_window {
            ActiveWindow::ChangedFiles => ActiveWindow::Revisions,
            ActiveWindow::Revisions | ActiveWindow::RevisionFiles => ActiveWindow::Branches,
            _ => ActiveWindow::ChangedFiles,
        });
    }

    /// End the search if there is one, otherwise go back one level.
    pub fn go_back(&mut self) {
        if self.active_search().is_some() {
            self.search = None;
            return;
        }
        match self.active_window {
            ActiveWindow::Diff if self.blamed_line().is_some() => {
                self.focus(self.diff_opened_from.clone());
            }
            // Set directly: the diff should stay as it is.
            ActiveWindow::Diff => self.active_window = self.diff_opened_from.clone(),
            ActiveWindow::RevisionFiles => self.focus(ActiveWindow::Revisions),
            ActiveWindow::Revisions => self.show_newest_revisions(),
            _ => {}
        }
    }

    /// Move one row down, from the last to the first.
    pub fn move_down(&mut self) {
        match self.active_window {
            ActiveWindow::ChangedFiles => self.next_file(),
            ActiveWindow::Branches => self.next_branch(),
            ActiveWindow::Revisions => self.next_revision(),
            ActiveWindow::RevisionFiles => self.next_revision_file(),
            ActiveWindow::Diff => self.scroll_diff_down(),
            _ => {}
        }
    }

    /// Move one row up, from the first to the last.
    pub fn move_up(&mut self) {
        match self.active_window {
            ActiveWindow::ChangedFiles => self.previous_file(),
            ActiveWindow::Branches => self.previous_branch(),
            ActiveWindow::Revisions => self.previous_revision(),
            ActiveWindow::RevisionFiles => self.previous_revision_file(),
            ActiveWindow::Diff => self.scroll_diff_up(),
            _ => {}
        }
    }

    /// Move by several rows, stopping at the ends.
    pub fn move_by(&mut self, rows: isize) {
        if self.active_window == ActiveWindow::Diff {
            self.scroll_diff(rows);
            return;
        }
        let Some((list, len)) = self.active_list() else {
            return;
        };
        let from = list.selected().unwrap_or(0);
        if len > 0 {
            self.select_row(from.saturating_add_signed(rows).min(len - 1));
        }
    }

    /// Move by one page. `direction` is 1 for down and -1 for up.
    pub fn move_page(&mut self, direction: isize) {
        let area = match self.active_window {
            ActiveWindow::ChangedFiles => self.areas.files,
            ActiveWindow::Branches => self.areas.branches,
            ActiveWindow::Diff => self.areas.diff,
            _ => self.areas.revisions,
        };
        // Without the borders, and with one row in common.
        let rows = area.height.saturating_sub(3).max(1);
        self.move_by(direction * rows as isize);
    }

    pub fn scroll_diff(&mut self, lines: isize) {
        let last = self.last_diff_line();
        self.diff_scroll = self.diff_scroll.saturating_add_signed(lines).min(last);
    }

    /// Scroll the diff from any panel. `direction` is 1 for down and -1 for up.
    pub fn scroll_diff_step(&mut self, direction: isize) {
        self.scroll_diff(direction * SCROLL_STEP);
    }

    /// The cursor and the number of rows of the list in the active panel.
    fn active_list(&mut self) -> Option<(&mut ListState, usize)> {
        match self.active_window {
            ActiveWindow::ChangedFiles => {
                Some((&mut self.file_list_state, self.visible_items.len()))
            }
            ActiveWindow::Branches => Some((&mut self.branch_list_state, self.branch_list.len())),
            ActiveWindow::Revisions => {
                Some((&mut self.revision_list_state, self.revision_list.len()))
            }
            ActiveWindow::RevisionFiles => Some((
                &mut self.revision_file_list_state,
                self.revision_files.len(),
            )),
            _ => None,
        }
    }

    /// Put the cursor of the active panel on `row`, or scroll the diff to it.
    pub fn select_row(&mut self, row: usize) {
        if self.active_window == ActiveWindow::Diff {
            self.diff_scroll = row.min(self.last_diff_line());
            return;
        }
        let Some((list, len)) = self.active_list() else {
            return;
        };
        if row >= len || list.selected() == Some(row) {
            return;
        }
        list.select(Some(row));
        match self.active_window {
            ActiveWindow::ChangedFiles => self.refresh_diff(),
            ActiveWindow::Revisions => {
                self.refresh_revision_diff();
                self.load_more_at_end();
            }
            ActiveWindow::RevisionFiles => self.refresh_revision_file_diff(),
            _ => {}
        }
    }

    /// The panel in focus, also while a popup is open on top of it.
    pub fn focused_panel(&self) -> ActiveWindow {
        match self.active_window {
            ActiveWindow::Help | ActiveWindow::ConfirmResolve | ActiveWindow::ConfirmCleanUp => {
                self.prev_window
                    .clone()
                    .unwrap_or(ActiveWindow::ChangedFiles)
            }
            ActiveWindow::Commit
            | ActiveWindow::ConfirmDelete
            | ActiveWindow::ConfirmRevert
            | ActiveWindow::ConfirmIgnore => ActiveWindow::ChangedFiles,
            ActiveWindow::ConfirmSwitch => ActiveWindow::Branches,
            ActiveWindow::ConfirmRevertHunk => ActiveWindow::Diff,
            ref panel => panel.clone(),
        }
    }

    /// Whether the files of a revision take the place of the log.
    pub fn shows_revision_files(&self) -> bool {
        match self.focused_panel() {
            ActiveWindow::RevisionFiles => true,
            ActiveWindow::Diff => self.diff_opened_from == ActiveWindow::RevisionFiles,
            _ => false,
        }
    }

    /// The panel at a place on the screen.
    fn panel_at(&self, position: Position) -> Option<(ActiveWindow, Rect)> {
        let revisions = if self.shows_revision_files() {
            ActiveWindow::RevisionFiles
        } else {
            ActiveWindow::Revisions
        };
        [
            (ActiveWindow::ChangedFiles, self.areas.files),
            (ActiveWindow::Branches, self.areas.branches),
            (revisions, self.areas.revisions),
            (ActiveWindow::Diff, self.areas.diff),
        ]
        .into_iter()
        .find(|(_, area)| area.contains(position))
    }

    /// Focus the panel that was clicked, and select the row.
    /// Clicking the selected folder folds it.
    pub fn click(&mut self, position: Position) {
        let Some((window, area)) = self.panel_at(position) else {
            return;
        };
        self.focus(window);
        let Some((list, _)) = self.active_list() else {
            return;
        };
        // The first and last row of the area are borders.
        let inside = position.y > area.y && position.y + 1 < area.bottom();
        if !inside {
            return;
        }
        let row = list.offset() + (position.y - area.y - 1) as usize;
        if list.selected() == Some(row) && self.active_window == ActiveWindow::ChangedFiles {
            self.toggle_folder();
        } else {
            self.select_row(row);
        }
    }

    /// Scroll the diff under the mouse, or move the cursor of the list there.
    pub fn wheel(&mut self, position: Position, direction: isize) {
        match self.panel_at(position) {
            Some((ActiveWindow::Diff, _)) => self.scroll_diff_step(direction),
            Some((window, _)) => {
                self.focus(window);
                self.move_by(direction);
            }
            None => {}
        }
    }
}
