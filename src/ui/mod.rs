//! Drawing: `ui` lays out the panels and puts the open popup on top.

mod panels;
mod popups;

use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout},
};

use crate::app::App;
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
    panels::diff(f, app, chunks[1]);

    match app.active_window {
        ActiveWindow::Commit => popups::commit(f, app),
        ActiveWindow::ConfirmDelete => popups::confirm_delete(f, app),
        ActiveWindow::ConfirmRevert => popups::confirm_revert(f, app),
        ActiveWindow::ConfirmIgnore => popups::confirm_ignore(f, app),
        ActiveWindow::ConfirmRevertHunk => popups::confirm_revert_hunk(f, app),
        ActiveWindow::ConfirmSwitch => popups::confirm_switch(f, app),
        ActiveWindow::Help => popups::help(f),
        _ => {}
    }

    // Last, so that a popup never hides an error.
    panels::status_bar(f, app, status_bar);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use crate::types::{FileTreeNode, KEYBINDINGS};
    use ratatui::{Terminal, backend::TestBackend, style::Color};

    /// Render the UI with the help window open and collect every cell's symbol into
    /// a single string.  We then verify that every key listed in `KEYBINDINGS` appears
    /// somewhere in that rendered text.  Adding a new entry to `KEYBINDINGS` is
    /// sufficient to make the test cover it automatically.
    #[test]
    fn test_help_window_shows_all_keybindings() {
        let backend = TestBackend::new(120, 40);
        let mut terminal = Terminal::new(backend).unwrap();
        let mut app = App::test_new();
        app.open_help();

        terminal.draw(|f| ui(f, &mut app)).unwrap();

        let buffer = terminal.backend().buffer().clone();
        // Join all cell symbols row-by-row so that multi-character keys like "Tab"
        // or "Enter" are preserved as contiguous substrings.
        let content: String = (0..buffer.area().height)
            .map(|y| {
                (0..buffer.area().width)
                    .map(|x| buffer[(x, y)].symbol().to_string())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");

        for kb in KEYBINDINGS {
            assert!(
                content.contains(kb.key),
                "Help window is missing keybinding: '{}' (description: '{}')",
                kb.key,
                kb.description
            );
        }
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
