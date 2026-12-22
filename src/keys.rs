//! The keys of every panel, in one table.
//!
//! Key handling, the help window and the hints at the bottom of the screen all
//! read this table, so they can't disagree. The keys follow lazygit where it
//! has the same action.

use crate::types::ActiveWindow;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    // Everywhere
    Down,
    Up,
    PageDown,
    PageUp,
    Top,
    Bottom,
    NextPanel,
    PreviousPanel,
    FocusFiles,
    FocusBranches,
    FocusRevisions,
    FocusDiff,
    ScrollDiffDown,
    ScrollDiffUp,
    Search,
    NextMatch,
    PreviousMatch,
    ToggleCommandLog,
    Refresh,
    UpdateToNewest,
    CleanUp,
    Back,
    Help,
    Quit,
    // Files
    ToggleMark,
    ToggleAllMarks,
    OpenFile,
    EditFile,
    MarkResolved,
    FileHistory,
    Blame,
    Commit,
    CommitWithEditor,
    Discard,
    Add,
    Delete,
    UndoDelete,
    Ignore,
    // Branches
    SwitchBranch,
    // Revisions
    BrowseRevision,
    UpdateToRevision,
    LoadMoreRevisions,
    GoToRevision,
    // Files in a revision
    ViewDiff,
    // Diff
    NextHunk,
    PreviousHunk,
    RevertHunk,
    GoToBlamedRevision,
    OpenInNeovim,
}

/// A key, with or without Ctrl.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Key {
    code: KeyCode,
    ctrl: bool,
}

const fn key(c: char) -> Key {
    code(KeyCode::Char(c))
}

const fn code(code: KeyCode) -> Key {
    Key { code, ctrl: false }
}

const fn ctrl(c: char) -> Key {
    Key {
        code: KeyCode::Char(c),
        ctrl: true,
    }
}

impl Key {
    fn matches(self, event: KeyEvent) -> bool {
        // Ctrl+Alt is how some systems report AltGr, which types characters.
        let ctrl = event.modifiers.contains(KeyModifiers::CONTROL)
            && !event.modifiers.contains(KeyModifiers::ALT);
        self.code == event.code && self.ctrl == ctrl
    }

    fn label(self) -> String {
        let name = match self.code {
            KeyCode::Char(' ') => "Space".to_string(),
            KeyCode::Char(c) => c.to_string(),
            KeyCode::BackTab => "Shift+Tab".to_string(),
            KeyCode::PageUp => "PgUp".to_string(),
            KeyCode::PageDown => "PgDn".to_string(),
            KeyCode::Up => "↑".to_string(),
            KeyCode::Down => "↓".to_string(),
            KeyCode::Left => "←".to_string(),
            KeyCode::Right => "→".to_string(),
            other => format!("{other:?}"),
        };
        if self.ctrl {
            format!("Ctrl+{name}")
        } else {
            name
        }
    }
}

pub struct Binding {
    keys: &'static [Key],
    pub action: Action,
    /// A word or two for the bottom line. Empty to leave it out there.
    pub hint: &'static str,
    pub description: &'static str,
}

impl Binding {
    /// All keys, for the help window.
    pub fn keys_label(&self) -> String {
        let labels: Vec<String> = self.keys.iter().map(|k| k.label()).collect();
        labels.join(" ")
    }

    /// The main key, for the bottom line.
    pub fn first_key_label(&self) -> String {
        self.keys[0].label()
    }
}

const fn bind(
    keys: &'static [Key],
    action: Action,
    hint: &'static str,
    description: &'static str,
) -> Binding {
    Binding {
        keys,
        action,
        hint,
        description,
    }
}

