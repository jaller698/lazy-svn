//! An editable text with a cursor, for the fields of the commit window.

use ratatui::text::Span;
use std::ops::Range;

/// How many steps can be undone.
const MAX_UNDO: usize = 200;

pub struct TextInput {
    text: String,
    /// A byte offset in `text`, always at a character boundary.
    cursor: usize,
    /// The width that lines wrap at, set when the text is drawn.
    pub width: usize,
    /// The first visible row, kept up to date when the text is drawn.
    pub scroll: usize,
    undo: Vec<(String, usize)>,
    redo: Vec<(String, usize)>,
    /// Whether the last edit was typing, which is undone word by word.
    is_typing: bool,
}

impl Default for TextInput {
    fn default() -> TextInput {
        TextInput {
            text: String::new(),
            cursor: 0,
            width: usize::MAX,
            scroll: 0,
            undo: Vec::new(),
            redo: Vec::new(),
            is_typing: false,
        }
    }
}

/// A character of a word, for moving and deleting word by word.
fn in_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// How many columns `text` takes up on the screen. Tabs are drawn as a space.
fn columns(text: &str) -> usize {
    Span::raw(text.replace('\t', " ")).width()
}

impl TextInput {
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// Replace everything, and put the cursor at the end. This can be undone.
    pub fn set(&mut self, text: impl Into<String>) {
        self.remember();
        self.text = text.into();
        self.cursor = self.text.len();
    }

    pub fn insert(&mut self, text: &str) {
        let is_typing = text.chars().count() == 1 && !text.contains(char::is_whitespace);
        if !(is_typing && self.is_typing) {
            self.remember();
        }
        self.redo.clear();
        self.text.insert_str(self.cursor, text);
        self.cursor += text.len();
        self.is_typing = is_typing;
    }

    /// Store the current state, to come back to with undo.
    fn remember(&mut self) {
        if self.undo.len() == MAX_UNDO {
            self.undo.remove(0);
        }
        self.undo.push((self.text.clone(), self.cursor));
        self.redo.clear();
        self.is_typing = false;
    }

    pub fn undo(&mut self) {
        if let Some((text, cursor)) = self.undo.pop() {
            self.redo.push((self.text.clone(), self.cursor));
            (self.text, self.cursor) = (text, cursor);
        }
        self.is_typing = false;
    }

    pub fn redo(&mut self) {
        if let Some((text, cursor)) = self.redo.pop() {
            self.undo.push((self.text.clone(), self.cursor));
            (self.text, self.cursor) = (text, cursor);
        }
        self.is_typing = false;
    }

    fn delete(&mut self, range: Range<usize>) {
        if !range.is_empty() {
            self.remember();
            self.cursor = range.start;
            self.text.replace_range(range, "");
        }
    }

    pub fn delete_left(&mut self) {
        self.delete(self.left()..self.cursor);
    }

    pub fn delete_right(&mut self) {
        self.delete(self.cursor..self.right());
    }

    pub fn delete_word_left(&mut self) {
        self.delete(self.word_left()..self.cursor);
    }

    pub fn delete_word_right(&mut self) {
        self.delete(self.cursor..self.word_right());
    }

    /// Delete to the start of the line, or join it with the one above.
    pub fn delete_to_line_start(&mut self) {
        if self.cursor == self.line_start() {
            self.delete_left();
        } else {
            self.delete(self.line_start()..self.cursor);
        }
    }

    /// Delete to the end of the line, or join it with the one below.
    pub fn delete_to_line_end(&mut self) {
        if self.cursor == self.line_end() {
            self.delete_right();
        } else {
            self.delete(self.cursor..self.line_end());
        }
    }

    fn left(&self) -> usize {
        let before = self.text[..self.cursor].char_indices();
        before.last().map_or(0, |(i, _)| i)
    }

    fn right(&self) -> usize {
        let next = self.text[self.cursor..].chars().next();
        self.cursor + next.map_or(0, char::len_utf8)
    }

    fn word_left(&self) -> usize {
        let before = &self.text[..self.cursor];
        let word_end = before.trim_end_matches(|c| !in_word(c));
        word_end.trim_end_matches(in_word).len()
    }

    fn word_right(&self) -> usize {
        let after = &self.text[self.cursor..];
        let word = after.trim_start_matches(|c| !in_word(c));
        self.text.len() - word.trim_start_matches(in_word).len()
    }

