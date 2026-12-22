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
        "delete",
        &app.delete_targets,
        Color::Red,
    );
}

pub fn confirm_revert(f: &mut Frame, app: &App) {
    confirm_paths(
        f,
        " Confirm Discard ",
        "discard the changes in",
        &app.revert_targets,
        Color::Yellow,
    );
}

/// Ask whether to run `action` on `paths`.
fn confirm_paths(f: &mut Frame, title: &str, action: &str, paths: &[String], color: Color) {
    let area = centered_rect(55, 40, f.area());
    f.render_widget(Clear, area);

    let mut lines: Vec<Line> = vec![
        Line::from(Span::styled(
            format!("About to {} {} item(s):", action, paths.len()),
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

pub fn commit(f: &mut Frame, app: &App) {
    let area = centered_rect(65, 55, f.area());
    f.render_widget(Clear, area);

    let selected_count = app.selected_files.len();
    let scope_hint = if selected_count == 0 {
        format!("Committing all {} changed file(s)", app.file_list.len())
    } else {
        format!("Committing {} selected file(s)", selected_count)
    };

    // Styles for active vs inactive field labels.
    let active_label = Style::default()
        .fg(Color::Yellow)
        .add_modifier(Modifier::BOLD);
    let inactive_label = Style::default().fg(Color::DarkGray);
    let value_style = Style::default().fg(Color::White);
    let hint_style = Style::default().fg(Color::DarkGray);
    let warn_style = Style::default().fg(Color::Red);

    // Helper: cursor suffix shown only when a field is active.
    let cur = |field: &CommitField| -> &str {
        if *field == app.commit_active_field {
            "_"
        } else {
            ""
        }
    };

    // ── Message field ───────────────────────────────────────────────
    let msg_label_style = if app.commit_active_field == CommitField::Message {
        active_label
    } else {
        inactive_label
    };
    let is_msg_active = app.commit_active_field == CommitField::Message;
    let mut msg_lines: Vec<Line> = vec![Line::from(Span::styled("Message:", msg_label_style))];
    if app.commit_message.trim().is_empty() {
        msg_lines.push(Line::from(vec![
            Span::styled(if is_msg_active { "_" } else { "" }, value_style),
            Span::styled("  (required)", warn_style),
        ]));
    } else {
        // Determine cursor position (line, col) for rendering.
        let (cursor_line, cursor_col) = app.commit_cursor_line_col();
        let raw_lines: Vec<&str> = app.commit_message.split('\n').collect();
        for (i, raw) in raw_lines.iter().enumerate() {
            if is_msg_active && i == cursor_line {
                // Split this line into before-cursor, cursor-char/marker, after-cursor.
                let mut chars = raw.chars();
                let before: String = chars.by_ref().take(cursor_col).collect();
                // The remaining iterator starts at the cursor position.
                let cursor_char = match chars.next() {
                    Some(c) => c.to_string(),
                    // Cursor is at end of line – show a block marker.
                    None => "_".to_string(),
                };
                let after_cursor: String = chars.collect();
                msg_lines.push(Line::from(vec![
                    Span::styled(before, value_style),
                    Span::styled(
                        cursor_char,
                        Style::default().fg(Color::Black).bg(Color::White),
                    ),
                    Span::styled(after_cursor, value_style),
                ]));
            } else {
                msg_lines.push(Line::from(Span::styled(*raw, value_style)));
            }
        }
    }

    // ── Username field ──────────────────────────────────────────────
    let user_label_style = if app.commit_active_field == CommitField::Username {
        active_label
    } else {
        inactive_label
    };
    let user_line = Line::from(vec![
        Span::styled("Username (optional): ", user_label_style),
        Span::styled(app.commit_username.clone(), value_style),
        Span::styled(cur(&CommitField::Username), value_style),
    ]);

    // ── Password field ──────────────────────────────────────────────
    let pass_label_style = if app.commit_active_field == CommitField::Password {
        active_label
    } else {
        inactive_label
    };
    let masked = "*".repeat(app.commit_password.len());
    let pass_line = Line::from(vec![
        Span::styled("Password (optional): ", pass_label_style),
        Span::styled(masked, value_style),
        Span::styled(cur(&CommitField::Password), value_style),
    ]);

    // ── Assemble all lines ──────────────────────────────────────────
    let mut popup_lines: Vec<Line> = vec![
        Line::from(Span::styled(scope_hint, Style::default().fg(Color::Cyan))),
        Line::from(""),
    ];
    popup_lines.extend(msg_lines);
    popup_lines.push(Line::from(""));
    popup_lines.push(user_line);
    popup_lines.push(pass_line);
    popup_lines.push(Line::from(""));
    popup_lines.push(Line::from(Span::styled(
        "[Ctrl+S] commit  [Tab] next field  [Esc] cancel",
        hint_style,
    )));

    let popup = Paragraph::new(popup_lines)
        .block(
            Block::default()
                .title(" Commit ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::Yellow)),
        )
        .wrap(Wrap { trim: false });

    f.render_widget(popup, area);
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
