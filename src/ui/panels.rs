//! The panels, and the lines at the bottom of the screen.

use std::time::{SystemTime, UNIX_EPOCH};

use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, List, ListItem, Paragraph, Wrap},
};

use crate::app::{App, DiffSource, Search};
use crate::keys::{Action, Binding, hints, is_general, key_for};
use crate::types::{ActiveWindow, FileTreeNode};

fn panel_block(title: &str, border_color: Color) -> Block<'_> {
    Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(border_color))
}

/// The color that shows which panel is in focus.
fn border_color(app: &App, window: ActiveWindow) -> Color {
    if app.focused_panel() == window {
        Color::Yellow
    } else {
        Color::Gray
    }
}

/// Style of the lines in the diff that match the search.
fn match_style() -> Style {
    Style::default().bg(Color::Rgb(90, 75, 0))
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
                        "C" => Style::default()
                            .fg(Color::LightRed)
                            .add_modifier(Modifier::BOLD),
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

    let title = match app.selected_files.len() {
        0 => " 1: Files ".to_string(),
        marked => format!(" 1: Files ({marked} marked) "),
    };
    let list = List::new(items)
        .block(panel_block(
            &title,
            border_color(app, ActiveWindow::ChangedFiles),
        ))
        .highlight_style(highlight_style())
        .highlight_symbol(">> ");

    f.render_stateful_widget(list, area, &mut app.file_list_state);
}

