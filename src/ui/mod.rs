//! Drawing: `ui` lays out the panels and puts the open popup on top.

mod panels;
mod popups;

use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout},
};

use crate::app::{App, PanelAreas};
use crate::types::ActiveWindow;

pub fn ui(f: &mut Frame, app: &mut App) {
    let (main, status_bar) = panels::split_off_status_bar(app, f.area());

    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(30), Constraint::Percentage(70)])
        .split(main);

    let left_chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Ratio(1, 3),
            Constraint::Ratio(1, 3),
            Constraint::Ratio(1, 3),
        ])
        .split(chunks[0]);

    panels::files(f, app, left_chunks[0]);
    panels::branches(f, app, left_chunks[1]);
    panels::revisions(f, app, left_chunks[2]);
    let (diff, command_log) = panels::split_off_command_log(app, chunks[1]);
    panels::diff(f, app, diff);
    panels::command_log(f, app, command_log);
    app.areas = PanelAreas {
        files: left_chunks[0],
        branches: left_chunks[1],
        revisions: left_chunks[2],
        diff,
        fits_command_log: panels::fits_command_log(chunks[1]),
    };

    match app.active_window {
        ActiveWindow::Commit => popups::commit(f, app),
        ActiveWindow::ConfirmDelete => popups::confirm_delete(f, app),
        ActiveWindow::ConfirmRevert => popups::confirm_revert(f, app),
        ActiveWindow::ConfirmIgnore => popups::confirm_ignore(f, app),
        ActiveWindow::ConfirmRevertHunk => popups::confirm_revert_hunk(f, app),
        ActiveWindow::ConfirmSwitch => popups::confirm_switch(f, app),
        ActiveWindow::ConfirmResolve => popups::confirm_resolve(f, app),
        ActiveWindow::ConfirmCleanUp => popups::confirm_clean_up(f),
        ActiveWindow::Help => popups::help(f, app),
        _ => {}
    }

    // Last, so that a popup never hides an error.
    panels::status_bar(f, app, status_bar);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::help_sections;
    use crate::types::FileTreeNode;
    use ratatui::{Terminal, backend::TestBackend, style::Color};

    fn screen(app: &mut App, width: u16, height: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|f| ui(f, app)).unwrap();
        let buffer = terminal.backend().buffer();
        let rows = buffer.content().chunks(width as usize);
        rows.map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn test_help_window_shows_every_key_when_scrolled() {
        let mut app = App::test_new();
        app.open_help();
        let mut seen = String::new();
        for scroll in 0..80 {
            app.help_scroll = scroll;
            seen.push_str(&screen(&mut app, 120, 40));
        }
        for (_, bindings) in help_sections(&ActiveWindow::ChangedFiles) {
            for binding in bindings {
                assert!(
                    seen.contains(&binding.keys_label()),
                    "{}",
                    binding.description
                );
                assert!(
                    seen.contains(binding.description),
                    "{}",
                    binding.description
                );
            }
        }
    }

    #[test]
    fn test_bottom_line_shows_the_keys_of_the_panel() {
        let mut app = App::test_new();
        let bottom =
            |app: &mut App, width| screen(app, width, 20).lines().last().unwrap().to_string();
        assert!(bottom(&mut app, 120).contains("Commit: c"));
        app.active_window = ActiveWindow::Diff;
        assert!(bottom(&mut app, 120).contains("Discard hunk: d"));
        // The way to the full list is always there.
        assert!(bottom(&mut app, 40).contains("Keys: ?"));
    }

    #[test]
    fn test_version_is_in_the_bottom_right_corner() {
        let mut app = App::test_new();
        let version = concat!(" v", env!("CARGO_PKG_VERSION"));
        for width in [60, 120] {
            assert!(screen(&mut app, width, 20).ends_with(version), "{width}");
        }
        // The keys go first when there is no room.
        assert!(!screen(&mut app, 40, 20).contains(version));
    }

    #[test]
    fn test_command_log_leaves_room_for_the_diff() {
        let mut app = App::test_new();
        assert!(screen(&mut app, 100, 40).contains("Command log"));
        assert!(!screen(&mut app, 100, 20).contains("Command log"));
        app.toggle_command_log();
        assert!(!screen(&mut app, 100, 40).contains("Command log"));
    }

    #[test]
    fn test_clicking_a_row_selects_it() {
        let mut app = App::test_new();
        app.branch_list = ["trunk", "one", "two"]
            .map(|name| crate::types::Branch {
                name: name.into(),
                url: String::new(),
                is_current: false,
            })
            .into();
        let screen = screen(&mut app, 100, 40);
        let row = screen
            .lines()
            .position(|line| line.contains("two"))
            .unwrap();
        app.click(ratatui::layout::Position::new(5, row as u16));
        assert_eq!(app.active_window, ActiveWindow::Branches);
        assert_eq!(app.branch_list_state.selected(), Some(2));
    }

    fn find_fg_for_substring(
        buffer: &ratatui::buffer::Buffer,
        needle: &str,
    ) -> Option<ratatui::style::Color> {
        for y in 0..buffer.area().height {
            let row = (0..buffer.area().width)
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>();
            if let Some(idx) = row.find(needle) {
                return Some(buffer[((idx as u16), y)].fg);
            }
        }
        None
    }

    #[test]
    fn test_marked_files_and_parents_are_colored() {
        let backend = TestBackend::new(120, 40);
        let mut terminal = Terminal::new(backend).unwrap();
        let mut app = App::test_new();

        app.visible_items = vec![
            FileTreeNode::Dir {
                path: "src/".to_string(),
                name: "src".to_string(),
                depth: 0,
                collapsed: false,
            },
            FileTreeNode::Dir {
                path: "src/lib/".to_string(),
                name: "lib".to_string(),
                depth: 1,
                collapsed: false,
            },
            FileTreeNode::File {
                status: "M".to_string(),
                path: "src/lib/main.rs".to_string(),
                name: "main.rs".to_string(),
                depth: 2,
            },
        ];
        app.selected_files.insert("src/lib/main.rs".to_string());

        terminal.draw(|f| ui(f, &mut app)).unwrap();
        let buffer = terminal.backend().buffer().clone();

        assert_eq!(find_fg_for_substring(&buffer, "src/"), Some(Color::Yellow));
        assert_eq!(find_fg_for_substring(&buffer, "lib/"), Some(Color::Yellow));
        assert_eq!(
            find_fg_for_substring(&buffer, "main.rs"),
            Some(Color::Yellow)
        );
    }
}