const EVERYWHERE: &[Binding] = &[
    bind(
        &[key('j'), code(KeyCode::Down)],
        Action::Down,
        "",
        "Move down",
    ),
    bind(&[key('k'), code(KeyCode::Up)], Action::Up, "", "Move up"),
    bind(&[key('.')], Action::PageDown, "", "Next page"),
    bind(&[key(',')], Action::PageUp, "", "Previous page"),
    bind(
        &[key('<'), code(KeyCode::Home)],
        Action::Top,
        "",
        "Go to the top",
    ),
    bind(
        &[key('>'), code(KeyCode::End)],
        Action::Bottom,
        "",
        "Go to the bottom",
    ),
    bind(
        &[code(KeyCode::Tab), key('l'), code(KeyCode::Right)],
        Action::NextPanel,
        "",
        "Next panel",
    ),
    bind(
        &[code(KeyCode::BackTab), key('h'), code(KeyCode::Left)],
        Action::PreviousPanel,
        "",
        "Previous panel",
    ),
    bind(&[key('1')], Action::FocusFiles, "", "Files panel"),
    bind(&[key('2')], Action::FocusBranches, "", "Branches panel"),
    bind(&[key('3')], Action::FocusRevisions, "", "Revisions panel"),
    bind(&[key('4'), key('0')], Action::FocusDiff, "", "Diff panel"),
    bind(
        &[key('J'), ctrl('d'), code(KeyCode::PageDown)],
        Action::ScrollDiffDown,
        "",
        "Scroll the diff down from any panel",
    ),
    bind(
        &[key('K'), ctrl('u'), code(KeyCode::PageUp)],
        Action::ScrollDiffUp,
        "",
        "Scroll the diff up from any panel",
    ),
    bind(
        &[key('/')],
        Action::Search,
        "Search",
        "Search in this panel",
    ),
    bind(&[key('n')], Action::NextMatch, "", "Next match"),
    bind(&[key('N')], Action::PreviousMatch, "", "Previous match"),
    bind(
        &[key('p')],
        Action::UpdateToNewest,
        "Update",
        "Update the working copy to the newest revision",
    ),
    bind(
        &[key('X')],
        Action::CleanUp,
        "",
        "Clean up a working copy that is locked (asks first)",
    ),
    bind(
        &[key('@')],
        Action::ToggleCommandLog,
        "",
        "Show or hide the command log",
    ),
    bind(
        &[key('r'), key('R')],
        Action::Refresh,
        "",
        "Refresh everything",
    ),
    bind(
        &[code(KeyCode::Esc)],
        Action::Back,
        "",
        "Go back, or end the search",
    ),
    bind(&[key('?')], Action::Help, "Keys", "Show or hide this help"),
    bind(&[key('q'), ctrl('c')], Action::Quit, "Quit", "Quit"),
];

// These work in several panels.
const EDIT_FILE: Binding = bind(
    &[key('e')],
    Action::EditFile,
    "Edit",
    "Open the file in Neovim or your editor, at the conflict or change",
);
const MARK_RESOLVED: Binding = bind(
    &[key('m')],
    Action::MarkResolved,
    "",
    "Mark the conflict in the file, or all in the folder, as resolved",
);
const FILE_HISTORY: Binding = bind(
    &[key('H')],
    Action::FileHistory,
    "History",
    "List the revisions that changed the file",
);
const BLAME: Binding = bind(
    &[key('b')],
    Action::Blame,
    "Blame",
    "Show who last changed each line of the file",
);

const FILES: &[Binding] = &[
    bind(
        &[key(' ')],
        Action::ToggleMark,
        "Mark",
        "Mark the file, or everything in the folder, for commit",
    ),
    bind(
        &[key('a')],
        Action::ToggleAllMarks,
        "Mark all",
        "Mark or unmark all files",
    ),
    bind(
        &[key('c')],
        Action::Commit,
        "Commit",
        "Commit the marked files, or all if none are marked",
    ),
    bind(
        &[key('C')],
        Action::CommitWithEditor,
        "",
        "Commit, writing the message in Neovim or your editor",
    ),
    bind(
        &[key('d')],
        Action::Discard,
        "Discard",
        "Discard the changes in the file or folder (asks first)",
    ),
    bind(
        &[code(KeyCode::Enter)],
        Action::OpenFile,
        "",
        "Go to the diff of the file, or fold the folder",
    ),
    bind(
        &[key('A')],
        Action::Add,
        "Add",
        "Add the marked files to SVN, or all unversioned files if none are marked",
    ),
    bind(
        &[key('D')],
        Action::Delete,
        "Delete",
        "Delete the marked files, or the one under the cursor (asks first)",
    ),
    bind(
        &[key('z'), key('u')],
        Action::UndoDelete,
        "",
        "Undo the last delete, including uncommitted changes",
    ),
    bind(
        &[key('i')],
        Action::Ignore,
        "",
        "Hide the file by adding it to ~/.config/lazysvn/ignore (asks first)",
    ),
    EDIT_FILE,
    MARK_RESOLVED,
    FILE_HISTORY,
    BLAME,
];

const BRANCHES: &[Binding] = &[bind(
    &[key(' '), code(KeyCode::Enter)],
    Action::SwitchBranch,
    "Switch",
    "Switch the working copy to the branch (asks first)",
)];