    fn line_start(&self) -> usize {
        self.text[..self.cursor].rfind('\n').map_or(0, |i| i + 1)
    }

    fn line_end(&self) -> usize {
        let rest = &self.text[self.cursor..];
        self.cursor + rest.find('\n').unwrap_or(rest.len())
    }

    fn move_to(&mut self, cursor: usize) {
        self.cursor = cursor;
        self.is_typing = false;
    }

    pub fn move_left(&mut self) {
        self.move_to(self.left());
    }

    pub fn move_right(&mut self) {
        self.move_to(self.right());
    }

    pub fn move_word_left(&mut self) {
        self.move_to(self.word_left());
    }

    pub fn move_word_right(&mut self) {
        self.move_to(self.word_right());
    }

    pub fn move_to_line_start(&mut self) {
        self.move_to(self.line_start());
    }

    pub fn move_to_line_end(&mut self) {
        self.move_to(self.line_end());
    }

    pub fn move_to_start(&mut self) {
        self.move_to(0);
    }

    pub fn move_to_end(&mut self) {
        self.move_to(self.text.len());
    }

    /// Move up one row on the screen, or to the start from the first row.
    pub fn move_up(&mut self) {
        let (row, column) = self.cursor_position();
        match row.checked_sub(1) {
            Some(above) => self.move_to_row(above, column),
            None => self.move_to_start(),
        }
    }

    /// Move down one row on the screen, or to the end from the last row.
    pub fn move_down(&mut self) {
        let (row, column) = self.cursor_position();
        if row + 1 < self.rows().len() {
            self.move_to_row(row + 1, column);
        } else {
            self.move_to_end();
        }
    }

    fn move_to_row(&mut self, row: usize, column: usize) {
        let rows = self.rows();
        let range = rows[row].clone();
        let text = &self.text[range.clone()];
        let offset = text
            .char_indices()
            .map(|(i, _)| i)
            .find(|&i| columns(&text[..i]) >= column)
            .unwrap_or(text.len());
        // The end of a wrapped row is the start of the next one.
        let is_wrapped = rows.get(row + 1).is_some_and(|r| r.start == range.end);
        if is_wrapped && offset == text.len() {
            let last = text.char_indices().last().map_or(0, |(i, _)| i);
            self.move_to(range.start + last);
        } else {
            self.move_to(range.start + offset);
        }
    }

    /// The text of each row on the screen, as ranges in `text`. Lines wrap
    /// between words if possible. There is always at least one row.
    pub fn rows(&self) -> Vec<Range<usize>> {
        let mut rows = Vec::new();
        let mut line_start = 0;
        for line in self.text.split('\n') {
            let mut start = 0;
            let mut used = 0;
            let mut last_space = None;
            for (i, c) in line.char_indices() {
                let end = i + c.len_utf8();
                let width = columns(&line[i..end]);
                if used + width > self.width && i > start && c != ' ' {
                    let split = last_space.filter(|&s| s > start).unwrap_or(i);
                    rows.push(line_start + start..line_start + split);
                    start = split;
                    used = columns(&line[start..i]);
                    last_space = None;
                }
                used += width;
                if c == ' ' {
                    last_space = Some(end);
                }
            }
            rows.push(line_start + start..line_start + line.len());
            line_start += line.len() + 1;
        }
        rows
    }

