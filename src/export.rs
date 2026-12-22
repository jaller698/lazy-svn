//! Receiving both versions of changed files from `svn diff`.
//!
//! `svn diff --diff-cmd` runs a program for each changed file and gives it both
//! versions in full. lazySVN passes itself as that program, so one command
//! fetches a whole revision, including files that no longer exist.
//!
//! The files end up in `old/` and `new/` below one folder, under their own
//! path. `files` lists them, as a status letter, a tab and the path.

use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};

/// Set when SVN runs this program: the folder to put the files in.
pub const DIR_VARIABLE: &str = "LAZYSVN_EXPORT_DIR";

/// The list of files in an export folder.
pub const LIST: &str = "files";

#[derive(Debug, PartialEq)]
pub struct ExportedFile {
    pub status: String,
    pub path: String,
}

/// If SVN started this program for a changed file, store that file.
/// Returns `None` if the user started it.
pub fn run_if_called_by_svn() -> Option<io::Result<()>> {
    let dir = std::env::var_os(DIR_VARIABLE)?;
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    Some(store(Path::new(&dir), &args))
}

/// `args` are what SVN gives to an external diff program:
/// `-u -L <old label> -L <new label> <old file> <new file>`.
fn store(dir: &Path, args: &[OsString]) -> io::Result<()> {
    let labels: Vec<_> = args
        .windows(2)
        .filter(|pair| pair[0] == "-L")
        .map(|pair| pair[1].to_string_lossy())
        .collect();
    let ([old_label, new_label], [.., old, new]) = (labels.as_slice(), args) else {
        return Err(io::Error::other("unexpected arguments from svn"));
    };

    // A label is the path, a tab, and which version it is.
    let path = old_label.split('\t').next().unwrap_or_default();
    // Never write outside `dir`.
    let safe_path: PathBuf = Path::new(path)
        .components()
        .filter(|part| matches!(part, Component::Normal(_)))
        .collect();
    let status = if old_label.ends_with("(nonexistent)") {
        "A"
    } else if new_label.ends_with("(nonexistent)") {
        "D"
    } else {
        "M"
    };

    for (side, content) in [("old", old), ("new", new)] {
        let target = dir.join(side).join(&safe_path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        // Read and write, because the temporary files of SVN are private.
        fs::write(target, fs::read(content)?)?;
    }
    let mut list = OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join(LIST))?;
    writeln!(list, "{status}\t{}", safe_path.display())
}

/// The files in an export folder, in the order SVN reported them.
pub fn exported_files(dir: &Path) -> Vec<ExportedFile> {
    // Without changed files there is no list.
    let list = fs::read_to_string(dir.join(LIST)).unwrap_or_default();
    list.lines()
        .filter_map(|line| line.split_once('\t'))
        .map(|(status, path)| ExportedFile {
            status: status.to_string(),
            path: path.to_string(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(dir: &Path, old_label: &str, new_label: &str) {
        fs::write(dir.join("svn-1"), "before").unwrap();
        fs::write(dir.join("svn-2"), "after").unwrap();
        let mut args: Vec<OsString> = ["-u", "-L", old_label, "-L", new_label]
            .map(OsString::from)
            .into();
        args.extend([dir.join("svn-1").into(), dir.join("svn-2").into()]);
        store(dir, &args).unwrap();
    }

    #[test]
    fn test_stores_both_versions() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        call(dir, "src/a b.rs\t(revision 2)", "src/a b.rs\t(revision 3)");
        call(dir, "new\t(nonexistent)", "new\t(revision 3)");
        call(dir, "gone\t(revision 2)", "gone\t(nonexistent)");

        let files = exported_files(dir);
        let got: Vec<_> = files.iter().map(|f| (&*f.status, &*f.path)).collect();
        assert_eq!(got, [("M", "src/a b.rs"), ("A", "new"), ("D", "gone")]);
        assert_eq!(fs::read(dir.join("old/src/a b.rs")).unwrap(), b"before");
        assert_eq!(fs::read(dir.join("new/src/a b.rs")).unwrap(), b"after");
    }

    #[test]
    fn test_never_leaves_the_folder() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("export");
        fs::create_dir(&dir).unwrap();
        call(&dir, "../../evil\t(revision 2)", "../../evil\t(revision 3)");
        assert!(dir.join("new/evil").exists());
        assert!(!root.path().join("evil").exists());
    }

    #[test]
    fn test_refuses_unexpected_arguments() {
        let dir = tempfile::tempdir().unwrap();
        assert!(store(dir.path(), &["-u".into()]).is_err());
    }
}
