//! Maps key presses to `App` actions.
//!
//! Popups take every key while they are open. Otherwise the keys that work
//! everywhere are tried first, then the ones for the focused panel.
//! Update `KEYBINDINGS` in `types.rs` when you change a key here.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::app::App;
use crate::types::{ActiveWindow, CommitField};

/// Whether the app keeps running after a key press.
#[derive(Debug, PartialEq)]
pub enum Flow {
    Continue,
    Quit,
}

pub fn handle_key(app: &mut App, key: KeyEvent) -> Flow {
    app.notice = None;
    match app.active_window {
        ActiveWindow::Commit => commit_popup(app, key),
        ActiveWindow::ConfirmDelete => confirm_delete(app, key.code),
        ActiveWindow::ConfirmRevert => confirm_revert(app, key.code),
        ActiveWindow::ConfirmIgnore => confirm_ignore(app, key.code),
        ActiveWindow::ConfirmRevertHunk => confirm_revert_hunk(app, key.code),
        ActiveWindow::ConfirmSwitch => confirm_switch(app, key.code),
        ActiveWindow::Help => match key.code {
            KeyCode::Char('?') => app.close_help(),
            KeyCode::Char('q') => return quit(),
            _ => {}
        },
        _ => return panel(app, key.code),
    }
    Flow::Continue
}

fn quit() -> Flow {
    log::info!("User quit");
    Flow::Quit
}

fn panel(app: &mut App, code: KeyCode) -> Flow {
    match code {
        KeyCode::Char('?') => app.open_help(),
        KeyCode::Char('q') => return quit(),
        KeyCode::Char('1') => switch_to(app, ActiveWindow::ChangedFiles),
        KeyCode::Char('2') => switch_to(app, ActiveWindow::Branches),
        KeyCode::Char('3') => switch_to(app, ActiveWindow::Revisions),
        KeyCode::Char('4') => switch_to(app, ActiveWindow::Diff),
        KeyCode::Tab => {
            let next = next_panel(&app.active_window);
            switch_to(app, next);
        }
        // In the Files panel 'r' reverts instead; see `files_panel`.
        KeyCode::Char('r') if app.active_window != ActiveWindow::ChangedFiles => {
            log::info!("Refreshing all data");
            app.refresh_status();
            app.refresh_branches();
            app.refresh_log();
        }
        _ => match app.active_window {
            ActiveWindow::ChangedFiles => files_panel(app, code),
            ActiveWindow::Branches => branches_panel(app, code),
            ActiveWindow::Revisions => revisions_panel(app, code),
            ActiveWindow::RevisionFiles => revision_files_panel(app, code),
            ActiveWindow::Diff => diff_panel(app, code),
            // Popups are handled in `handle_key`.
            _ => {}
        },
    }
    Flow::Continue
}

fn switch_to(app: &mut App, window: ActiveWindow) {
    app.active_window = window;
    log::debug!("Switched active window to {:?}", app.active_window);
}

fn next_panel(current: &ActiveWindow) -> ActiveWindow {
    match current {
        ActiveWindow::ChangedFiles => ActiveWindow::Branches,
        ActiveWindow::Branches => ActiveWindow::Revisions,
        ActiveWindow::Revisions => ActiveWindow::RevisionFiles,
        ActiveWindow::RevisionFiles => ActiveWindow::Diff,
        _ => ActiveWindow::ChangedFiles,
    }
}

fn files_panel(app: &mut App, code: KeyCode) {
    match code {
        KeyCode::Char('j') => app.next_file(),
        KeyCode::Char('k') => app.previous_file(),
        KeyCode::Enter => app.toggle_folder(),
        KeyCode::Char(' ') => app.toggle_file_selection(),
        KeyCode::Char('a') => {
            app.svn_add_marked();
            log::debug!("Ran svn add on marked files");
        }
        KeyCode::Char('d') => {
            app.svn_delete_marked();
            log::debug!("Opened delete confirmation for marked files");
        }
        KeyCode::Char('r') => {
            app.svn_revert_marked();
            log::debug!("Opened revert confirmation for marked files");
        }
        KeyCode::Char('u') => {
            app.undo_last_delete();
            log::debug!("Undid last delete");
        }
        KeyCode::Char('i') => {
            app.ignore_current_file();
            log::debug!("Opened ignore confirmation for hovered file");
        }
        KeyCode::Char('c') => {
            // Load any previously saved draft into the message field.
            if app.commit_message.is_empty() {
                app.load_commit_draft();
            }
            app.active_window = ActiveWindow::Commit;
            log::debug!("Opened commit window");
        }
        _ => {}
    }
}

