/// Which field the cursor is in when the commit popup is open.
#[derive(Debug, Default, PartialEq, Clone, Copy)]
pub enum CommitField {
    #[default]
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
    /// Asks whether to delete; waits for y/n confirmation.
    ConfirmDelete,
    /// Asks whether to discard changes; waits for y/n confirmation.
    ConfirmRevert,
    /// Asks whether to discard a hunk; waits for y/n confirmation.
    ConfirmRevertHunk,
    /// Asks whether to switch branches; waits for y/n confirmation.
    ConfirmSwitch,
    /// Asks whether to ignore a file; waits for y/n confirmation.
    ConfirmIgnore,
    /// Asks whether to mark files as resolved that still have conflict
    /// markers; waits for y/n confirmation.
    ConfirmResolve,
    /// Asks whether to run `svn cleanup`; waits for y/n confirmation.
    ConfirmCleanUp,
}

#[derive(Debug, Clone)]
pub struct SvnFile {
    /// SVN status character. This is `C` for every kind of conflict.
    pub status: String,
    pub path: String,
}

/// A file or folder for SVN to look up, by its path or URL.
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    pub path: String,
    /// The revision that `path` is from. It may since have been moved or
    /// deleted. Without this, it is the newest one, or the working copy.
    pub peg: Option<String>,
}

impl Target {
    pub fn new(path: impl Into<String>) -> Target {
        Target {
            path: path.into(),
            peg: None,
        }
    }

    pub fn at(path: impl Into<String>, revision: impl ToString) -> Target {
        Target {
            path: path.into(),
            peg: Some(revision.to_string()),
        }
    }

    /// The name without the folders.
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }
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
    /// The repository root, for a revision that changed nothing in the folder
    /// of this working copy. Its changes have to be looked up from there.
    pub outside: Option<String>,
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
