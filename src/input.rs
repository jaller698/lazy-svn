//! Maps key presses and mouse events to `App` actions.
//!
//! Popups take every key while they are open. Otherwise `keys.rs` says which
//! key does what, and `run` does it.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Position;

use crate::app::App;
use crate::keys::{Action, action_for};
use crate::types::{ActiveWindow, CommitField};

/// Whether the app keeps running after a key press.
#[derive(Debug, PartialEq)]
pub enum Flow {
    Continue,
    Quit,
}

pub fn handle_key(app: &mut App, key: KeyEvent) -> Flow {
    app.dismiss_notice();
    match app.active_window {
        ActiveWindow::Commit => commit_popup(app, key),
        ActiveWindow::ConfirmDelete => confirm_delete(app, key.code),
        ActiveWindow::ConfirmRevert => confirm_revert(app, key.code),
        ActiveWindow::ConfirmIgnore => confirm_ignore(app, key.code),
        ActiveWindow::ConfirmRevertHunk => confirm_revert_hunk(app, key.code),
        ActiveWindow::ConfirmSwitch => confirm_switch(app, key.code),
        ActiveWindow::Help => return help(app, key),
        _ => return panel(app, key),
    }
    Flow::Continue
}

fn quit(app: &mut App) -> Flow {
    if app.request_quit() {
        log::info!("User quit");
        Flow::Quit
    } else {
        Flow::Continue
    }
}

fn panel(app: &mut App, key: KeyEvent) -> Flow {
    if app.is_typing_search() {
        search_text(app, key);
        return Flow::Continue;
    }
    if app.revision_prompt.is_some() {
        revision_number(app, key);
        return Flow::Continue;
    }
    match action_for(&app.active_window, key) {
        Some(Action::Quit) => return quit(app),
        Some(action) => run(app, action),
        None => {}
    }
    Flow::Continue
}

fn run(app: &mut App, action: Action) {
    log::debug!("{action:?} in {:?}", app.active_window);
    let changes_something = matches!(
        action,
        Action::Commit
            | Action::Discard
            | Action::Add
            | Action::Delete
            | Action::UndoDelete
            | Action::SwitchBranch
            | Action::UpdateToRevision
            | Action::RevertHunk
    );
    // Say so before opening a popup, rather than after the user confirms it.
    if changes_something && app.is_busy() {
        return;
    }
    match action {
        Action::Down => app.move_down(),
        Action::Up => app.move_up(),
        Action::PageDown => app.move_page(1),
        Action::PageUp => app.move_page(-1),
        Action::Top => app.select_row(0),
        Action::Bottom => app.move_by(isize::MAX),
        Action::NextPanel => app.focus_next_panel(),
        Action::PreviousPanel => app.focus_previous_panel(),
        Action::FocusFiles => app.focus(ActiveWindow::ChangedFiles),
        Action::FocusBranches => app.focus(ActiveWindow::Branches),
        Action::FocusRevisions => app.focus(ActiveWindow::Revisions),
        Action::FocusDiff | Action::ViewDiff => app.focus(ActiveWindow::Diff),
        Action::ScrollDiffDown => app.scroll_diff_step(1),
        Action::ScrollDiffUp => app.scroll_diff_step(-1),
        Action::Search => app.start_search(),
        Action::NextMatch => app.go_to_match(true),
        Action::PreviousMatch => app.go_to_match(false),
        Action::ToggleCommandLog => app.toggle_command_log(),
        Action::Refresh => app.refresh_all(),
        Action::Back => app.go_back(),
        Action::Help => app.open_help(),
        Action::ToggleMark => app.toggle_file_selection(),
        Action::ToggleAllMarks => app.toggle_all_marks(),
        Action::OpenFile => app.open_selected_file(),
        Action::Commit => {
            // Load any previously saved draft into the message field.
            if app.commit_message.is_empty() {
                app.load_commit_draft();
            }
            app.active_window = ActiveWindow::Commit;
        }
        Action::Discard => app.svn_revert_marked(),
        Action::Add => app.svn_add_marked(),
        Action::Delete => app.svn_delete_marked(),
        Action::UndoDelete => app.undo_last_delete(),
        Action::Ignore => app.ignore_current_file(),
        Action::SwitchBranch => app.switch_to_selected_branch(),
        Action::BrowseRevision => app.focus(ActiveWindow::RevisionFiles),
        Action::UpdateToRevision => app.update_to_revision(),
        Action::LoadMoreRevisions => app.load_more_revisions(),
        Action::GoToRevision => app.ask_for_revision(),
        Action::NextHunk => app.scroll_diff_next_hunk(),
        Action::PreviousHunk => app.scroll_diff_prev_hunk(),
        Action::RevertHunk => app.revert_current_hunk(),
        Action::OpenInNeovim => app.open_in_nvim(),
        // Handled in `panel`, because it has to end the main loop.
        Action::Quit => {}
    }
}

/// While the user types a search, keys are text.
fn search_text(app: &mut App, key: KeyEvent) {
    match key.code {
        KeyCode::Enter => app.accept_search(),
        KeyCode::Esc => app.cancel_search(),
        KeyCode::Down => app.go_to_match(true),
        KeyCode::Up => app.go_to_match(false),
        KeyCode::Backspace => app.edit_search(|text| {
            text.pop();
        }),
        KeyCode::Char('c') if is_shortcut(key) => app.cancel_search(),
        KeyCode::Char('u') if is_shortcut(key) => app.edit_search(String::clear),
        KeyCode::Char(c) if !is_shortcut(key) => app.edit_search(|text| text.push(c)),
        _ => {}
    }
}