const REVISIONS: &[Binding] = &[
    bind(
        &[code(KeyCode::Enter), key('f')],
        Action::BrowseRevision,
        "View files",
        "Browse the files changed in the revision",
    ),
    bind(
        &[key(' ')],
        Action::UpdateToRevision,
        "Update to this",
        "Update the working copy to the revision",
    ),
    bind(
        &[key('L')],
        Action::LoadMoreRevisions,
        "Load more",
        "Load 50 more revisions",
    ),
    bind(
        &[key('g')],
        Action::GoToRevision,
        "Go to number",
        "Go to a revision by its number",
    ),
    bind(
        &[key('o')],
        Action::OpenInNeovim,
        "Open in Neovim",
        "Open all changes in the revision in Neovim",
    ),
    bind(
        &[key('b')],
        Action::Blame,
        "",
        "In the history of a file, show who last changed each line up to there",
    ),
];

const REVISION_FILES: &[Binding] = &[
    bind(
        &[code(KeyCode::Enter)],
        Action::ViewDiff,
        "Go to diff",
        "Go to the diff of the file",
    ),
    bind(
        &[key('o')],
        Action::OpenInNeovim,
        "Open in Neovim",
        "Open the diff of the file in Neovim",
    ),
    FILE_HISTORY,
    BLAME,
];

const DIFF: &[Binding] = &[
    bind(
        &[code(KeyCode::Right), key('l'), key('}')],
        Action::NextHunk,
        "Next hunk",
        "Next hunk",
    ),
    bind(
        &[code(KeyCode::Left), key('h'), key('{')],
        Action::PreviousHunk,
        "Previous hunk",
        "Previous hunk",
    ),
    bind(
        &[key('d'), key('x')],
        Action::RevertHunk,
        "Discard hunk",
        "Discard the highlighted hunk (modified files only, asks first)",
    ),
    bind(
        &[key('o')],
        Action::OpenInNeovim,
        "Open in Neovim",
        "Open the diff in Neovim",
    ),
    EDIT_FILE,
    MARK_RESOLVED,
    FILE_HISTORY,
    BLAME,
    bind(
        &[code(KeyCode::Enter)],
        Action::GoToBlamedRevision,
        "",
        "In blame, go to the revision that last changed the highlighted line",
    ),
];

/// The panels in the order they appear in the help window.
const PANELS: [ActiveWindow; 5] = [
    ActiveWindow::ChangedFiles,
    ActiveWindow::Branches,
    ActiveWindow::Revisions,
    ActiveWindow::RevisionFiles,
    ActiveWindow::Diff,
];

/// The keys that only work in `window`. Popups have none.
fn panel_bindings(window: &ActiveWindow) -> &'static [Binding] {
    match window {
        ActiveWindow::ChangedFiles => FILES,
        ActiveWindow::Branches => BRANCHES,
        ActiveWindow::Revisions => REVISIONS,
        ActiveWindow::RevisionFiles => REVISION_FILES,
        ActiveWindow::Diff => DIFF,
        _ => &[],
    }
}

fn panel_name(window: &ActiveWindow) -> &'static str {
    match window {
        ActiveWindow::ChangedFiles => "Files",
        ActiveWindow::Branches => "Branches",
        ActiveWindow::Revisions => "Revisions",
        ActiveWindow::RevisionFiles => "Files in a revision",
        ActiveWindow::Diff => "Diff",
        _ => "",
    }
}

/// What `event` does in `window`. The keys of the panel go first.
pub fn action_for(window: &ActiveWindow, event: KeyEvent) -> Option<Action> {
    panel_bindings(window)
        .iter()
        .chain(EVERYWHERE)
        .find(|b| b.keys.iter().any(|k| k.matches(event)))
        .map(|b| b.action)
}

/// The bindings to mention at the bottom of the screen.
pub fn hints(window: &ActiveWindow) -> impl Iterator<Item = &'static Binding> {
    panel_bindings(window)
        .iter()
        .chain(EVERYWHERE)
        .filter(|b| !b.hint.is_empty())
}

/// The main key for an action in `window`.
pub fn key_for(window: &ActiveWindow, action: Action) -> Option<String> {
    panel_bindings(window)
        .iter()
        .chain(EVERYWHERE)
        .find(|b| b.action == action)
        .map(Binding::first_key_label)
}

/// Whether an action is available in every panel.
pub fn is_general(action: Action) -> bool {
    EVERYWHERE.iter().any(|b| b.action == action)
}

