/// Which field the cursor is in when the commit popup is open.
#[derive(Debug, PartialEq, Clone)]
pub enum CommitField {
    Message,
    Username,
    Password,
}

#[derive(Debug, PartialEq, Clone)]
pub enum ActiveWindow {
    ChangedFiles,
    Branches,
    Revisions,
    /// Shows the list of files changed in the currently selected revision.
    RevisionFiles,
    Diff,
    Commit,
    Help,
    /// Shown when the user presses 'd'; waits for y/n confirmation.
    ConfirmDelete,
    /// Shown when the user presses 'r' in files; waits for y/n confirmation.
    ConfirmRevert,
    /// Shown when the user presses 'x' in the diff; waits for y/n confirmation.
    ConfirmRevertHunk,
    /// Shown when the user presses Enter on a branch; waits for y/n confirmation.
    ConfirmSwitch,
    /// Shown when the user presses 'i'; waits for y/n confirmation.
    ConfirmIgnore,
}

pub struct SvnFile {
    pub status: String,
    pub path: String,
}

/// A row in the Branches panel: trunk or one of the branches.
#[derive(Debug, Clone)]
pub struct Branch {
    pub name: String,
    pub url: String,
    pub is_current: bool,
}

pub struct SvnRevision {
    pub revision: String,
    pub author: String,
    pub date: String,
    pub message: String,
}

/// A file entry returned by `svn diff --summarize -c <rev>`.
pub struct SvnRevisionFile {
    /// SVN status character (e.g. `"M"`, `"A"`, `"D"`).
    pub status: String,
    /// Full repository URL or working-copy-relative path of the file.
    pub path: String,
}

/// A single entry in the visible file-tree list.
#[derive(Debug, Clone)]
pub enum FileTreeNode {
    /// A directory row that can be folded/unfolded.
    Dir {
        /// Full directory path including trailing slash (e.g. `"src/"`).
        path: String,
        /// Just the directory name (e.g. `"src"`).
        name: String,
        /// Nesting depth (0 = top level).
        depth: usize,
        /// Whether the directory's children are currently hidden.
        collapsed: bool,
    },
    /// A file row.
    File {
        /// SVN status character (e.g. `"M"`, `"A"`, `"D"`).
        status: String,
        /// Full file path (e.g. `"src/app.rs"`).
        path: String,
        /// Just the file name (e.g. `"app.rs"`).
        name: String,
        /// Nesting depth (0 = top level).
        depth: usize,
    },
}
pub struct Keybinding {
    pub key: &'static str,
    pub description: &'static str,
}

pub const KEYBINDINGS: &[Keybinding] = &[
    Keybinding {
        key: "?",
        description: "Show/hide this help window",
    },
    Keybinding {
        key: "q",
        description: "Quit",
    },
    Keybinding {
        key: "Tab",
        description: "Switch to next panel",
    },
    Keybinding {
        key: "1",
        description: "Switch to Files panel",
    },
    Keybinding {
        key: "2",
        description: "Switch to Branches panel",
    },
    Keybinding {
        key: "3",
        description: "Switch to Revisions panel",
    },
    Keybinding {
        key: "4",
        description: "Switch to Diff panel",
    },
    Keybinding {
        key: "f",
        description: "Browse files changed in selected revision (Revisions panel only)",
    },
    Keybinding {
        key: "x",
        description: "Revert the highlighted hunk (Diff panel, modified files only, asks for confirmation)",
    },
    Keybinding {
        key: "j",
        description: "Move down / scroll diff down",
    },
    Keybinding {
        key: "k",
        description: "Move up / scroll diff up",
    },
    Keybinding {
        key: "}",
        description: "Jump to next hunk (Diff panel only)",
    },
    Keybinding {
        key: "{",
        description: "Jump to previous hunk (Diff panel only)",
    },
    Keybinding {
        key: "o",
        description: "Open current file diff in Neovim diff view (Diff panel only)",
    },
    Keybinding {
        key: "r",
        description: "Revert the file or folder under the cursor (Files panel, asks for confirmation) / Refresh all data (other panels)",
    },
    Keybinding {
        key: "l",
        description: "Load 50 more revisions (Revisions panel only)",
    },
    Keybinding {
        key: "Enter",
        description: "Fold a folder (Files) / Switch to a branch (Branches) / Update to a revision (Revisions)",
    },
    Keybinding {
        key: "Space",
        description: "Select file / select all children of a folder (Files panel only)",
    },
    Keybinding {
        key: "a",
        description: "Add marked unversioned files (Files panel only)",
    },
    Keybinding {
        key: "d",
        description: "Delete marked files/folders via svn delete (Files panel only, asks for confirmation)",
    },
    Keybinding {
        key: "u",
        description: "Undo the last delete, including uncommitted changes (Files panel only, one level)",
    },
    Keybinding {
        key: "c",
        description: "Open commit popup, Ctrl+S commits (Files panel only)",
    },
    Keybinding {
        key: "i",
        description: "Ignore hovered file — adds it to ~/.config/lazysvn/ignore (Files panel only, asks for confirmation)",
    },
];
