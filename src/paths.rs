//! Where lazySVN keeps its files.

use std::path::PathBuf;

fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// `~/.local/share/lazy-svn`: the log and state kept between runs.
pub fn data_dir() -> PathBuf {
    home_dir().join(".local").join("share").join("lazy-svn")
}

/// The user's ignore patterns, one per line.
pub fn ignore_file() -> PathBuf {
    home_dir().join(".config").join("lazysvn").join("ignore")
}

/// The commit message kept after a cancelled or failed commit.
pub fn commit_draft() -> PathBuf {
    data_dir().join("commit_draft.txt")
}

/// The files marked in the Files panel.
pub fn selection() -> PathBuf {
    data_dir().join("selected_files.txt")
}