fn branches_panel(app: &mut App, code: KeyCode) {
    match code {
        KeyCode::Char('j') => app.next_branch(),
        KeyCode::Char('k') => app.previous_branch(),
        KeyCode::Enter => app.switch_to_selected_branch(),
        _ => {}
    }
}

fn revisions_panel(app: &mut App, code: KeyCode) {
    match code {
        KeyCode::Char('j') => app.next_revision(),
        KeyCode::Char('k') => app.previous_revision(),
        KeyCode::Char('l') => app.load_more_revisions(),
        KeyCode::Char('f') => {
            app.refresh_revision_files();
            app.active_window = ActiveWindow::RevisionFiles;
            app.refresh_revision_file_diff();
        }
        KeyCode::Enter => {
            log::info!("Updating working copy to selected revision");
            app.update_to_revision();
        }
        _ => {}
    }
}

fn revision_files_panel(app: &mut App, code: KeyCode) {
    match code {
        KeyCode::Char('j') => app.next_revision_file(),
        KeyCode::Char('k') => app.previous_revision_file(),
        KeyCode::Esc => app.active_window = ActiveWindow::Revisions,
        KeyCode::Enter => {
            app.refresh_revision_file_diff();
            app.active_window = ActiveWindow::Diff;
        }
        _ => {}
    }
}

fn diff_panel(app: &mut App, code: KeyCode) {
    match code {
        KeyCode::Char('j') => app.scroll_diff_down(),
        KeyCode::Char('k') => app.scroll_diff_up(),
        KeyCode::Char('}') => app.scroll_diff_next_hunk(),
        KeyCode::Char('{') => app.scroll_diff_prev_hunk(),
        KeyCode::Char('x') => app.revert_current_hunk(),
        KeyCode::Char('o') => app.open_current_diff_in_nvim(),
        _ => {}
    }
}

fn confirm_delete(app: &mut App, code: KeyCode) {
    match code {
        KeyCode::Char('y') => {
            log::info!("User confirmed delete");
            app.confirm_delete();
        }
        KeyCode::Char('n') | KeyCode::Esc => {
            log::debug!("Delete cancelled");
            app.delete_targets.clear();
            app.active_window = ActiveWindow::ChangedFiles;
        }
        _ => {}
    }
}

fn confirm_revert(app: &mut App, code: KeyCode) {
    match code {
        KeyCode::Char('y') => {
            log::info!("User confirmed revert");
            app.confirm_revert();
        }
        KeyCode::Char('n') | KeyCode::Esc => {
            log::debug!("Revert cancelled");
            app.revert_targets.clear();
            app.active_window = ActiveWindow::ChangedFiles;
        }
        _ => {}
    }
}

fn confirm_ignore(app: &mut App, code: KeyCode) {
    match code {
        KeyCode::Char('y') => {
            log::info!("User confirmed ignore");
            app.confirm_ignore();
        }
        KeyCode::Char('n') | KeyCode::Esc => {
            log::debug!("Ignore cancelled");
            app.ignore_target = None;
            app.active_window = ActiveWindow::ChangedFiles;
        }
        _ => {}
    }
}

fn confirm_revert_hunk(app: &mut App, code: KeyCode) {
    match code {
        KeyCode::Char('y') => app.confirm_revert_hunk(),
        KeyCode::Char('n') | KeyCode::Esc => {
            app.hunk_target = None;
            app.active_window = ActiveWindow::Diff;
        }
        _ => {}
    }
}

fn confirm_switch(app: &mut App, code: KeyCode) {
    match code {
        KeyCode::Char('y') => app.confirm_switch(),
        KeyCode::Char('n') | KeyCode::Esc => {
            app.switch_target = None;
            app.active_window = ActiveWindow::Branches;
        }
        _ => {}
    }
}

