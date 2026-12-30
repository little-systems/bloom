//! Minimal inline text editor shared by the To-Do and Notes widgets.
//!
//! The host owns focus and keyboard routing; the widget only keeps the character buffer and
//! caret position, so the same editor works for single-line task fields and multi-line notes.

/// Which field of a widget is being edited.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextTarget {
    /// New-task row at the bottom of a To-Do widget.
    TodoAdd,
    /// Existing task text (by index in the widget's item list).
    TodoItem(usize),
    /// The body of a Notes widget.
    Notes,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextEdit {
    pub widget_id: String,
    pub target: TextTarget,
    pub chars: Vec<char>,
    /// Caret position measured in characters (`0..=chars.len()`).
    pub cursor: usize,
}

impl TextEdit {
    pub fn new(widget_id: impl Into<String>, target: TextTarget, text: &str) -> Self {
        let chars: Vec<char> = text.chars().collect();
        let cursor = chars.len();
        Self {
            widget_id: widget_id.into(),
            target,
            chars,
            cursor,
        }
    }

    pub fn text(&self) -> String {
        self.chars.iter().collect()
    }

    pub fn set_text(&mut self, text: &str) {
        self.chars = text.chars().collect();
        self.cursor = self.chars.len();
    }

    pub fn insert_char(&mut self, ch: char) {
        if self.chars.len() >= 4000 {
            return;
        }
        if ch == '\r' {
            return;
        }
        let cursor = self.cursor.min(self.chars.len());
        self.chars.insert(cursor, ch);
        self.cursor = cursor + 1;
    }

    pub fn insert_str(&mut self, text: &str) {
        for ch in text.chars() {
            if ch == '\r' {
                continue;
            }
            self.insert_char(if ch == '\t' { ' ' } else { ch });
        }
    }

    pub fn backspace(&mut self) {
        if self.cursor > 0 && self.cursor <= self.chars.len() {
            self.chars.remove(self.cursor - 1);
            self.cursor -= 1;
        }
    }

    pub fn delete(&mut self) {
        if self.cursor < self.chars.len() {
            self.chars.remove(self.cursor);
        }
    }

    pub fn move_left(&mut self) {
        self.cursor = self.cursor.saturating_sub(1);
    }

    pub fn move_right(&mut self) {
        if self.cursor < self.chars.len() {
            self.cursor += 1;
        }
    }

    pub fn home(&mut self) {
        self.cursor = 0;
    }

    pub fn end(&mut self) {
        self.cursor = self.chars.len();
    }

    /// Text before the caret (used to measure the caret x position on single-line fields).
    pub fn before_cursor(&self) -> String {
        self.chars[..self.cursor.min(self.chars.len())]
            .iter()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editing_moves_caret_and_handles_unicode() {
        let mut edit = TextEdit::new("todo-1", TextTarget::TodoAdd, "");
        edit.insert_str("Milk 🥛");
        assert_eq!(edit.text(), "Milk 🥛");
        edit.move_left();
        edit.backspace();
        assert_eq!(edit.text(), "Milk🥛");
        edit.insert_str(" eggs");
        assert_eq!(edit.text(), "Milk eggs🥛");
        edit.home();
        edit.delete();
        assert_eq!(edit.text(), "ilk eggs🥛");
        edit.end();
        edit.insert_char('\n');
        assert_eq!(edit.chars.last(), Some(&'\n'));
    }
}