pub fn branches(f: &mut Frame, app: &mut App, area: Rect) {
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
            " 2: Branches ",
            border_color(app, ActiveWindow::Branches),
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

    let shows_files = app.shows_revision_files();
    let window = if shows_files {
        ActiveWindow::RevisionFiles
    } else {
        ActiveWindow::Revisions
    };

    let (rev_items, rev_title): (Vec<ListItem>, String) = if shows_files {
        (
            app.revision_files
                .iter()
                .map(|f| ListItem::new(format!("{} {}", f.status, f.path)))
                .collect(),
            " 3: Files in the revision (Esc: back) ".to_string(),
        )
    } else {
        (
            app.revision_list
                .iter()
                .map(|rev| {
                    let rev_num: Option<u64> = rev.revision.trim_start_matches('r').parse().ok();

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

                    let label = if rev.outside.is_some() {
                        format!("{label} [outside this folder]")
                    } else {
                        label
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
            match (&app.history, &app.log_from, app.newer_revisions()) {
                (Some(history), _, _) => {
                    format!(" 3: History of {} (Esc: all) ", history.target().name())
                }
                (None, Some(from), _) => format!(" 3: Revisions from r{from} (Esc: newest) "),
                (None, None, 0) => " 3: Revisions ".to_string(),
                (None, None, newer) => format!(" 3: Revisions ({newer} newer) "),
            },
        )
    };

    let rev_list = List::new(rev_items)
        .block(panel_block(&rev_title, border_color(app, window)))
        .highlight_style(highlight_style())
        .highlight_symbol(">> ");

    if shows_files {
        f.render_stateful_widget(rev_list, area, &mut app.revision_file_list_state);
    } else {
        f.render_stateful_widget(rev_list, area, &mut app.revision_list_state);
    }
}

pub fn diff(f: &mut Frame, app: &App, area: Rect) {
    let title = match &app.diff_source {
        DiffSource::Nothing => " 4: Diff ".to_string(),
        DiffSource::File(path) => format!(" 4: Diff of {path} "),
        DiffSource::Revision(revision) => format!(" 4: Diff of r{revision} "),
        DiffSource::RevisionFile { revision, target } => {
            format!(" 4: Diff of {} in r{revision} ", target.name())
        }
        DiffSource::Blame { target, revision } => match revision {
            Some(revision) => format!(" 4: Blame of {} in r{revision} ", target.name()),
            None => format!(" 4: Blame of {} ", target.name()),
        },
    };

    // Only what fits, so that a huge diff doesn't slow down drawing.
    let start = app.diff_scroll.min(app.current_diff.len());
    let end = (start + area.height as usize).min(app.current_diff.len());
    let mut lines = app.current_diff[start..end].to_vec();
    if app.focused_panel() == ActiveWindow::Diff {
        if let Some(search) = app.active_search() {
            for line in &mut lines {
                if search.matches(&line.to_string()) {
                    *line = std::mem::take(line).patch_style(match_style());
                }
            }
        }
        // Point out the hunk that would be discarded, or the line to look up.
        let pointed_out = match app.current_diff_file() {
            Some(_) => app.current_hunk().map(|(_, line)| line),
            None => app.blamed_line(),
        };
        let row = pointed_out.and_then(|line| line.checked_sub(start));
        if let Some(line) = row.and_then(|row| lines.get_mut(row)) {
            *line = std::mem::take(line).patch_style(highlight_style());
        }
    }
    let diff_paragraph = Paragraph::new(lines)
        .block(panel_block(&title, border_color(app, ActiveWindow::Diff)))
        .wrap(Wrap { trim: false });

    f.render_widget(diff_paragraph, area);
}

/// Without the borders, as in lazygit.
const COMMAND_LOG_LINES: u16 = 8;
/// The command log is hidden rather than make the diff smaller than this.
const MIN_DIFF_HEIGHT: u16 = 15;

pub fn fits_command_log(area: Rect) -> bool {
    area.height >= MIN_DIFF_HEIGHT + COMMAND_LOG_LINES + 2
}

/// Reserve room below the diff for the command log, if it is on and fits.
/// Returns the diff, then the log.
pub fn split_off_command_log(app: &App, area: Rect) -> (Rect, Rect) {
    let height = if app.show_command_log && fits_command_log(area) {
        COMMAND_LOG_LINES + 2
    } else {
        0
    };
    let [diff, log] =
        Layout::vertical([Constraint::Min(0), Constraint::Length(height)]).areas(area);
    (diff, log)
}

/// The latest SVN commands that changed something or failed.
pub fn command_log(f: &mut Frame, app: &App, area: Rect) {
    if area.is_empty() {
        return;
    }
    let mut lines = Vec::new();
    for command in app.svn.command_log().latest(COMMAND_LOG_LINES as usize) {
        lines.push(Line::from(command.text));
        if let Some(error) = command.error {
            lines.push(Line::styled(
                format!("  {error}"),
                Style::default().fg(Color::Red),
            ));
        }
    }
    let skip = lines.len().saturating_sub(COMMAND_LOG_LINES as usize);
    let lines = if lines.is_empty() {
        let hint = "SVN commands that change something or fail show up here. Press @ to hide this.";
        vec![Line::styled(hint, Style::default().fg(Color::DarkGray))]
    } else {
        lines.split_off(skip)
    };
    f.render_widget(
        Paragraph::new(lines).block(panel_block(" Command log ", Color::Gray)),
        area,
    );
}

/// The most lines an error may take up at the bottom of the screen.
const MAX_NOTICE_LINES: u16 = 6;

/// Reserve room at the bottom for the key hints and, if there is one, the
/// notice. Returns the rest of the screen, then the bar.
pub fn split_off_status_bar(app: &App, area: Rect) -> (Rect, Rect) {
    let notice = app.notice.as_ref().map_or(0, |notice| {
        let width = area.width.max(1) as usize;
        let lines: usize = notice
            .text
            .lines()
            .map(|line| Line::from(line).width().div_ceil(width).max(1))
            .sum();
        (lines as u16).clamp(1, MAX_NOTICE_LINES)
    });
    let [main, bar] =
        Layout::vertical([Constraint::Min(0), Constraint::Length(notice + 1)]).areas(area);
    (main, bar)
}

/// Cargo fills in the version from `Cargo.toml` when it builds the program.
const VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"));

/// The outcome of the last action, above what is going on and the key hints.
/// The version is in the corner.
pub fn status_bar(f: &mut Frame, app: &App, area: Rect) {
    let [notice_area, line_area] =
        Layout::vertical([Constraint::Min(0), Constraint::Length(1)]).areas(area);
    f.render_widget(Clear, area);
    if let Some(notice) = &app.notice {
        let color = if notice.is_error {
            Color::Red
        } else {
            Color::Green
        };
        f.render_widget(
            Paragraph::new(notice.text.as_str())
                .style(Style::default().fg(color))
                .wrap(Wrap { trim: false }),
            notice_area,
        );
    }
    let [keys_area, version_area] = Layout::horizontal([
        Constraint::Min(0),
        Constraint::Length(VERSION.len() as u16 + 1),
    ])
    .areas(line_area);
    let keys = bottom_line(app, keys_area.width as usize);
    // The keys matter more when there is no room for both.
    if keys.width() > keys_area.width as usize {
        f.render_widget(keys, line_area);
        return;
    }
    f.render_widget(keys, keys_area);
    let version = Line::styled(VERSION, Style::default().fg(Color::DarkGray));
    f.render_widget(version.right_aligned(), version_area);
}

const CONFLICT_HINTS: [(&str, Action); 2] = [
    ("Edit the conflict", Action::EditFile),
    ("Mark as resolved", Action::MarkResolved),
];
const BLAME_HINTS: [(&str, Action); 2] = [
    ("Go to the revision", Action::GoToBlamedRevision),
    ("History of the file", Action::FileHistory),
];

fn bottom_line(app: &App, width: usize) -> Line<'static> {
    let mut spans = Vec::new();
    if let Some(label) = app.jobs.busy_label() {
        let text = format!("{} {label}…  ", spinner());
        spans.push(Span::styled(text, Style::default().fg(Color::Cyan)));
    }
    if let Some(number) = &app.revision_prompt {
        spans.push(Span::styled(
            format!("Go to revision: {number}▏ Go: Enter | Cancel: Esc"),
            Style::default().fg(Color::Yellow),
        ));
        return Line::from(spans);
    }
    if let Some(search) = app.active_search() {
        spans.push(Span::styled(
            search_status(app, search),
            Style::default().fg(Color::Yellow),
        ));
        return Line::from(spans);
    }

    // Leave out panel keys that don't fit, but always show the general ones.
    let used: usize = spans.iter().map(Span::width).sum();
    let mut room = width.saturating_sub(used);
    let text = |b: &Binding| format!("{}: {}", b.hint, b.first_key_label());
    let window = app.focused_panel();
    let (general, panel): (Vec<_>, Vec<_>) = hints(&window).partition(|b| is_general(b.action));
    let general: Vec<String> = general.into_iter().map(text).collect();
    room = room.saturating_sub(general.join(" | ").len());
    let mut shown = Vec::new();
    // What to do about a conflict or in blame goes first.
    let is_blame = window == ActiveWindow::Diff && app.blamed_line().is_some();
    let special: &[(&str, Action)] = if is_blame {
        &BLAME_HINTS
    } else if !app.conflicts_in_focus().is_empty() {
        &CONFLICT_HINTS
    } else {
        &[]
    };
    for (hint, action) in special {
        let key = key_for(&window, *action).unwrap_or_default();
        let hint = format!("{hint}: {key}");
        room = room.saturating_sub(hint.len() + 3);
        shown.push(hint);
    }
    // The other keys of the Diff panel are about diffs.
    let panel = if is_blame { Vec::new() } else { panel };
    for hint in panel.into_iter().map(text) {
        let Some(rest) = room.checked_sub(hint.len() + 3) else {
            break;
        };
        room = rest;
        shown.push(hint);
    }
    shown.extend(general);
    spans.push(Span::styled(
        shown.join(" | "),
        Style::default().fg(Color::Blue),
    ));
    Line::from(spans)
}

fn search_status(app: &App, search: &Search) -> String {
    let matches = app.search_matches();
    let position = matches.iter().position(|&row| row == app.current_row());
    let count = match (position, matches.len()) {
        _ if search.text.is_empty() => "type to search".to_string(),
        (_, 0) => "no matches".to_string(),
        (Some(i), n) => format!("match {} of {n}", i + 1),
        (None, n) => format!("{n} matches"),
    };
    if search.is_typing {
        format!("/{}▏ {count} | Go: Enter | Cancel: Esc", search.text)
    } else {
        format!(
            "/{}  {count} | Next: n | Previous: N | Done: Esc",
            search.text
        )
    }
}

fn spinner() -> char {
    const FRAMES: [char; 8] = ['⣾', '⣽', '⣻', '⢿', '⡿', '⣟', '⣯', '⣷'];
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_millis());
    FRAMES[(millis / 100) as usize % FRAMES.len()]
}
