//! Popups drawn on top of the panels.

use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph, Wrap},
};

use crate::app::App;
use crate::keys::help_sections;
use crate::text::TextInput;
use crate::types::CommitField;

/// How many paths a confirmation popup lists before it says "and N more".
const MAX_LISTED_PATHS: usize = 8;

/// Returns a centred rectangle of the given percentage size inside `r`.
fn centered_rect(percent_x: u16, percent_y: u16, r: Rect) -> Rect {
    let popup_layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(r);

    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(popup_layout[1])[1]
}

fn popup_block(title: &str, border_color: Color) -> Block<'_> {
    Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(border_color))
}

fn hint_style() -> Style {
    Style::default().fg(Color::DarkGray)
}

fn confirm_hint() -> Line<'static> {
    Line::from(Span::styled(
        "[y / Enter] confirm  [n / Esc] cancel",
        hint_style(),
    ))
}

pub fn confirm_delete(f: &mut Frame, app: &App) {
    confirm_paths(
        f,
        " Confirm Delete ",
        &format!("About to delete {} item(s):", app.delete_targets.len()),
        &app.delete_targets,
        Color::Red,
    );
}

pub fn confirm_revert(f: &mut Frame, app: &App) {
    confirm_paths(
        f,
        " Confirm Discard ",
        &format!(
            "About to discard the changes in {} item(s):",
            app.revert_targets.len()
        ),
        &app.revert_targets,
        Color::Yellow,
    );
}

pub fn confirm_resolve(f: &mut Frame, app: &App) {
    confirm_paths(
        f,
        " Confirm Resolve ",
        "There are still conflict markers (<<<<<<<). Mark as resolved anyway?",
        &app.resolve_targets,
        Color::Yellow,
    );
}

pub fn confirm_clean_up(f: &mut Frame) {
    let area = centered_rect(55, 40, f.area());
    f.render_widget(Clear, area);
    let lines = vec![
        Line::from(Span::styled(
            "Clean up the working copy?",
            Style::default().fg(Color::Yellow),
        )),
        Line::from(""),
        Line::from(
            "This runs svn cleanup, which removes the locks that an interrupted SVN command \
             left behind. Your changes stay.",
        ),
        Line::from(""),
        Line::from("Only do this when no other SVN program is using this working copy."),
        Line::from(""),
        confirm_hint(),
    ];
    let popup = Paragraph::new(lines)
        .block(popup_block(" Confirm Clean Up ", Color::Yellow))
        .wrap(Wrap { trim: false });
    f.render_widget(popup, area);
}

/// Ask `question` about `paths`.
fn confirm_paths(f: &mut Frame, title: &str, question: &str, paths: &[String], color: Color) {
    let area = centered_rect(55, 40, f.area());
    f.render_widget(Clear, area);

    let mut lines: Vec<Line> = vec![
        Line::from(Span::styled(
            question.to_string(),
            Style::default().fg(color),
        )),
        Line::from(""),
    ];
    for path in paths.iter().take(MAX_LISTED_PATHS) {
        lines.push(Line::from(Span::styled(
            format!("  {}", path),
            Style::default().fg(Color::White),
        )));
    }
    if paths.len() > MAX_LISTED_PATHS {
        lines.push(Line::from(Span::styled(
            format!("  … and {} more", paths.len() - MAX_LISTED_PATHS),
            hint_style(),
        )));
    }
    lines.push(Line::from(""));
    lines.push(confirm_hint());

    let popup = Paragraph::new(lines)
        .block(popup_block(title, color))
        .wrap(Wrap { trim: false });
    f.render_widget(popup, area);
}

pub fn confirm_ignore(f: &mut Frame, app: &App) {
    let area = centered_rect(55, 25, f.area());
    f.render_widget(Clear, area);

    let file_name = app.ignore_target.as_deref().unwrap_or("<unknown>");
    let lines: Vec<Line> = vec![
        Line::from(Span::styled(
            "Add to ignore list?",
            Style::default().fg(Color::Yellow),
        )),
        Line::from(""),
        Line::from(Span::styled(
            format!("  {}", file_name),
            Style::default().fg(Color::White),
        )),
        Line::from(""),
        confirm_hint(),
    ];

    let popup = Paragraph::new(lines)
        .block(popup_block(" Confirm Ignore ", Color::Yellow))
        .wrap(Wrap { trim: false });
    f.render_widget(popup, area);
}

