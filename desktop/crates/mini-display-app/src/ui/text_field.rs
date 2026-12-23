//! A one-line text field's editing, apart from drawing: the text, the
//! caret, select-all, and which characters it takes (the Accounts page's
//! board names: 12 printable ASCII characters, no `,` or `:`, which the
//! config's `Label: folder` list uses). Tested without GPUI.

/// What the field holds while focused.
#[derive(Debug, Clone)]
pub struct TextFieldState {
    text: Vec<char>,
    start: Vec<char>,
    caret: usize,
    all: bool,
    max: usize,
    allowed: fn(char) -> bool,
}

/// A board name's characters: printable ASCII but the config's separators.
pub fn board_name_char(c: char) -> bool {
    // `,` and `:` separate the config's `Name: folder` pairs, and `#` starts
    // a comment there.
    (' '..='~').contains(&c) && c != ',' && c != ':' && c != '#'
}

impl TextFieldState {
    /// Start editing `text` (cut to `max`, unwanted characters dropped),
    /// the caret after it: a click changes a name, it doesn't replace it.
    pub fn new(text: &str, max: usize, allowed: fn(char) -> bool) -> Self {
        let text: Vec<char> = text.chars().filter(|c| allowed(*c)).take(max).collect();
        let caret = text.len();
        TextFieldState { start: text.clone(), text, caret, all: false, max, allowed }
    }

    /// Whether the text differs from what the edit started with.
    pub fn changed(&self) -> bool {
        self.text != self.start
    }

    /// The text.
    pub fn text(&self) -> String {
        self.text.iter().collect()
    }

    /// Where the caret is, in characters.
    pub fn caret(&self) -> usize {
        self.caret
    }

    /// Everything is selected (typing replaces it).
    pub fn all_selected(&self) -> bool {
        self.all
    }

    /// Characters, and the most there may be.
    pub fn count(&self) -> (usize, usize) {
        (self.text.len(), self.max)
    }

    fn take_selection(&mut self) {
        if self.all {
            self.text.clear();
            self.caret = 0;
            self.all = false;
        }
    }

    /// Type a character (or text: a paste). Unwanted characters are
    /// dropped; what doesn't fit is cut.
    pub fn insert(&mut self, s: &str) {
        let add: Vec<char> = s.chars().filter(|c| (self.allowed)(*c)).collect();
        if add.is_empty() {
            return;
        }
        self.take_selection();
        for c in add {
            if self.text.len() >= self.max {
                break;
            }
            self.text.insert(self.caret, c);
            self.caret += 1;
        }
    }

    /// Backspace.
    pub fn backspace(&mut self) {
        if self.all {
            self.take_selection();
        } else if self.caret > 0 {
            self.caret -= 1;
            self.text.remove(self.caret);
        }
    }

    /// Delete.
    pub fn delete(&mut self) {
        if self.all {
            self.take_selection();
        } else if self.caret < self.text.len() {
            self.text.remove(self.caret);
        }
    }

    /// Left: to the selection's start, else back one.
    pub fn left(&mut self) {
        if self.all {
            self.all = false;
            self.caret = 0;
        } else {
            self.caret = self.caret.saturating_sub(1);
        }
    }

    /// Right: to the selection's end, else on one.
    pub fn right(&mut self) {
        if self.all {
            self.all = false;
            self.caret = self.text.len();
        } else {
            self.caret = (self.caret + 1).min(self.text.len());
        }
    }

    /// Home.
    pub fn home(&mut self) {
        self.all = false;
        self.caret = 0;
    }

    /// End.
    pub fn end(&mut self) {
        self.all = false;
        self.caret = self.text.len();
    }

    /// Select everything (Cmd/Ctrl+A).
    pub fn select_all(&mut self) {
        self.all = !self.text.is_empty();
        self.caret = self.text.len();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_the_config_file_would_misread() {
        assert!(!board_name_char('#') && !board_name_char(',') && !board_name_char(':'));
        assert!(board_name_char('2') && board_name_char(' '));
    }

    fn field(s: &str) -> TextFieldState {
        TextFieldState::new(s, 12, board_name_char)
    }

    #[test]
    fn typing_adds_to_the_name_and_replaces_only_a_selection() {
        let mut f = field("Account 1");
        assert!(!f.all_selected() && !f.changed());
        f.backspace();
        f.insert("3");
        assert_eq!(f.text(), "Account 3");
        assert!(f.changed());
        let mut f = field("Personal");
        f.select_all();
        f.insert("W");
        f.insert("ork");
        assert_eq!(f.text(), "Work");
        assert_eq!(f.caret(), 4);
    }

    #[test]
    fn caret_moves_and_edits_in_place() {
        let mut f = field("Wrk");
        f.end();
        f.left();
        f.left();
        f.insert("o");
        assert_eq!(f.text(), "Work");
        f.home();
        f.delete();
        assert_eq!(f.text(), "ork");
        f.end();
        f.backspace();
        assert_eq!(f.text(), "or");
        f.right();
        assert_eq!(f.caret(), 2, "the end stays the end");
    }

    #[test]
    fn twelve_printable_ascii_no_separators() {
        let mut f = field("");
        f.insert("Dev: tëam, one two three four");
        assert_eq!(f.text(), "Dev tam one ");
        assert_eq!(f.count(), (12, 12));
        f.insert("x");
        assert_eq!(f.text().len(), 12, "full: nothing more fits");
        assert_eq!(field("Café:Bar,Baz quux and more").text(), "CafBarBaz qu");
    }

    #[test]
    fn select_all_then_backspace_clears() {
        let mut f = field("Codex");
        f.end();
        f.select_all();
        f.backspace();
        assert_eq!(f.text(), "");
        f.select_all();
        assert!(!f.all_selected(), "nothing to select");
    }

    #[test]
    fn arrows_leave_the_selection_at_its_ends() {
        let mut f = field("Dev");
        f.select_all();
        f.left();
        assert_eq!((f.caret(), f.all_selected()), (0, false));
        let mut f = field("Dev");
        f.select_all();
        f.right();
        assert_eq!((f.caret(), f.all_selected()), (3, false));
    }
}