fn commit_popup(app: &mut App, key: KeyEvent) {
    match key.code {
        KeyCode::Esc => {
            // Save message as draft before discarding it.
            app.save_commit_draft();
            app.active_window = ActiveWindow::ChangedFiles;
            app.commit_message.clear();
            app.commit_message_cursor = 0;
            app.commit_username.clear();
            app.commit_password.clear();
            app.commit_active_field = CommitField::Message;
            log::debug!("Commit cancelled");
        }
        // Ctrl+S submits from any field. So does Ctrl+Enter, but many terminals
        // send that as a plain Enter.
        KeyCode::Char('s') | KeyCode::Enter if key.modifiers.contains(KeyModifiers::CONTROL) => {
            log::info!("User confirmed commit");
            app.do_commit();
        }
        // Other Ctrl shortcuts are not text. Ctrl+Alt is AltGr on some systems.
        KeyCode::Char(_)
            if key.modifiers.contains(KeyModifiers::CONTROL)
                && !key.modifiers.contains(KeyModifiers::ALT) => {}
        KeyCode::Tab => {
            app.commit_active_field = match app.commit_active_field {
                CommitField::Message => CommitField::Username,
                CommitField::Username => CommitField::Password,
                CommitField::Password => CommitField::Message,
            };
        }
        KeyCode::BackTab => {
            app.commit_active_field = match app.commit_active_field {
                CommitField::Message => CommitField::Password,
                CommitField::Username => CommitField::Message,
                CommitField::Password => CommitField::Username,
            };
        }
        code => match app.commit_active_field {
            CommitField::Message => commit_message_field(app, code),
            CommitField::Username => match code {
                KeyCode::Enter => app.commit_active_field = CommitField::Password,
                KeyCode::Backspace => {
                    app.commit_username.pop();
                }
                KeyCode::Char(c) => app.commit_username.push(c),
                _ => {}
            },
            CommitField::Password => match code {
                KeyCode::Enter => {
                    log::info!("User confirmed commit (Enter on password)");
                    app.do_commit();
                }
                KeyCode::Backspace => {
                    app.commit_password.pop();
                }
                KeyCode::Char(c) => app.commit_password.push(c),
                _ => {}
            },
        },
    }
}

fn commit_message_field(app: &mut App, code: KeyCode) {
    match code {
        KeyCode::Enter => app.commit_message_insert_char('\n'),
        KeyCode::Backspace => app.commit_message_delete_before_cursor(),
        KeyCode::Left => app.commit_message_move_left(),
        KeyCode::Right => app.commit_message_move_right(),
        KeyCode::Up => app.commit_message_move_up(),
        KeyCode::Down => app.commit_message_move_down(),
        KeyCode::Home => app.commit_message_move_to_line_start(),
        KeyCode::End => app.commit_message_move_to_line_end(),
        KeyCode::Char(c) => app.commit_message_insert_char(c),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(app: &mut App, code: KeyCode) -> Flow {
        handle_key(app, KeyEvent::new(code, KeyModifiers::NONE))
    }

    #[test]
    fn test_tab_cycles_through_panels() {
        let mut app = App::test_new();
        for expected in [
            ActiveWindow::Branches,
            ActiveWindow::Revisions,
            ActiveWindow::RevisionFiles,
            ActiveWindow::Diff,
            ActiveWindow::ChangedFiles,
        ] {
            press(&mut app, KeyCode::Tab);
            assert_eq!(app.active_window, expected);
        }
    }

    #[test]
    fn test_q_quits_from_panels_and_help_but_is_text_in_commit_popup() {
        let mut app = App::test_new();
        assert_eq!(press(&mut app, KeyCode::Char('q')), Flow::Quit);
        app.open_help();
        assert_eq!(press(&mut app, KeyCode::Char('q')), Flow::Quit);
        app.active_window = ActiveWindow::Commit;
        assert_eq!(press(&mut app, KeyCode::Char('q')), Flow::Continue);
        assert_eq!(app.commit_message, "q");
    }

    #[test]
    fn test_cancelling_a_delete_clears_its_targets() {
        let mut app = App::test_new();
        app.delete_targets = vec!["a.txt".into()];
        app.active_window = ActiveWindow::ConfirmDelete;
        press(&mut app, KeyCode::Char('n'));
        assert!(app.delete_targets.is_empty());
        assert_eq!(app.active_window, ActiveWindow::ChangedFiles);
    }

    #[test]
    fn test_commit_popup_types_into_the_focused_field() {
        let mut app = App::test_new();
        app.active_window = ActiveWindow::Commit;
        press(&mut app, KeyCode::Char('m'));
        press(&mut app, KeyCode::Enter);
        press(&mut app, KeyCode::Tab);
        press(&mut app, KeyCode::Char('u'));
        press(&mut app, KeyCode::Enter);
        press(&mut app, KeyCode::Char('p'));
        assert_eq!(app.commit_message, "m\n");
        assert_eq!(app.commit_username, "u");
        assert_eq!(app.commit_password, "p");
    }
}
