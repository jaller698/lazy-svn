//! The four panels that are always on screen.

use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::Line,
    widgets::{Block, Borders, Clear, List, ListItem, Paragraph, Wrap},
};

use crate::app::App;
use crate::types::{ActiveWindow, FileTreeNode};

fn panel_block(title: &str, border_color: Color) -> Block<'_> {
    Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(border_color))
}

/// Style of the row under the cursor in a list panel.
fn highlight_style() -> Style {
    Style::default()
        .bg(Color::Rgb(60, 60, 60))
        .add_modifier(Modifier::BOLD)
}

/// The changed files as a tree, with marked files highlighted.
pub fn files(f: &mut Frame, app: &mut App, area: Rect) {
    let items: Vec<ListItem> = app
        .visible_items
        .iter()
        .map(|node| match node {
            FileTreeNode::Dir {
                path,
                name,
                depth,
                collapsed,
                ..
            } => {
                let indent = "  ".repeat(*depth);
                let icon = if *collapsed { "▶" } else { "▼" };
                let has_marked_child = app
                    .selected_files
                    .iter()
                    .any(|selected_path| selected_path.starts_with(path.as_str()));
                let style = if has_marked_child {
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(Color::LightBlue)
                };
                ListItem::new(format!("{}{} {}/", indent, icon, name)).style(style)
            }
            FileTreeNode::File {
                status,
                name,
                depth,
                path,
            } => {
                let indent = "  ".repeat(*depth);
                let is_marked = app.selected_files.contains(path);
                let selected_marker = if is_marked { "✓" } else { " " };
                let style = if is_marked {
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD)
                } else {
                    match status.as_str() {
                        "M" => Style::default().fg(Color::Blue),
                        "A" => Style::default().fg(Color::Green),
                        "D" => Style::default().fg(Color::Red),
                        _ => Style::default().fg(Color::White),
                    }
                };
                ListItem::new(format!(
                    "{}[{}] {} {}",
                    indent, selected_marker, status, name
                ))
                .style(style)
            }
        })
        .collect();

    let border_color = if app.active_window == ActiveWindow::ChangedFiles
        || app.active_window == ActiveWindow::Commit
        || app.active_window == ActiveWindow::ConfirmDelete
        || app.active_window == ActiveWindow::ConfirmRevert
        || app.active_window == ActiveWindow::ConfirmIgnore
    {
        Color::Yellow
    } else {
        Color::Gray
    };
    let list = List::new(items)
        .block(panel_block(" 1: Files (j/k | Space: select | Enter: fold | a: add | d: delete | r: revert | u: undo | c: commit | i: ignore) ", border_color))
        .highlight_style(highlight_style())
        .highlight_symbol(">> ");

    f.render_stateful_widget(list, area, &mut app.file_list_state);
}

pub fn branches(f: &mut Frame, app: &mut App, area: Rect) {
    let branch_border_color = if app.active_window == ActiveWindow::Branches {
        Color::Yellow
    } else {
        Color::Gray
    };
    let branch_items: Vec<ListItem> = match &app.branch_error {
        Some(error) => vec![ListItem::new(format!(" {error}"))],
        None => app
            .branch_list
            .iter()
            .map(|branch| {
                if branch.is_current {
                    ListItem::new(format!(" {} [working copy]", branch.name))
                        .style(Style::default().fg(Color::Cyan))
                } else {
                    ListItem::new(format!(" {}", branch.name))
                }
            })
            .collect(),
    };
    let branch_list = List::new(branch_items)
        .block(panel_block(
            " 2: Branches (j/k | Enter: switch) ",
            branch_border_color,
        ))
        .highlight_style(highlight_style())
        .highlight_symbol(">> ");
    f.render_stateful_widget(branch_list, area, &mut app.branch_list_state);
}

