//! Where lazySVN keeps its files.

use std::path::PathBuf;

#[derive(Clone)]
pub struct Paths {
    home: PathBuf,
}

impl Paths {
    /// Paths in the user's home directory.
    pub fn from_env() -> Paths {
        Paths::in_home(
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(".")),
        )
    }

    pub fn in_home(home: PathBuf) -> Paths {
        Paths { home }
    }

    /// `~/.local/share/lazy-svn`: the log and state kept between runs.
    pub fn data_dir(&self) -> PathBuf {
        self.home.join(".local").join("share").join("lazy-svn")
    }

    /// The user's ignore patterns, one per line.
    pub fn ignore_file(&self) -> PathBuf {
        self.home.join(".config").join("lazysvn").join("ignore")
    }

    /// The commit message kept after a cancelled or failed commit.
    pub fn commit_draft(&self) -> PathBuf {
        self.data_dir().join("commit_draft.txt")
    }

    /// The files marked in the Files panel.
    pub fn selection(&self) -> PathBuf {
        self.data_dir().join("selected_files.txt")
    }
}