    /// The row and column of the cursor on the screen, counted from 0.
    pub fn cursor_position(&self) -> (usize, usize) {
        let rows = self.rows();
        let row = rows.iter().rposition(|r| r.start <= self.cursor);
        let row = row.unwrap_or(0);
        (row, columns(&self.text[rows[row].start..self.cursor]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A text with the cursor at `|`.
    fn input(text: &str) -> TextInput {
        let cursor = text.find('|').unwrap();
        TextInput {
            text: text.replace('|', ""),
            cursor,
            ..TextInput::default()
        }
    }

    fn after(text: &str, edit: impl FnOnce(&mut TextInput)) -> String {
        let mut input = input(text);
        edit(&mut input);
        let mut result = input.text.clone();
        result.insert(input.cursor, '|');
        result
    }

    #[test]
    fn test_insert_and_delete_characters() {
        assert_eq!(after("a|c", |t| t.insert("b")), "ab|c");
        assert_eq!(after("å|", |t| t.insert("æ")), "åæ|");
        assert_eq!(after("aø|b", TextInput::delete_left), "a|b");
        assert_eq!(after("a|øb", TextInput::delete_right), "a|b");
        assert_eq!(after("|a", TextInput::delete_left), "|a");
        assert_eq!(after("a|", TextInput::delete_right), "a|");
    }

    #[test]
    fn test_move_by_character() {
        assert_eq!(after("aø|", TextInput::move_left), "a|ø");
        assert_eq!(after("a|ø", TextInput::move_right), "aø|");
        assert_eq!(after("|a", TextInput::move_left), "|a");
        assert_eq!(after("a|", TextInput::move_right), "a|");
    }

    #[test]
    fn test_words() {
        assert_eq!(
            after("fix the bug|", TextInput::move_word_left),
            "fix the |bug"
        );
        assert_eq!(after("fix, |the", TextInput::move_word_left), "|fix, the");
        assert_eq!(
            after("fix| the bug", TextInput::move_word_right),
            "fix the| bug"
        );
        assert_eq!(
            after("fix the |bug", TextInput::delete_word_left),
            "fix |bug"
        );
        assert_eq!(
            after("fix| the bug", TextInput::delete_word_right),
            "fix| bug"
        );
        assert_eq!(after("|", TextInput::delete_word_left), "|");
        assert_eq!(after("|", TextInput::delete_word_right), "|");
    }

    #[test]
    fn test_lines() {
        assert_eq!(after("ab\ncd|e", TextInput::move_to_line_start), "ab\n|cde");
        assert_eq!(after("a|b\ncd", TextInput::move_to_line_end), "ab|\ncd");
        assert_eq!(after("ab\ncd|e", TextInput::delete_to_line_start), "ab\n|e");
        assert_eq!(after("ab\n|cd", TextInput::delete_to_line_start), "ab|cd");
        assert_eq!(after("a|b\ncd", TextInput::delete_to_line_end), "a|\ncd");
        assert_eq!(after("ab|\ncd", TextInput::delete_to_line_end), "ab|cd");
    }

    #[test]
    fn test_up_and_down_keep_the_column() {
        assert_eq!(after("abc\nde|", TextInput::move_up), "ab|c\nde");
        assert_eq!(
            after("ab\nlong line|", TextInput::move_up),
            "ab|\nlong line"
        );
        assert_eq!(after("a|bc\nde", TextInput::move_down), "abc\nd|e");
        assert_eq!(after("ab|c", TextInput::move_up), "|abc");
        assert_eq!(after("a|bc", TextInput::move_down), "abc|");
    }

    fn wrapped(text: &str, width: usize) -> Vec<String> {
        let mut input = TextInput::default();
        input.set(text);
        input.width = width;
        let rows = input.rows().into_iter();
        rows.map(|r| input.text[r].to_string()).collect()
    }

    #[test]
    fn test_wraps_between_words() {
        assert_eq!(wrapped("", 5), [""]);
        assert_eq!(wrapped("one two three", 8), ["one two ", "three"]);
        assert_eq!(wrapped("a\n\nb", 8), ["a", "", "b"]);
        assert_eq!(wrapped("abcdefgh", 3), ["abc", "def", "gh"]);
        // These characters take two columns each.
        assert_eq!(wrapped("日本語", 4), ["日本", "語"]);
    }

    #[test]
    fn test_moves_by_row_in_a_wrapped_line() {
        let mut input = input("one two three|");
        input.width = 8;
        assert_eq!(input.cursor_position(), (1, 5));
        input.move_up();
        assert_eq!(input.cursor_position(), (0, 5));
        input.move_down();
        assert_eq!(input.cursor_position(), (1, 5));
    }

    #[test]
    fn test_undo_goes_word_by_word() {
        let mut input = TextInput::default();
        for c in "fix bug".chars() {
            input.insert(&c.to_string());
        }
        input.undo();
        assert_eq!(input.text(), "fix ");
        input.undo();
        assert_eq!(input.text(), "fix");
        input.redo();
        input.redo();
        assert_eq!(input.text(), "fix bug");
        input.delete_to_line_start();
        input.undo();
        assert_eq!(input.text(), "fix bug");
        for _ in 0..5 {
            input.undo();
        }
        assert_eq!(input.text(), "");
    }
}