/// The log or, while browsing one revision, that revision's files.
pub fn revisions(f: &mut Frame, app: &mut App, area: Rect) {
    let wc_rev_num: Option<u64> = app
        .working_copy_revision
        .as_deref()
        .and_then(|r| r.parse().ok());

    let rev_border_color = if app.active_window == ActiveWindow::Revisions
        || app.active_window == ActiveWindow::RevisionFiles
    {
        Color::Yellow
    } else {
        Color::Gray
    };

    let (rev_items, rev_title, use_revision_file_state): (Vec<ListItem>, &str, bool) =
        if app.active_window == ActiveWindow::RevisionFiles {
            (
                app.revision_files
                    .iter()
                    .map(|f| ListItem::new(format!("{} {}", f.status, f.path)))
                    .collect(),
                " 3: Revision Files (j/k: navigate | Enter: open diff | Esc: back) ",
                true,
            )
        } else {
            (
                app.revision_list
                    .iter()
                    .map(|rev| {
                        let rev_num: Option<u64> =
                            rev.revision.trim_start_matches('r').parse().ok();

                        let is_current = rev_num.is_some() && rev_num == wc_rev_num;
                        let is_remote = match (rev_num, wc_rev_num) {
                            (Some(r), Some(wc)) => r > wc,
                            _ => false,
                        };

                        let label = if rev.message.is_empty() {
                            format!("{} | {} | {}", rev.revision, rev.author, rev.date)
                        } else {
                            format!(
                                "{} | {} | {} | {}",
                                rev.revision, rev.author, rev.date, rev.message
                            )
                        };

                        if is_current {
                            ListItem::new(format!("{} [working copy]", label))
                                .style(Style::default().fg(Color::Cyan))
                        } else if is_remote {
                            ListItem::new(format!("{} [remote]", label))
                                .style(Style::default().fg(Color::Yellow))
                        } else {
                            ListItem::new(label)
                        }
                    })
                    .collect(),
                " 3: Revisions (j/k: navigate | Enter: update | f: files) ",
                false,
            )
        };

    let rev_list = List::new(rev_items)
        .block(panel_block(rev_title, rev_border_color))
        .highlight_style(highlight_style())
        .highlight_symbol(">> ");

    if use_revision_file_state {
        f.render_stateful_widget(rev_list, area, &mut app.revision_file_list_state);
    } else {
        f.render_stateful_widget(rev_list, area, &mut app.revision_list_state);
    }
}

pub fn diff(f: &mut Frame, app: &mut App, area: Rect) {
    let diff_style = if app.active_window == ActiveWindow::Diff {
        Color::Yellow
    } else {
        Color::Gray
    };

    // Pass the pre-styled lines from our app state
    // But also ensure the lines are wrapped in a Paragraph with the correct border and scroll offset
    let mut lines = app.current_diff.clone();
    // Point out the hunk that `x` would revert.
    if app.active_window == ActiveWindow::Diff && app.current_diff_file.is_some() {
        if let Some((_, start)) = app.current_hunk() {
            lines[start] = lines[start].clone().patch_style(highlight_style());
        }
    }
    let diff_paragraph = Paragraph::new(lines)
        .block(panel_block(
            " 4: Diff View (j/k: scroll | {/}: hunk | x: revert hunk | o: open in Neovim) ",
            diff_style,
        ))
        .scroll((app.diff_scroll, 0))
        .wrap(Wrap { trim: false });

    f.render_widget(diff_paragraph, area);
}

/// The most lines an error may take up at the bottom of the screen.
const MAX_STATUS_LINES: u16 = 6;

/// Reserve room for the status bar when there is something to say.
/// Returns the rest of the screen, then the bar.
pub fn split_off_status_bar(app: &App, area: Rect) -> (Rect, Rect) {
    let height = app.notice.as_ref().map_or(0, |notice| {
        let width = area.width.max(1) as usize;
        let lines: usize = notice
            .text
            .lines()
            .map(|line| Line::from(line).width().div_ceil(width).max(1))
            .sum();
        (lines as u16).clamp(1, MAX_STATUS_LINES)
    });
    let [main, bar] =
        Layout::vertical([Constraint::Min(0), Constraint::Length(height)]).areas(area);
    (main, bar)
}

/// The outcome of the last action: green if it worked, red if it failed.
pub fn status_bar(f: &mut Frame, app: &App, area: Rect) {
    let Some(notice) = &app.notice else {
        return;
    };
    let color = if notice.is_error {
        Color::Red
    } else {
        Color::Green
    };
    f.render_widget(Clear, area);
    f.render_widget(
        Paragraph::new(notice.text.as_str())
            .style(Style::default().fg(color))
            .wrap(Wrap { trim: false }),
        area,
    );
}