/// The most diff lines the hunk popup shows.
const MAX_HUNK_LINES: usize = 12;

pub fn confirm_revert_hunk(f: &mut Frame, app: &App) {
    let Some(target) = &app.hunk_target else {
        return;
    };
    let area = centered_rect(70, 70, f.area());
    f.render_widget(Clear, area);

    let mut lines = vec![
        Line::from(Span::styled(
            format!("Discard this hunk in {}?", target.path),
            Style::default().fg(Color::Yellow),
        )),
        // Above the hunk, so that long lines can't push it out of view.
        confirm_hint(),
        Line::from(""),
    ];
    lines.extend(target.lines.iter().take(MAX_HUNK_LINES).cloned());
    if target.lines.len() > MAX_HUNK_LINES {
        lines.push(Line::from(Span::styled(
            format!("… and {} more lines", target.lines.len() - MAX_HUNK_LINES),
            hint_style(),
        )));
    }

    let popup = Paragraph::new(lines)
        .block(popup_block(" Confirm Discard Hunk ", Color::Yellow))
        .wrap(Wrap { trim: false });
    f.render_widget(popup, area);
}

pub fn confirm_switch(f: &mut Frame, app: &App) {
    let Some(branch) = &app.switch_target else {
        return;
    };
    let area = centered_rect(55, 40, f.area());
    f.render_widget(Clear, area);

    let changed = app.file_list.iter().filter(|f| f.status != "?").count();
    let mut lines = vec![
        Line::from(Span::styled(
            format!("Switch the working copy to {}?", branch.name),
            Style::default().fg(Color::Yellow),
        )),
        Line::from(""),
        Line::from(format!("  {}", branch.url)),
        Line::from(""),
    ];
    if changed > 0 {
        lines.push(Line::from(format!(
            "{changed} uncommitted change(s) will come along and may conflict."
        )));
        lines.push(Line::from(""));
    }
    lines.push(confirm_hint());

    let popup = Paragraph::new(lines)
        .block(popup_block(" Confirm Switch ", Color::Yellow))
        .wrap(Wrap { trim: false });
    f.render_widget(popup, area);
}

/// The most files to list below the commit message.
const MAX_COMMIT_FILES: usize = 6;

pub fn commit(f: &mut Frame, app: &mut App) {
    let area = centered_rect(70, 80, f.area());
    f.render_widget(Clear, area);

    let files = app.files_to_commit();
    let title = if app.selected_files.is_empty() {
        format!(" Commit all {} changed file(s) ", files.len())
    } else {
        format!(" Commit {} marked file(s) ", files.len())
    };
    let block = popup_block(&title, Color::Yellow);
    let inner = block.inner(area);
    f.render_widget(block, area);

    // The files give way first when there is little room.
    let mut files_height = files.len().min(MAX_COMMIT_FILES + 1) as u16 + 1;
    if inner.height < files_height + 9 {
        files_height = 0;
    }
    let [message, username, password, files_area, hints] = Layout::vertical([
        Constraint::Min(3),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(files_height),
        Constraint::Length(1),
    ])
    .areas(inner);

    let active = app.commit.active_field;
    message_field(f, &mut app.commit.message, active, message);
    let name = "Username (optional): ";
    let is_active = active == CommitField::Username;
    line_field(f, name, &app.commit.username, false, is_active, username);
    let name = "Password (optional): ";
    let is_active = active == CommitField::Password;
    line_field(f, name, &app.commit.password, true, is_active, password);

    let mut lines = vec![Line::from("")];
    lines.extend(files.iter().take(MAX_COMMIT_FILES).map(|file| {
        Line::from(vec![
            Span::styled(
                format!(" {} ", file.status),
                Style::default().fg(Color::Cyan),
            ),
            Span::raw(file.path.clone()),
        ])
    }));
    if files.len() > MAX_COMMIT_FILES {
        let more = format!(" … and {} more", files.len() - MAX_COMMIT_FILES);
        lines.push(Line::styled(more, hint_style()));
    }
    f.render_widget(Paragraph::new(lines), files_area);

    let hint = "Commit: Ctrl+S | Open in editor: Ctrl+O | Next field: Tab | Cancel: Esc";
    f.render_widget(
        Paragraph::new(Line::styled(hint, Style::default().fg(Color::Blue))),
        hints,
    );
}