/// Sections for the help window, starting with the panel the user came from.
pub fn help_sections(current: &ActiveWindow) -> Vec<(&'static str, &'static [Binding])> {
    let section = |w: &ActiveWindow| (panel_name(w), panel_bindings(w));
    let mut sections = Vec::new();
    if PANELS.contains(current) {
        sections.push(section(current));
    }
    sections.push(("Everywhere", EVERYWHERE));
    sections.extend(PANELS.iter().filter(|w| *w != current).map(section));
    sections
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(window: ActiveWindow, code: KeyCode, modifiers: KeyModifiers) -> Option<Action> {
        action_for(&window, KeyEvent::new(code, modifiers))
    }

    #[test]
    fn test_no_key_is_used_twice_in_a_section() {
        for (name, bindings) in help_sections(&ActiveWindow::ChangedFiles) {
            let keys: Vec<Key> = bindings.iter().flat_map(|b| b.keys).copied().collect();
            for (i, key) in keys.iter().enumerate() {
                assert!(!keys[..i].contains(key), "{} twice in {name}", key.label());
            }
        }
    }

    #[test]
    fn test_panel_keys_go_before_global_keys() {
        let right = |window| press(window, KeyCode::Right, KeyModifiers::NONE);
        assert_eq!(right(ActiveWindow::ChangedFiles), Some(Action::NextPanel));
        assert_eq!(right(ActiveWindow::Diff), Some(Action::NextHunk));
    }

    #[test]
    fn test_modifiers() {
        let files = ActiveWindow::ChangedFiles;
        let d = KeyCode::Char('d');
        let discard = press(files.clone(), d, KeyModifiers::NONE);
        assert_eq!(discard, Some(Action::Discard));
        let scroll = press(files.clone(), d, KeyModifiers::CONTROL);
        assert_eq!(scroll, Some(Action::ScrollDiffDown));
        // Terminals report capitals with Shift, and may report AltGr like this.
        let delete = press(files.clone(), KeyCode::Char('D'), KeyModifiers::SHIFT);
        assert_eq!(delete, Some(Action::Delete));
        let alt_gr = KeyModifiers::CONTROL | KeyModifiers::ALT;
        let at = press(files, KeyCode::Char('@'), alt_gr);
        assert_eq!(at, Some(Action::ToggleCommandLog));
    }

    /// Everything the app could do before it moved to lazygit's keys.
    #[test]
    fn test_every_earlier_function_still_has_a_key() {
        use ActiveWindow::*;
        let everywhere = [
            Action::Down,
            Action::Up,
            Action::NextPanel,
            Action::FocusFiles,
            Action::FocusBranches,
            Action::FocusRevisions,
            Action::FocusDiff,
            Action::Refresh,
            Action::Help,
            Action::Quit,
        ];
        let in_panels = [
            (ChangedFiles, Action::OpenFile), // Folds folders.
            (ChangedFiles, Action::ToggleMark),
            (ChangedFiles, Action::Add),
            (ChangedFiles, Action::Delete),
            (ChangedFiles, Action::UndoDelete),
            (ChangedFiles, Action::Discard),
            (ChangedFiles, Action::Ignore),
            (ChangedFiles, Action::Commit),
            (Branches, Action::SwitchBranch),
            (Revisions, Action::UpdateToRevision),
            (Revisions, Action::BrowseRevision),
            (Revisions, Action::LoadMoreRevisions),
            (RevisionFiles, Action::ViewDiff),
            (RevisionFiles, Action::Back),
            (Diff, Action::NextHunk),
            (Diff, Action::PreviousHunk),
            (Diff, Action::RevertHunk),
            (Diff, Action::OpenInNeovim),
        ];
        // The panel's own keys may hide a global one, so go by what a key does.
        let works = |window: &ActiveWindow, action: Action| {
            let all = panel_bindings(window).iter().chain(EVERYWHERE);
            all.flat_map(|b| b.keys).any(|k| {
                let modifiers = if k.ctrl {
                    KeyModifiers::CONTROL
                } else {
                    KeyModifiers::NONE
                };
                action_for(window, KeyEvent::new(k.code, modifiers)) == Some(action)
            })
        };
        for window in &PANELS {
            for action in everywhere {
                assert!(works(window, action), "{action:?} in {window:?}");
            }
        }
        for (window, action) in in_panels {
            assert!(works(&window, action), "{action:?} in {window:?}");
        }
    }
}