/// While the user types the number of a revision.
fn revision_number(app: &mut App, key: KeyEvent) {
    let Some(number) = &mut app.revision_prompt else {
        return;
    };
    match key.code {
        KeyCode::Enter => app.go_to_typed_revision(),
        KeyCode::Esc => app.revision_prompt = None,
        KeyCode::Char('c') if is_shortcut(key) => app.revision_prompt = None,
        KeyCode::Backspace => {
            number.pop();
        }
        // Other characters are ignored, so typing "r12" works too.
        KeyCode::Char(c) if c.is_ascii_digit() => number.push(c),
        _ => {}
    }
}

/// Whether Ctrl makes this a shortcut. Ctrl+Alt is AltGr on some systems.
fn is_shortcut(key: KeyEvent) -> bool {
    key.modifiers.contains(KeyModifiers::CONTROL) && !key.modifiers.contains(KeyModifiers::ALT)
}

fn help(app: &mut App, key: KeyEvent) -> Flow {
    if key.code == KeyCode::Esc {
        app.close_help();
        return Flow::Continue;
    }
    // Drawing keeps `help_scroll` within the text.
    match action_for(&ActiveWindow::Help, key) {
        Some(Action::Help) => app.close_help(),
        Some(Action::Quit) => return quit(app),
        Some(Action::Down) => app.help_scroll += 1,
        Some(Action::Up) => app.help_scroll = app.help_scroll.saturating_sub(1),
        Some(Action::PageDown | Action::ScrollDiffDown) => app.help_scroll += HELP_PAGE,
        Some(Action::PageUp | Action::ScrollDiffUp) => {
            app.help_scroll = app.help_scroll.saturating_sub(HELP_PAGE);
        }
        Some(Action::Top) => app.help_scroll = 0,
        Some(Action::Bottom) => app.help_scroll = usize::MAX / 2,
        _ => {}
    }
    Flow::Continue
}

const HELP_PAGE: usize = 10;

pub fn handle_mouse(app: &mut App, mouse: MouseEvent) {
    let position = Position::new(mouse.column, mouse.row);
    let direction = match mouse.kind {
        MouseEventKind::ScrollDown => 1,
        MouseEventKind::ScrollUp => -1,
        _ => 0,
    };
    let is_click = mouse.kind == MouseEventKind::Down(MouseButton::Left);
    match app.active_window {
        ActiveWindow::Help => {
            app.help_scroll = app.help_scroll.saturating_add_signed(direction);
        }
        // Other popups wait for an answer from the keyboard.
        _ if app.focused_panel() != app.active_window => {}
        _ if is_click => {
            app.dismiss_notice();
            app.click(position);
        }
        _ if direction != 0 => app.wheel(position, direction),
        _ => {}
    }
}

fn confirm_delete(app: &mut App, code: KeyCode) {
    match code {
        KeyCode::Char('y') | KeyCode::Enter => {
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
        KeyCode::Char('y') | KeyCode::Enter => {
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
        KeyCode::Char('y') | KeyCode::Enter => {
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
        KeyCode::Char('y') | KeyCode::Enter => app.confirm_revert_hunk(),
        KeyCode::Char('n') | KeyCode::Esc => {
            app.hunk_target = None;
            app.active_window = ActiveWindow::Diff;
        }
        _ => {}
    }
}

fn confirm_switch(app: &mut App, code: KeyCode) {
    match code {
        KeyCode::Char('y') | KeyCode::Enter => app.confirm_switch(),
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
        // Other Ctrl shortcuts are not text.
        KeyCode::Char(_) if is_shortcut(key) => {}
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
            ActiveWindow::ChangedFiles,
        ] {
            press(&mut app, KeyCode::Tab);
            assert_eq!(app.active_window, expected);
        }
        press(&mut app, KeyCode::BackTab);
        assert_eq!(app.active_window, ActiveWindow::Revisions);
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

    #[test]
    fn test_esc_leaves_the_diff_for_the_panel_it_was_opened_from() {
        let mut app = App::test_new();
        press(&mut app, KeyCode::Char('2'));
        press(&mut app, KeyCode::Char('0'));
        assert_eq!(app.active_window, ActiveWindow::Diff);
        press(&mut app, KeyCode::Esc);
        assert_eq!(app.active_window, ActiveWindow::Branches);
    }

    #[test]
    fn test_keys_are_text_while_typing_a_search() {
        let mut app = App::test_new();
        for c in ['/', 'q', 'd'] {
            assert_eq!(press(&mut app, KeyCode::Char(c)), Flow::Continue);
        }
        assert_eq!(app.search.as_ref().unwrap().text, "qd");
        press(&mut app, KeyCode::Enter);
        assert!(!app.is_typing_search());
        press(&mut app, KeyCode::Esc);
        assert!(app.search.is_none());
    }

    #[test]
    fn test_nothing_else_can_be_changed_during_an_action() {
        let mut app = App::test_new();
        app.file_list = vec![crate::types::SvnFile {
            status: "M".into(),
            path: "a.txt".into(),
        }];
        app.toggle_all_marks();
        app.start_action("Waiting", |_| Box::new(|_| {}));
        press(&mut app, KeyCode::Char('D'));
        assert_eq!(app.active_window, ActiveWindow::ChangedFiles);
        assert!(app.notice.as_ref().unwrap().is_error);
        // Quitting waits for the action, unless the user insists.
        assert_eq!(press(&mut app, KeyCode::Char('q')), Flow::Continue);
        assert_eq!(press(&mut app, KeyCode::Char('q')), Flow::Quit);
        app.settle();
    }
}