fn field_color(is_active: bool) -> Color {
    if is_active {
        Color::Yellow
    } else {
        Color::DarkGray
    }
}

/// The commit message in a box, scrolled so that the cursor is visible.
fn message_field(f: &mut Frame, input: &mut TextInput, active: CommitField, area: Rect) {
    let is_active = active == CommitField::Message;
    let block = popup_block(" Message ", field_color(is_active));
    let inner = block.inner(area);
    f.render_widget(block, area);

    // One column less, so that the cursor fits after the last character.
    input.width = inner.width.saturating_sub(1).max(1) as usize;
    let height = inner.height.max(1) as usize;
    let (row, column) = input.cursor_position();
    let rows = input.rows();
    let last_start = rows.len().saturating_sub(height);
    input.scroll = input.scroll.clamp((row + 1).saturating_sub(height), row);
    input.scroll = input.scroll.min(last_start);

    let lines: Vec<Line> = rows
        .iter()
        .skip(input.scroll)
        .take(height)
        .map(|range| Line::from(input.text()[range.clone()].replace('\t', " ")))
        .collect();
    f.render_widget(Paragraph::new(lines), inner);
    if is_active {
        // Spaces at the end of a wrapped row can go past the edge.
        let x = (column as u16).min(inner.width.saturating_sub(1));
        f.set_cursor_position((inner.x + x, inner.y + (row - input.scroll) as u16));
    }
}

/// A field of one line, with its name in front.
fn line_field(
    f: &mut Frame,
    name: &str,
    input: &TextInput,
    is_secret: bool,
    is_active: bool,
    area: Rect,
) {
    let [name_area, area] =
        Layout::horizontal([Constraint::Length(name.len() as u16), Constraint::Min(0)]).areas(area);
    let style = Style::default().fg(field_color(is_active));
    f.render_widget(Line::styled(name.to_string(), style), name_area);

    let (text, column) = if is_secret {
        let count = |text: &str| text.chars().count();
        let before = count(&input.text()[..input.cursor()]);
        ("*".repeat(count(input.text())), before)
    } else {
        (input.text().to_string(), input.cursor_position().1)
    };
    // Scroll sideways if the cursor would be outside.
    let scroll = (column as u16 + 1).saturating_sub(area.width);
    f.render_widget(Paragraph::new(text).scroll((0, scroll)), area);
    if is_active {
        f.set_cursor_position((area.x + column as u16 - scroll, area.y));
    }
}

/// All keys, starting with those of the panel in focus.
pub fn help(f: &mut Frame, app: &mut App) {
    let sections = help_sections(&app.focused_panel());
    let keys_width = sections
        .iter()
        .flat_map(|(_, bindings)| bindings.iter())
        .map(|b| b.keys_label().chars().count())
        .max()
        .unwrap_or(0);
    let mut lines: Vec<Line> = Vec::new();
    for (name, bindings) in sections {
        if !lines.is_empty() {
            lines.push(Line::from(""));
        }
        let style = Style::default()
            .fg(Color::Yellow)
            .add_modifier(Modifier::BOLD);
        lines.push(Line::styled(format!(" {name}"), style));
        for binding in bindings {
            lines.push(Line::from(vec![
                Span::styled(
                    format!("  {:keys_width$}  ", binding.keys_label()),
                    Style::default().fg(Color::Cyan),
                ),
                Span::raw(binding.description),
            ]));
        }
    }

    let area = centered_rect(80, 90, f.area());
    let visible = area.height.saturating_sub(2) as usize;
    app.help_scroll = app.help_scroll.min(lines.len().saturating_sub(visible));
    let lines: Vec<Line> = lines.into_iter().skip(app.help_scroll).collect();
    f.render_widget(Clear, area);
    f.render_widget(
        Paragraph::new(lines).block(popup_block(
            " Keys (j/k: scroll | Esc: close) ",
            Color::Yellow,
        )),
        area,
    );
}
